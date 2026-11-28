//! The HTTP side of the test bridge (D82): HTTP/1.1 on tokio, on `127.0.0.1` only, written as the MCP server's is
//! (`mcp/http.rs`), with no HTTP crate. It carries the messages the Tauri bridge carries (`bridge.rs`), and serves the
//! page Vite built, so that the page and the bridge share one origin:
//!
//! - `GET /bridge/events`: a stream of server-sent events. Its first event, `hello`, names the stream; then each event
//!   of the app's state comes as a message, and the reply of each command sent on this stream as an event `reply`,
//!   in the order the core made them: the reply of `state` comes after every event the state it read holds.
//! - `POST /bridge/<command>` with `{ "stream", "call", "args" }`: the command of `bridge.rs` of that name, with the
//!   same arguments. It is answered at once with 202; its reply, `{ "call", "ok" }` or `{ "call", "error" }`, comes on
//!   the stream, so that a command that waits (a question asked, a stream that runs) holds no connection of the page.
//! - `/test/…`: what a test reads and sets of the shell ([`super::shell::TestShell`]): `dialogs`, `clipboard`,
//!   `calls`, `window`, `event` and `quit`.
//! - Any other `GET`: a file of the page's folder.
//!
//! A request whose `Host` is not this server, or whose `Origin` is another page, is refused: no other page of the
//! machine's browser reaches the core. What crosses is what crosses Tauri's bridge, so no secret leaves the core.

use super::shell::TestShell;
use crate::bridge::start_from_json;
use crate::core::{Core, Events, READ_KEY};
use crate::real_core::RealCore;
use crate::stores::lock;
use datardo_runner::ports::StateHolder;
use datardo_shared::bridge::{DialogAnswer, Dismissal, PingReply};
use datardo_shared::ids::WorkId;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

/// The key under which a reply travels on the core's channel of events, to its stream: no event of the state has it.
const REPLY_KEY: &str = "__datardo_test_reply";

/// The largest head of a request.
const MOST_HEAD_BYTES: usize = 64 * 1024;

/// The largest body of a request: an intent may carry the bytes of a value.
const MOST_BODY_BYTES: u64 = 256 * 1024 * 1024;

/// How often a stream says it is still there, so that a page gone is noticed.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// The page's policy of content: the one Tauri gives the shipped page (`core/app/tauri.conf.json`).
fn content_policy() -> Option<String> {
    let config: Json = serde_json::from_str(include_str!("../../tauri.conf.json")).ok()?;
    config.pointer("/app/security/csp").and_then(Json::as_str).map(str::to_owned)
}

/// The test bridge's server: the core, its shell, and the streams of the pages open.
pub struct Server {
    core: Arc<RealCore>,
    shell: Arc<TestShell>,
    events: Events,
    version: String,
    page: PathBuf,
    port: u16,
    streams: Mutex<HashMap<u64, mpsc::UnboundedSender<String>>>,
    next_stream: AtomicU64,
    policy: Option<String>,
}

/// A request as read.
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(each, _)| each == name).map(|(_, value)| value.as_str())
    }

    fn json(&self) -> Json {
        serde_json::from_slice(&self.body).unwrap_or(Json::Null)
    }
}

/// An answer: its status, its type and its body.
struct Answer {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    policy: Option<String>,
}

impl Answer {
    fn json(status: u16, body: &Json) -> Self {
        Self { status, content_type: "application/json", body: body.to_string().into_bytes(), policy: None }
    }

    fn empty(status: u16) -> Self {
        Self { status, content_type: "text/plain", body: Vec::new(), policy: None }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Unknown",
    }
}

/// The type of a file of the page, by its extension.
fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()).unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// The file of the page a path names, never outside its folder: `/` is `index.html`.
fn page_file(page: &Path, path: &str) -> Option<PathBuf> {
    let relative = path.trim_start_matches('/');
    let relative = if relative.is_empty() { "index.html" } else { relative };
    let relative = Path::new(relative);
    if !relative.components().all(|component| matches!(component, Component::Normal(_))) {
        return None;
    }
    Some(page.join(relative))
}

impl Server {
    /// A server on `port` for the core, its shell and the folder of the page.
    #[must_use]
    pub fn new(
        core: Arc<RealCore>,
        shell: Arc<TestShell>,
        events: Events,
        version: String,
        page: PathBuf,
        port: u16,
    ) -> Arc<Self> {
        Arc::new(Self {
            core,
            shell,
            events,
            version,
            page,
            port,
            streams: Mutex::new(HashMap::new()),
            next_stream: AtomicU64::new(1),
            policy: content_policy(),
        })
    }

    /// Sends every event of the core to every stream, and each reply to its own, in the order the core made them.
    pub async fn forward(self: Arc<Self>, mut received: mpsc::UnboundedReceiver<Json>) {
        while let Some(message) = received.recv().await {
            if let Some(reply) = message.get(REPLY_KEY) {
                let stream = reply.get("stream").and_then(Json::as_u64).unwrap_or_default();
                let frame = format!("event: reply\ndata: {}\n\n", reply.get("reply").unwrap_or(&Json::Null));
                if let Some(sender) = lock(&self.streams).get(&stream) {
                    let _ = sender.send(frame);
                }
                continue;
            }
            let frame = match message.get(READ_KEY) {
                Some(read) => format!("event: read\ndata: {read}\n\n"),
                None => format!("data: {message}\n\n"),
            };
            lock(&self.streams).retain(|_, sender| sender.send(frame.clone()).is_ok());
        }
    }

    /// Whether a request comes to this server from its own page, or from no page (a test).
    fn is_own(&self, request: &Request) -> bool {
        let own = [format!("127.0.0.1:{}", self.port), format!("localhost:{}", self.port)];
        let host = request.header("host").is_some_and(|host| own.iter().any(|each| each == host));
        let origin = request.header("origin").is_none_or(|origin| {
            origin == "null" && request.method == "GET"
                || own.iter().any(|each| origin.strip_prefix("http://") == Some(each.as_str()))
        });
        host && origin
    }

    /// Answers one connection: one request, then it closes; a stream of events stays open until the page goes.
    pub async fn handle(self: Arc<Self>, stream: TcpStream) {
        let mut stream = BufReader::new(stream);
        let Some(request) = read_request(&mut stream).await else {
            return;
        };
        let mut stream = stream.into_inner();
        if !self.is_own(&request) {
            return write_answer(&mut stream, Answer::empty(403)).await;
        }
        if request.method == "GET" && request.path == "/bridge/events" {
            return self.events_stream(stream).await;
        }
        let answer = self.answer(&request).await;
        write_answer(&mut stream, answer).await;
    }

    async fn answer(self: &Arc<Self>, request: &Request) -> Answer {
        let method = request.method.as_str();
        if let Some(command) = request.path.strip_prefix("/bridge/") {
            if method != "POST" {
                return Answer::empty(405);
            }
            return self.command(command, request.json());
        }
        match (method, request.path.as_str()) {
            ("POST", "/test/dialogs") => {
                self.shell.give_answers(&request.json());
                Answer::json(200, &Json::Null)
            }
            ("GET", "/test/clipboard") => Answer::json(200, &json!({ "text": self.shell.clipboard() })),
            ("POST", "/test/clipboard") => {
                self.shell.set_clipboard(request.json().get("text").and_then(Json::as_str).unwrap_or_default());
                Answer::json(200, &Json::Null)
            }
            ("GET", "/test/calls") => Answer::json(200, &self.shell.calls()),
            ("GET", "/test/window") => Answer::json(200, &self.shell.window_state()),
            ("POST", "/test/window") => {
                let size = request.json();
                let (width, height) =
                    (size.get("width").and_then(Json::as_f64), size.get("height").and_then(Json::as_f64));
                if let (Some(width), Some(height)) = (width, height) {
                    self.shell.resize(width, height);
                    // A resize is followed by `window.remember`, as the window's own events start it.
                    if let Some(placement) = crate::shell::Shell::placement(self.shell.as_ref()) {
                        self.core.start_soon("window.remember", Some(json!(placement)));
                    }
                }
                Answer::json(200, &Json::Null)
            }
            ("POST", "/test/event") => match serde_json::from_value::<AppEvent>(request.json()) {
                Ok(event) => {
                    self.core.services().state.dispatch(event);
                    Answer::json(200, &Json::Null)
                }
                Err(error) => Answer::json(400, &json!(error.to_string())),
            },
            ("POST", "/test/quit") => {
                let services = Arc::clone(self.core.services());
                tokio::spawn(async move { crate::actions::window::quit(&services, 0).await });
                Answer::json(202, &Json::Null)
            }
            ("GET", path) => self.file(path).await,
            _ => Answer::empty(404),
        }
    }

    /// Starts a command of the bridge; its reply goes to the stream that sent it.
    fn command(self: &Arc<Self>, command: &str, message: Json) -> Answer {
        let (Some(stream), Some(call)) =
            (message.get("stream").and_then(Json::as_u64), message.get("call").and_then(Json::as_u64))
        else {
            return Answer::json(400, &json!("A command names its stream and its call."));
        };
        let args = message.get("args").cloned().unwrap_or(Json::Null);
        let server = Arc::clone(self);
        let command = command.to_owned();
        tokio::spawn(async move {
            let reply = match server.run(&command, args).await {
                Ok(value) => json!({ "call": call, "ok": value }),
                Err(error) => json!({ "call": call, "error": error }),
            };
            server.events.send(json!({ REPLY_KEY: { "stream": stream, "reply": reply } }));
        });
        Answer::json(202, &Json::Null)
    }

    /// What a command of `bridge.rs` gives, as the JSON Tauri would send, or the message of its error.
    async fn run(&self, command: &str, args: Json) -> Result<Json, String> {
        fn arg<T: serde::de::DeserializeOwned>(args: &Json, name: &str) -> Result<T, String> {
            serde_json::from_value(args.get(name).cloned().unwrap_or(Json::Null))
                .map_err(|error| format!("invalid args `{name}` for command: {error}"))
        }
        let core: &dyn Core = self.core.as_ref();
        let value = match command {
            "ping" => json!(PingReply { name: "Datardo".to_owned(), version: self.version.clone() }),
            "state" => core.state().await,
            "start" => json!(start_from_json(core, args.get("intent").cloned().unwrap_or(Json::Null)).await),
            "answer" => {
                core.answer(arg::<DialogAnswer>(&args, "answer")?).await;
                Json::Null
            }
            "stop_read" => {
                core.stop_read(arg::<String>(&args, "read")?, arg::<bool>(&args, "forget")?).await;
                Json::Null
            }
            "cancel" => {
                core.cancel(arg::<WorkId>(&args, "work")?).await;
                Json::Null
            }
            "dismiss" => {
                core.dismiss(arg::<Dismissal>(&args, "dismissal")?).await;
                Json::Null
            }
            "clear_log" => {
                core.clear_log().await;
                Json::Null
            }
            "export_log" => {
                json!(core.export_log(arg::<String>(&args, "text")?).await.map_err(|failure| failure.message)?)
            }
            _ => return Err(format!("command {command} not found")),
        };
        Ok(value)
    }

    /// A file of the page, with the shipped page's policy of content.
    async fn file(&self, path: &str) -> Answer {
        let Some(file) = page_file(&self.page, path) else {
            return Answer::empty(404);
        };
        match tokio::fs::read(&file).await {
            Ok(body) => Answer {
                status: 200,
                content_type: content_type(&file),
                body,
                policy: if content_type(&file).starts_with("text/html") { self.policy.clone() } else { None },
            },
            Err(_) => Answer::empty(404),
        }
    }

    /// Sends the events of the core to a page until it goes.
    async fn events_stream(self: Arc<Self>, mut stream: TcpStream) {
        let id = self.next_stream.fetch_add(1, Ordering::SeqCst);
        let (sender, mut frames) = mpsc::unbounded_channel::<String>();
        lock(&self.streams).insert(id, sender);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\r\nevent: hello\ndata: {}\n\n",
            json!({ "stream": id })
        );
        if stream.write_all(head.as_bytes()).await.is_ok() {
            let mut every = tokio::time::interval(KEEP_ALIVE);
            loop {
                let frame = tokio::select! {
                    frame = frames.recv() => match frame { Some(frame) => frame, None => break },
                    _ = every.tick() => ": still here\n\n".to_owned(),
                };
                if stream.write_all(frame.as_bytes()).await.is_err() {
                    break;
                }
            }
        }
        lock(&self.streams).remove(&id);
    }
}

/// One line of the head, without its end, counting what the head has used.
async fn head_line<R: AsyncBufRead + Unpin>(reader: &mut R, used: &mut usize) -> Option<String> {
    let mut line = Vec::new();
    let read = (&mut *reader).take((MOST_HEAD_BYTES - *used + 1) as u64).read_until(b'\n', &mut line).await.ok()?;
    *used += read;
    if read == 0 || *used > MOST_HEAD_BYTES || line.pop() != Some(b'\n') {
        return None;
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    String::from_utf8(line).ok()
}

/// Reads a request: its line, its headers and its body of `Content-Length` bytes.
async fn read_request<R: AsyncBufRead + Unpin>(reader: &mut R) -> Option<Request> {
    let mut used = 0;
    let line = head_line(reader, &mut used).await?;
    let mut words = line.split(' ');
    let (method, target) = (words.next()?.to_owned(), words.next()?);
    let path = target.split('?').next().unwrap_or("/").to_owned();
    let mut headers = Vec::new();
    loop {
        let line = head_line(reader, &mut used).await?;
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .map_or(Some(0), |(_, value)| value.parse::<u64>().ok())?;
    if length > MOST_BODY_BYTES {
        return None;
    }
    let mut body = Vec::with_capacity(usize::try_from(length).unwrap_or_default());
    (&mut *reader).take(length).read_to_end(&mut body).await.ok()?;
    if body.len() as u64 != length {
        return None;
    }
    Some(Request { method, path, headers, body })
}

/// Writes an answer, then closes the connection.
async fn write_answer(stream: &mut TcpStream, answer: Answer) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
        answer.status,
        reason(answer.status),
        answer.content_type,
        answer.body.len()
    );
    if let Some(policy) = &answer.policy {
        head.push_str(&format!("Content-Security-Policy: {policy}\r\n"));
    }
    head.push_str("\r\n");
    // The client may have gone: there is no one left to tell.
    if stream.write_all(head.as_bytes()).await.is_ok() {
        let _ = stream.write_all(&answer.body).await;
    }
    let _ = stream.shutdown().await;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn serves_only_the_files_of_the_page_s_folder() {
        let page = Path::new("/page");
        assert_eq!(page_file(page, "/"), Some(PathBuf::from("/page/index.html")));
        assert_eq!(page_file(page, "/assets/index-1.js"), Some(PathBuf::from("/page/assets/index-1.js")));
        assert_eq!(page_file(page, "/../secrets.json"), None);
        assert_eq!(page_file(page, "/assets/../../x"), None);
        assert_eq!(content_type(Path::new("a/b.woff2")), "font/woff2");
    }

    #[test]
    fn gives_the_page_the_policy_of_the_shipped_application() {
        let policy = content_policy().unwrap();
        assert!(policy.contains("default-src 'self'"));
        assert!(policy.contains("script-src 'self'"));
    }
}
