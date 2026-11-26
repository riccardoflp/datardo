//! The HTTP side of the MCP server (`mcp.server`, R14.7): HTTP/1.1 on tokio, listening on `127.0.0.1` only. Each
//! request is checked by the pure `check_request` before its body is read (host, origin, path, token, method, size);
//! the body, at most 1 MB, is read as JSON and each of its messages answered, a batch of more than 20 messages being
//! refused whole before any runs; every answer is plain JSON with `Connection: close`, and the connection closes after
//! it (the Streamable HTTP transport without server-sent events or sessions). Ported from `src/main/mcp/http.ts`,
//! with what Node's `http` module did for it: the request's head read and parsed, a body sent with `Content-Length` or
//! in chunks, `Expect: 100-continue` answered, and a head over 16 KiB refused.
//!
//! No MCP SDK and no HTTP crate is used: the protocol is answered by `mcp.protocol`, and a request is one POST.

use datardo_features::mcp::protocol::{RpcResponse, batch_body};
use datardo_features::mcp::server::{
    HttpAnswer, HttpHead, LISTEN_HOST, MOST_BODY_BYTES, batch_refusal, body_answer, check_request, parse_error_answer,
    too_large_answer,
};
use datardo_runner::ports::{CancellationToken, PortFuture};
use datardo_shared::json::Json;
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

/// What the HTTP server needs: the token now, and the answer to one message.
pub trait Answering: Send + Sync + 'static {
    /// The access token requests must carry; `None` refuses them all.
    fn token(&self) -> Option<datardo_storage::Secret>;

    /// The answer to one message; `None` for a notification.
    fn answer_message(&self, message: Json) -> PortFuture<'static, Option<RpcResponse>>;
}

/// The bytes of a refused request read and dropped before it is answered, so that its client reads the answer.
const MOST_DISCARDED_BYTES: u64 = 16 * 1024 * 1024;

/// The largest head of a request, as Node's `http` reads it.
const MOST_HEAD_BYTES: usize = 16 * 1024;

/// How long the head of a request may take to arrive, as Node's `headersTimeout`.
const HEAD_TIMEOUT: Duration = Duration::from_secs(60);

/// How long the body of a request may take to arrive, as Node's `requestTimeout`.
const BODY_TIMEOUT: Duration = Duration::from_secs(300);

/// A server that listens: stopped by [`Listening::stop`].
pub struct Listening {
    stop: CancellationToken,
    accepting: JoinHandle<()>,
}

impl Listening {
    /// Stops listening; the calls in progress finish and their connections close after their answer, and a connection
    /// that has not sent its request yet is closed. Awaiting the handle returned waits until the port is free.
    #[must_use]
    pub fn stop(self) -> JoinHandle<()> {
        self.stop.cancel();
        self.accepting.abort();
        self.accepting
    }
}

/// Listens on `127.0.0.1` on the port; the system's error (`AddrInUse`) when it cannot.
///
/// # Errors
/// When the port cannot be listened on.
pub async fn listen_on(answering: Arc<dyn Answering>, port: u16) -> io::Result<Listening> {
    let listener = TcpListener::bind((LISTEN_HOST, port)).await?;
    let stop = CancellationToken::new();
    let stopped = stop.clone();
    let accepting = tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                () = stopped.cancelled() => return,
                accepted = listener.accept() => accepted,
            };
            match accepted {
                Ok((stream, _)) => {
                    tokio::spawn(handle(Arc::clone(&answering), u32::from(port), stream, stopped.clone()));
                }
                // An error of one connection (too many files open): the server goes on, a moment later.
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    });
    Ok(Listening { stop, accepting })
}

/// Whether nothing listens on a port of `127.0.0.1`, by listening on it for a moment.
pub async fn is_port_free(port: u16) -> bool {
    TcpListener::bind((LISTEN_HOST, port)).await.is_ok()
}

/// The head of a request as read: what the checks read, and how its body comes.
struct Head {
    checked: HttpHead,
    chunked: bool,
    expects_continue: bool,
}

/// Why a request could not be read.
enum Unreadable {
    /// The client went away, or the server stops: there is no one left to answer.
    Gone,
    /// Its head is not HTTP: 400 with no body, as Node answers.
    Malformed,
    /// Its head is over 16 KiB: 431.
    TooLarge,
}

impl From<io::Error> for Unreadable {
    fn from(_: io::Error) -> Self {
        Self::Gone
    }
}

/// Answers one connection: one request, refused before its body is read, or its body answered; then it closes.
async fn handle(answering: Arc<dyn Answering>, port: u32, stream: TcpStream, stop: CancellationToken) {
    let mut stream = BufReader::new(stream);
    let head = tokio::select! {
        () = stop.cancelled() => return,
        head = tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut stream)) => head.unwrap_or(Err(Unreadable::Gone)),
    };
    let head = match head {
        Ok(head) => head,
        Err(Unreadable::Gone) => return,
        Err(Unreadable::Malformed) => return write_bare(stream.get_mut(), 400).await,
        Err(Unreadable::TooLarge) => return write_bare(stream.get_mut(), 431).await,
    };
    let refused = answering.token().map_or_else(
        || check_request(&head.checked, port, ""),
        |token| check_request(&head.checked, port, token.expose()),
    );
    if head.expects_continue && stream.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await.is_err() {
        return;
    }
    let keep = refused.is_none();
    let body = match tokio::time::timeout(BODY_TIMEOUT, read_body(&mut stream, &head, keep)).await {
        Ok(Ok(body)) => body,
        Ok(Err(Unreadable::TooLarge)) => {
            return write_answer(stream.get_mut(), &refused.unwrap_or_else(too_large_answer)).await;
        }
        Ok(Err(Unreadable::Malformed)) => return write_bare(stream.get_mut(), 400).await,
        Ok(Err(Unreadable::Gone)) | Err(_) => return,
    };
    let answer = match (refused, body) {
        (Some(refused), _) => refused,
        (None, Body::TooLarge) => too_large_answer(),
        (None, Body::Read(bytes)) => answer_body(answering.as_ref(), &String::from_utf8_lossy(&bytes)).await,
    };
    write_answer(stream.get_mut(), &answer).await;
}

/// The answer to a body read whole: 400 when it is not JSON, else the answers of its messages.
async fn answer_body(answering: &dyn Answering, text: &str) -> HttpAnswer {
    let Ok(parsed) = serde_json::from_str::<Json>(text) else {
        // Not JSON: the protocol's own answer, -32700.
        return parse_error_answer();
    };
    if let Some(refused) = batch_refusal(&parsed) {
        return refused;
    }
    let (messages, was_array) = match parsed {
        Json::Array(messages) => (messages, true),
        message => (vec![message], false),
    };
    let answers = futures_util::future::join_all(messages.into_iter().map(|each| answering.answer_message(each))).await;
    body_answer(batch_body(&answers, was_array))
}

/// One line of the head, without its `\r\n`, counting what the head has used.
async fn head_line<R: AsyncBufRead + Unpin>(reader: &mut R, used: &mut usize) -> Result<String, Unreadable> {
    let mut line = Vec::new();
    let read = (&mut *reader).take((MOST_HEAD_BYTES - *used + 1) as u64).read_until(b'\n', &mut line).await?;
    *used += read;
    if read == 0 {
        return Err(Unreadable::Gone);
    }
    if *used > MOST_HEAD_BYTES {
        return Err(Unreadable::TooLarge);
    }
    if line.pop() != Some(b'\n') {
        return Err(Unreadable::Gone);
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    String::from_utf8(line).map_err(|_| Unreadable::Malformed)
}

/// Reads the head of a request: its request line, then its headers up to the empty line. A header given twice keeps
/// its first value.
async fn read_head<R: AsyncBufRead + Unpin>(reader: &mut R) -> Result<Head, Unreadable> {
    let mut used = 0;
    let request = head_line(reader, &mut used).await?;
    let mut words = request.split(' ');
    let (Some(method), Some(target), Some(version), None) = (words.next(), words.next(), words.next(), words.next())
    else {
        return Err(Unreadable::Malformed);
    };
    if method.is_empty() || !version.starts_with("HTTP/1.") {
        return Err(Unreadable::Malformed);
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    loop {
        let line = head_line(reader, &mut used).await?;
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').ok_or(Unreadable::Malformed)?;
        let name = name.to_ascii_lowercase();
        if name.is_empty() || name.contains([' ', '\t']) {
            return Err(Unreadable::Malformed);
        }
        if !headers.iter().any(|(each, _)| *each == name) {
            headers.push((name, value.trim().to_owned()));
        }
    }
    head_of(method, target, &headers)
}

/// What the checks read of a request, and how its body comes.
fn head_of(method: &str, target: &str, headers: &[(String, String)]) -> Result<Head, Unreadable> {
    let header = |name: &str| headers.iter().find(|(each, _)| each == name).map(|(_, value)| value.clone());
    let chunked = header("transfer-encoding").is_some_and(|coding| coding.to_ascii_lowercase().ends_with("chunked"));
    let length = match header("content-length") {
        None => None,
        Some(_) if chunked => return Err(Unreadable::Malformed),
        Some(text) => Some(text.parse::<u64>().map_err(|_| Unreadable::Malformed)?),
    };
    Ok(Head {
        checked: HttpHead {
            method: method.to_owned(),
            path: target.split('?').next().unwrap_or("/").to_owned(),
            host: header("host"),
            origin: header("origin"),
            authorization: header("authorization"),
            length,
        },
        chunked,
        expects_continue: header("expect").is_some_and(|expect| expect.eq_ignore_ascii_case("100-continue")),
    })
}

/// A body as read: its bytes, or that it was over 1 MB.
enum Body {
    Read(Vec<u8>),
    TooLarge,
}

/// Where the bytes of a body go: kept while it may be answered and is at most 1 MB, else counted and dropped.
struct Sink {
    keep: bool,
    bytes: Vec<u8>,
    size: u64,
}

impl Sink {
    /// Adds bytes; [`Unreadable::TooLarge`] past 16 MB, when the client is answered without reading more.
    fn add(&mut self, bytes: &[u8]) -> Result<(), Unreadable> {
        self.size += bytes.len() as u64;
        if self.keep && self.size <= MOST_BODY_BYTES {
            self.bytes.extend_from_slice(bytes);
        } else {
            self.bytes = Vec::new();
        }
        if self.size > MOST_DISCARDED_BYTES { Err(Unreadable::TooLarge) } else { Ok(()) }
    }

    fn body(self) -> Body {
        if self.size > MOST_BODY_BYTES { Body::TooLarge } else { Body::Read(self.bytes) }
    }
}

/// Reads the body of a request, with `Content-Length` or in chunks.
async fn read_body<R: AsyncBufRead + Unpin>(reader: &mut R, head: &Head, keep: bool) -> Result<Body, Unreadable> {
    let mut sink = Sink { keep, bytes: Vec::new(), size: 0 };
    if head.chunked {
        read_chunks(reader, &mut sink).await?;
    } else {
        read_exactly(reader, head.checked.length.unwrap_or(0), &mut sink).await?;
    }
    Ok(sink.body())
}

/// Reads `count` bytes into the sink.
async fn read_exactly<R: AsyncBufRead + Unpin>(reader: &mut R, count: u64, sink: &mut Sink) -> Result<(), Unreadable> {
    let mut left = count;
    let mut buffer = vec![0; 64 * 1024];
    while left > 0 {
        let most = usize::try_from(left).unwrap_or(usize::MAX).min(buffer.len());
        let read = reader.read(buffer.get_mut(..most).unwrap_or_default()).await?;
        if read == 0 {
            return Err(Unreadable::Gone);
        }
        sink.add(buffer.get(..read).unwrap_or_default())?;
        left -= read as u64;
    }
    Ok(())
}

/// Reads a body sent in chunks into the sink, up to its last chunk and its trailers.
async fn read_chunks<R: AsyncBufRead + Unpin>(reader: &mut R, sink: &mut Sink) -> Result<(), Unreadable> {
    loop {
        let mut used = 0;
        let line = head_line(reader, &mut used).await?;
        let size = line.split(';').next().unwrap_or_default().trim();
        let size = u64::from_str_radix(size, 16).map_err(|_| Unreadable::Malformed)?;
        if size == 0 {
            break;
        }
        read_exactly(reader, size, sink).await?;
        let mut end = 0;
        if !head_line(reader, &mut end).await?.is_empty() {
            return Err(Unreadable::Malformed);
        }
    }
    loop {
        let mut used = 0;
        if head_line(reader, &mut used).await?.is_empty() {
            return Ok(());
        }
    }
}

/// The words of a status.
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Unknown",
    }
}

/// Writes an answer, its body as JSON with its `Content-Length`, then closes the connection.
async fn write_answer(stream: &mut TcpStream, answer: &HttpAnswer) {
    let body = answer.body.as_ref().map(Json::to_string).unwrap_or_default();
    let mut text = format!("HTTP/1.1 {} {}\r\n", answer.status, reason(answer.status));
    for (name, value) in &answer.headers {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    text.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    text.push_str(&body);
    // The client may have gone: there is no one left to tell.
    let _ = stream.write_all(text.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Writes a status with no body, as Node answers a request it cannot read.
async fn write_bare(stream: &mut TcpStream, status: u16) {
    let text = format!("HTTP/1.1 {status} {}\r\nConnection: close\r\n\r\n", reason(status));
    // The client may have gone: there is no one left to tell.
    let _ = stream.write_all(text.as_bytes()).await;
    let _ = stream.shutdown().await;
}
