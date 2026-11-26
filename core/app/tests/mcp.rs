//! The MCP server over HTTP on 127.0.0.1 (M29): the checks of every request in their order (R14.7), the access token,
//! batches and notifications, a taken port with its one warning and its retries, two servers side by side with their
//! own tokens, and stopping while a call is in progress; then the core started without a window, whose server starts
//! when `datardo.mcp.enabled` is turned on, lists its tools and answers a tool that needs no deployment. The servers
//! listen on free ports of 127.0.0.1 only; the engines of the host's tests are the runner's port, answered by the test.
//! Ported from `test/integration/mcp/server.test.ts` and `live.ts`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::core::Events;
use datardo::features::AppFeatures;
use datardo::mcp::calls::CallPorts;
use datardo::mcp::host::{HostPorts, TokenStore};
use datardo::mcp::{McpHost, TOKEN_KEY};
use datardo::real_core::{CoreOptions, RealCore};
use datardo::shell::NoWindow;
use datardo_runner::Thrown;
use datardo_runner::ports::{
    AppAction, AppActions, CancellationToken, EngineReply, Engines, MemoryState, PortFuture, StateHolder, SystemClock,
};
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::feature::Platform;
use datardo_shared::json::Json;
use datardo_shared::state::app::Runtime;
use datardo_shared::state::mcp::McpServerState;
use datardo_shared::state::{AppState, initial_state};
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;

/// The secret storage, as a map.
#[derive(Default)]
struct MapTokens(Mutex<HashMap<String, Secret>>);

impl TokenStore for MapTokens {
    fn get(&self, key: &str) -> Option<Secret> {
        self.0.lock().unwrap().get(key).cloned()
    }

    fn set(&self, key: &str, secret: Secret) -> Result<bool, String> {
        self.0.lock().unwrap().insert(key.to_owned(), secret);
        Ok(true)
    }
}

/// The engines: every MongoDB request answered with one database, once the gate is open.
struct GatedEngines {
    sent: AtomicUsize,
    open: watch::Receiver<bool>,
}

impl Engines for GatedEngines {
    fn send<'a>(
        &'a self,
        _request: &'a ConnectionRequest,
        _cancel: &'a CancellationToken,
    ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
        self.sent.fetch_add(1, Ordering::SeqCst);
        let mut open = self.open.clone();
        Box::pin(async move {
            open.wait_for(|open| *open).await.map_err(|_| Thrown::message("closed"))?;
            let reply = json!({ "databases": [{ "name": "shop", "sizeOnDisk": 8192, "empty": false }],
                "totalSize": 8192, "ok": 1 });
            Ok(EngineReply::Mongo(reply))
        })
    }
}

struct NoActions;

impl AppActions for NoActions {
    fn get(&self, _name: &str) -> Option<AppAction> {
        None
    }
}

/// Local, a MongoDB connection, connected.
fn live_state() -> AppState {
    let mut state = initial_state();
    state.connections = serde_json::from_value(json!({
        "loaded": true,
        "saved": [{ "id": "c-local", "name": "Local", "engine": "mongodb", "hosts": "127.0.0.1", "readOnly": false,
            "keepsUndo": true, "address": "mongodb://127.0.0.1/", "folder": "Work",
            "secrets": { "connectionString": true, "password": false, "secretOptions": [], "keyPassword": false,
                "sshPassword": false, "passphrase": false } }],
        "live": { "c-local": { "state": "connected" } },
        "keychain": true,
        "readOnlyFile": false,
    }))
    .unwrap();
    state
}

/// The MCP server on a free port, with engines the test answers.
struct Live {
    host: Arc<McpHost>,
    state: Arc<MemoryState>,
    secrets: Arc<MapTokens>,
    engines: Arc<GatedEngines>,
    gate: watch::Sender<bool>,
    port: u16,
}

impl Live {
    async fn new() -> Self {
        let state = Arc::new(MemoryState::new(live_state()));
        let secrets = Arc::new(MapTokens::default());
        let (gate, open) = watch::channel(true);
        let engines = Arc::new(GatedEngines { sent: AtomicUsize::new(0), open });
        let host = McpHost::new(HostPorts {
            secrets: Arc::clone(&secrets) as _,
            random_bytes: Arc::new(datardo_storage::file_crypto::random),
            calls: CallPorts {
                state: Arc::clone(&state) as _,
                engines: Arc::clone(&engines) as _,
                actions: Arc::new(NoActions),
                version: "0.1.0".to_owned(),
                platform: Platform::Windows,
                zone: datardo_shared::zone::LocalZone::UTC,
                clock: Arc::new(SystemClock),
                redis_wait: Duration::from_secs(30),
            },
            retry: Duration::from_millis(200),
        });
        let port = free_port();
        host.start(port).await.unwrap();
        Self { host, state, secrets, engines, gate, port }
    }

    fn token(&self) -> String {
        self.secrets.get(TOKEN_KEY).map(|token| token.expose().to_owned()).unwrap_or_default()
    }

    fn state(&self) -> Arc<AppState> {
        self.state.get()
    }

    fn sent(&self) -> usize {
        self.engines.sent.load(Ordering::SeqCst)
    }

    /// The lines of the Log under the source MCP.
    fn mcp_lines(&self) -> Vec<String> {
        mcp_lines(&self.state())
    }

    /// The notifications whose text holds these words, with their count.
    fn notices(&self, words: &str) -> Vec<(String, u64, String, Option<String>)> {
        self.state()
            .runner
            .notifications
            .iter()
            .filter(|item| item.text.contains(words))
            .map(|item| {
                let actions = serde_json::to_string(&item.actions).unwrap();
                (item.text.clone(), item.count, actions, item.feature.as_ref().map(ToString::to_string))
            })
            .collect()
    }

    /// A request with the token and a right Host, changed by `more`.
    async fn asked(&self, more: Asked<'_>) -> Reply {
        let host = format!("127.0.0.1:{}", self.port);
        let authorization = format!("Bearer {}", self.token());
        let mut headers = vec![("Host", host.as_str()), ("Authorization", authorization.as_str())];
        for (name, value) in more.headers {
            headers.retain(|(each, _)| *each != name);
            headers.push((name, value));
        }
        let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
        let body = more.body.unwrap_or(&ping);
        http(self.port, more.method.unwrap_or("POST"), more.path.unwrap_or("/mcp"), &headers, body.as_bytes())
            .await
            .unwrap()
    }

    async fn rpc(&self, method: &str, params: Json) -> Json {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
        let reply = self.asked(Asked { body: Some(&body), ..Asked::default() }).await;
        serde_json::from_str(&reply.text).unwrap()
    }

    /// Calls a tool with the token: its text, and whether it is an error.
    async fn tool(&self, name: &str, args: Json) -> (String, bool) {
        let answer = self.rpc("tools/call", json!({ "name": name, "arguments": args })).await;
        let result = &answer["result"];
        (result["content"][0]["text"].as_str().unwrap_or_default().to_owned(), result["isError"] == json!(true))
    }

    /// Starts the server again on its own port, once a test has moved it.
    async fn back(&self) {
        self.host.start(self.port).await.unwrap();
        until(|| self.host.listening() == Some(self.port)).await;
    }
}

fn mcp_lines(state: &AppState) -> Vec<String> {
    state.runner.log.iter().filter(|line| line.source == "MCP").map(|line| line.text.clone()).collect()
}

#[derive(Default)]
struct Asked<'a> {
    headers: Vec<(&'a str, &'a str)>,
    method: Option<&'a str>,
    path: Option<&'a str>,
    body: Option<&'a str>,
}

/// What an HTTP answer was.
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    text: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(each, _)| each.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    fn json(&self) -> Json {
        serde_json::from_str(&self.text).unwrap()
    }
}

/// A port of 127.0.0.1 nothing listens on now.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Sends a raw HTTP request to 127.0.0.1, with its `Content-Length`, and reads the answer to its end.
async fn http(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> std::io::Result<Reply> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
    let mut head = format!("{method} {path} HTTP/1.1\r\nContent-Length: {}\r\n", body.len());
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    let mut read = Vec::new();
    stream.read_to_end(&mut read).await?;
    let text = String::from_utf8(read).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let headers = lines
        .map(|line| line.split_once(": ").unwrap())
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
        .collect();
    Ok(Reply { status, headers, text: body.to_owned() })
}

async fn until(test: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !test() {
        assert!(Instant::now() < end, "Timed out.");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Waits until nothing answers on the port.
async fn until_refused(port: u16) {
    let end = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
        assert!(Instant::now() < end, "The port still answers.");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

mod mcp_server {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn listens_on_127_0_0_1_at_once_on_the_port_it_is_given_and_nowhere_else() {
        let live = Live::new().await;
        assert_eq!(live.host.listening(), Some(live.port));
        assert_eq!(live.state().mcp.server, McpServerState::Running { port: live.port });
        assert!(live.mcp_lines().contains(&format!("Listening on http://127.0.0.1:{}/mcp", live.port)));
        assert!(TcpStream::connect(("127.0.0.1", free_port())).await.is_err());
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn answers_post_mcp_with_the_token_in_plain_json_each_answer_with_connection_close() {
        let live = Live::new().await;
        let reply = live.asked(Asked::default()).await;
        assert_eq!(reply.status, 200);
        assert!(reply.header("content-type").unwrap().starts_with("application/json"));
        assert_eq!(reply.header("connection"), Some("close"));
        assert_eq!(reply.json(), json!({ "jsonrpc": "2.0", "id": 1, "result": {} }));
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn checks_host_then_origin_then_the_path_then_the_token_then_the_method_then_the_size_then_the_json() {
        let live = Live::new().await;
        let local = format!("localhost:{}", live.port);
        let bad = |headers| Asked { headers, ..Asked::default() };
        let wrong_host = live
            .asked(Asked {
                path: Some("/x"),
                ..bad(vec![("Host", "evil.example:80"), ("Authorization", "Bearer nope")])
            })
            .await;
        assert_eq!((wrong_host.status, wrong_host.json()), (403, json!({ "error": "Forbidden host" })));
        assert_eq!(live.asked(bad(vec![("Host", &local)])).await.status, 200);
        let wrong_origin =
            live.asked(bad(vec![("Origin", "https://evil.example"), ("Authorization", "Bearer nope")])).await;
        assert_eq!((wrong_origin.status, wrong_origin.json()), (403, json!({ "error": "Forbidden origin" })));
        assert_eq!(live.asked(bad(vec![("Origin", "http://localhost:5173")])).await.status, 200);
        assert_eq!(live.asked(bad(vec![("Origin", "https://127.0.0.1")])).await.status, 200);
        let wrong_path =
            live.asked(Asked { path: Some("/other"), ..bad(vec![("Authorization", "Bearer nope")]) }).await;
        assert_eq!((wrong_path.status, wrong_path.json()), (404, json!({ "error": "Not found" })));
        let wrong_token =
            live.asked(Asked { method: Some("GET"), ..bad(vec![("Authorization", "Bearer nope")]) }).await;
        assert_eq!(wrong_token.status, 401);
        let wrong_method = live.asked(Asked { method: Some("PUT"), ..Asked::default() }).await;
        assert_eq!(
            (wrong_method.status, wrong_method.header("allow"), wrong_method.json()),
            (405, Some("POST"), json!({ "error": "Method not allowed" }))
        );
        let large = format!("\"{}\"", "x".repeat(1024 * 1024 + 10));
        let too_large = live.asked(Asked { body: Some(&large), ..Asked::default() }).await;
        assert_eq!((too_large.status, too_large.json()), (413, json!({ "error": "Request too large" })));
        let not_json = live.asked(Asked { body: Some("{ not json"), ..Asked::default() }).await;
        assert_eq!(not_json.status, 400);
        assert_eq!(not_json.json()["error"]["code"], json!(-32700));
        assert_eq!(not_json.json()["id"], Json::Null);
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn answers_an_array_of_messages_with_the_array_of_their_answers_and_only_notifications_with_202() {
        let live = Live::new().await;
        let batch = json!([
            { "jsonrpc": "2.0", "id": 1, "method": "ping" },
            { "jsonrpc": "2.0", "method": "notifications/initialized" },
            { "jsonrpc": "2.0", "id": 2, "method": "ping" },
        ])
        .to_string();
        let answered = live.asked(Asked { body: Some(&batch), ..Asked::default() }).await;
        assert_eq!(answered.status, 200);
        assert_eq!(
            answered.json(),
            json!([{ "jsonrpc": "2.0", "id": 1, "result": {} }, { "jsonrpc": "2.0", "id": 2, "result": {} }])
        );
        let notification = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
        let accepted = live.asked(Asked { body: Some(&notification), ..Asked::default() }).await;
        assert_eq!((accepted.status, accepted.text.as_str()), (202, ""));
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_a_batch_of_21_messages_with_400_and_runs_none_of_them_logging_nothing() {
        let live = Live::new().await;
        let (sent, lines) = (live.sent(), live.mcp_lines().len());
        let calls: Vec<Json> = (1..=21)
            .map(|id| {
                json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": { "name": "list_databases", "arguments": { "connection": "Local" } } })
            })
            .collect();
        let body = Json::Array(calls).to_string();
        let refused = live.asked(Asked { body: Some(&body), ..Asked::default() }).await;
        assert_eq!(refused.status, 400);
        assert_eq!(
            refused.json(),
            json!({ "jsonrpc": "2.0", "id": null,
                "error": { "code": -32600, "message": "Too many requests in one batch: at most 20" } })
        );
        assert_eq!((live.sent(), live.mcp_lines().len()), (sent, lines));
        let pings: Vec<Json> = (1..=20).map(|id| json!({ "jsonrpc": "2.0", "id": id, "method": "ping" })).collect();
        let body = Json::Array(pings).to_string();
        let twenty = live.asked(Asked { body: Some(&body), ..Asked::default() }).await;
        assert_eq!(twenty.status, 200);
        assert_eq!(twenty.json().as_array().map(Vec::len), Some(20));
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn runs_beside_another_server_each_with_its_own_token() {
        let live = Live::new().await;
        let other = Live::new().await;
        let (mine, theirs) = (live.token(), other.token());
        assert_ne!(mine, theirs);
        let host = format!("127.0.0.1:{}", other.port);
        let crossed = format!("Bearer {mine}");
        let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
        let headers = [("Host", host.as_str()), ("Authorization", crossed.as_str())];
        assert_eq!(http(other.port, "POST", "/mcp", &headers, ping.as_bytes()).await.unwrap().status, 401);
        assert_eq!(other.rpc("ping", json!({})).await["result"], json!({}));
        assert_eq!(live.rpc("ping", json!({})).await["result"], json!({}));
        other.host.stop();
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn on_a_taken_port_does_not_start_warns_once_tries_again_and_starts_when_it_is_free() {
        let live = Live::new().await;
        let port = free_port();
        let blocker = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        live.host.start(port).await.unwrap();
        let said = format!("Not started: Port {port} is used by another program.");
        until(|| live.mcp_lines().contains(&said)).await;
        let McpServerState::NotRunning { port: tried, taken, .. } = live.state().mcp.server.clone() else {
            panic!("{:?}", live.state().mcp.server)
        };
        assert_eq!((tried, taken), (port, true));
        let warnings = live.notices(&format!("Port {port} is used"));
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].1, 1);
        assert_eq!(
            warnings[0].0,
            format!("Datardo's MCP server is not running. Port {port} is used by another program.")
        );
        assert!(warnings[0].2.contains("Change port"));
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert_eq!(live.mcp_lines().iter().filter(|line| **line == said).count(), 1);
        drop(blocker);
        until(|| live.host.listening() == Some(port)).await;
        let after = live.notices(&format!("Port {port} is used"));
        assert_eq!((after.len(), after[0].1), (1, 1));
        assert_eq!(live.state().mcp.server, McpServerState::Running { port });
        live.back().await;
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stops_listening_at_once_and_lets_the_calls_in_progress_finish() {
        let live = Arc::new(Live::new().await);
        let sent = live.sent();
        live.gate.send_replace(false);
        let calling = Arc::clone(&live);
        let call = tokio::spawn(async move { calling.tool("list_databases", json!({ "connection": "Local" })).await });
        until(|| live.sent() > sent).await;
        live.host.stop();
        assert_eq!(live.host.listening(), None);
        assert_eq!(live.state().mcp.server, McpServerState::Off);
        assert!(live.mcp_lines().contains(&"Stopped".to_owned()));
        until_refused(live.port).await;
        live.gate.send_replace(true);
        let (text, is_error) = call.await.unwrap();
        assert!(!is_error, "{text}");
        live.back().await;
        live.host.stop();
    }
}

mod mcp_access_token {
    use super::*;

    fn is_base64url_of_32_bytes(token: &str) -> bool {
        token.len() == 43 && token.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stores_a_token_at_the_first_start_and_never_logs_it() {
        let live = Live::new().await;
        assert!(is_base64url_of_32_bytes(&live.token()));
        assert!(!serde_json::to_string(&*live.state()).unwrap().contains(&live.token()));
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_a_request_without_the_token_with_another_scheme_or_another_token_logging_nothing() {
        let live = Live::new().await;
        let (sent, lines) = (live.sent(), live.state().runner.log.len());
        let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "list_databases", "arguments": { "connection": "Local" } } })
        .to_string();
        let host = format!("127.0.0.1:{}", live.port);
        let token = live.token();
        let (basic, longer) = (format!("Basic {token}"), format!("Bearer {token}x"));
        for authorization in [None, Some(basic.as_str()), Some(longer.as_str()), Some("Bearer ")] {
            let mut headers = vec![("Host", host.as_str())];
            headers.extend(authorization.map(|value| ("Authorization", value)));
            let reply = http(live.port, "POST", "/mcp", &headers, call.as_bytes()).await.unwrap();
            assert_eq!(
                (reply.status, reply.header("www-authenticate"), reply.json()),
                (401, Some("Bearer"), json!({ "error": "Unauthorized" }))
            );
        }
        assert_eq!((live.sent(), live.state().runner.log.len()), (sent, lines));
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn after_a_new_token_the_old_one_gets_401_at_once_and_the_new_one_works() {
        let live = Live::new().await;
        let old = live.token();
        live.host.new_token().unwrap();
        let fresh = live.token();
        assert_ne!(fresh, old);
        assert!(is_base64url_of_32_bytes(&fresh));
        let stale = format!("Bearer {old}");
        let refused = live.asked(Asked { headers: vec![("Authorization", &stale)], ..Asked::default() }).await;
        assert_eq!(refused.status, 401);
        assert_eq!(live.rpc("ping", json!({})).await["result"], json!({}));
        assert!(live.mcp_lines().contains(&"New access token: the old one no longer works".to_owned()));
        assert!(!serde_json::to_string(&*live.state()).unwrap().contains(&fresh));
        live.host.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_the_server_off_a_new_token_is_stored_and_nothing_starts() {
        let live = Live::new().await;
        live.host.stop();
        let old = live.token();
        live.host.new_token().unwrap();
        assert_ne!(live.token(), old);
        assert_eq!(live.host.listening(), None);
        assert_eq!(live.state().mcp.server, McpServerState::Off);
    }
}

mod mcp_change_port {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn moves_to_a_new_port_says_where_it_moved_from_and_the_old_one_no_longer_answers() {
        let live = Live::new().await;
        let port = free_port();
        live.host.start(port).await.unwrap();
        until(|| live.host.listening() == Some(port)).await;
        let moved: Vec<_> = live
            .notices(&format!("port {port}"))
            .into_iter()
            .filter(|notice| notice.0.contains(&live.port.to_string()))
            .collect();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].3.as_deref(), Some("mcp.change-port"));
        until_refused(live.port).await;
        live.back().await;
        live.host.stop();
    }
}

mod mcp_log {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn writes_a_line_for_each_call_under_the_source_mcp_never_the_token() {
        let live = Live::new().await;
        live.tool("list_connections", json!({})).await;
        let lines = live.mcp_lines();
        assert!(lines.iter().any(|line| line.contains("list_connections")), "{lines:?}");
        assert!(!lines.join("\n").contains(&live.token()));
        live.host.stop();
    }
}

struct FakeCipher;

impl SecretCipher for FakeCipher {
    fn is_available(&self) -> bool {
        true
    }
    fn encrypt(&self, secret: &Secret) -> Result<Vec<u8>, CipherError> {
        Ok(secret.expose().bytes().map(|byte| byte ^ 0x5a).collect())
    }
    fn decrypt(&self, bytes: &[u8]) -> Option<Secret> {
        String::from_utf8(bytes.iter().map(|byte| byte ^ 0x5a).collect()).ok().map(Secret::new)
    }
}

fn data_folder() -> tempfile::TempDir {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/stored");
    let folder = tempfile::tempdir().unwrap();
    for file in ["connections/v1/connections.json", "secrets/v1/secrets.json"] {
        let name = Path::new(file).file_name().unwrap();
        std::fs::copy(fixtures.join(file), folder.path().join(name)).unwrap();
    }
    folder
}

fn started(folder: &Path) -> Arc<RealCore> {
    let (events, mut received) = Events::channel();
    tokio::spawn(async move { while received.recv().await.is_some() {} });
    RealCore::start(CoreOptions {
        data_folder: folder.to_path_buf(),
        version: "0.0.0-test".to_owned(),
        runtime: Runtime::default(),
        shell: Arc::new(NoWindow::default()),
        cipher: Box::new(FakeCipher),
        electron: Box::new(|| ElectronScheme::Linux { password: None }),
        features: Arc::new(AppFeatures),
        playground_program: PathBuf::from(env!("CARGO_BIN_EXE_datardo")),
        events,
        zone: datardo_shared::zone::LocalZone::UTC,
    })
    .unwrap()
}

mod mcp_server_in_the_core {
    use super::*;

    /// One JSON-RPC message to the core's server, with its token.
    async fn rpc(core: &RealCore, port: u16, method: &str, params: Json) -> Json {
        let token = core.services().secrets.get(TOKEN_KEY).unwrap();
        let (host, authorization) = (format!("127.0.0.1:{port}"), format!("Bearer {}", token.expose()));
        let body = json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }).to_string();
        let headers = [("Host", host.as_str()), ("Authorization", authorization.as_str())];
        http(port, "POST", "/mcp", &headers, body.as_bytes()).await.unwrap().json()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn starts_when_the_setting_is_turned_on_lists_its_tools_and_answers_a_tool_that_needs_no_deployment() {
        let folder = data_folder();
        let core = started(folder.path());
        let port = free_port();
        let services = core.services();
        datardo::areas::write_setting(services, "datardo.mcp.port", json!(port)).unwrap();
        assert_eq!(services.state.get().mcp.server, McpServerState::Off);
        datardo::areas::write_setting(services, "datardo.mcp.enabled", json!(true)).unwrap();
        until(|| services.state.get().mcp.server == McpServerState::Running { port }).await;

        let initialized = rpc(&core, port, "initialize", json!({ "protocolVersion": "2025-06-18" })).await;
        assert_eq!(initialized["result"]["serverInfo"]["version"], json!("0.0.0-test"));
        assert!(initialized["result"]["instructions"].as_str().is_some_and(|text| !text.is_empty()));
        let listed = rpc(&core, port, "tools/list", json!({})).await;
        let names: Vec<&str> =
            listed["result"]["tools"].as_array().unwrap().iter().filter_map(|tool| tool["name"].as_str()).collect();
        assert!(names.contains(&"list_connections") && names.contains(&"find_documents"), "{names:?}");
        let called = rpc(&core, port, "tools/call", json!({ "name": "list_connections", "arguments": {} })).await;
        assert!(called["result"]["content"].is_array() && called["result"]["isError"] != json!(true), "{called}");
        let text = called["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"name\": \"Local\"") && text.contains("\"id\": \"c-plain\""), "{text}");

        let lines = mcp_lines(&services.state.get());
        assert!(lines.iter().any(|line| line.starts_with("list_connections {} → ok")), "{lines:?}");
        let token = services.secrets.get(TOKEN_KEY).unwrap();
        assert!(!services.state.json().to_string().contains(token.expose()));

        datardo::areas::write_setting(services, "datardo.mcp.enabled", json!(false)).unwrap();
        until(|| services.state.get().mcp.server == McpServerState::Off).await;
        until_refused(port).await;
    }
}

mod mcp_setup {
    use super::*;
    use datardo::actions::app_actions;

    async fn run(core: &RealCore, name: &str, args: Json) -> Result<Json, Thrown> {
        let action = app_actions(core.services()).unwrap().get(name).unwrap();
        action(args, CancellationToken::new(), None).await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn copies_the_configuration_with_the_token_read_in_the_core_and_the_tools_open_no_console() {
        let folder = data_folder();
        let core = started(folder.path());
        run(&core, "mcp.copy-configuration", json!({ "form": "claude" })).await.unwrap();
        let token = core.services().secrets.get(TOKEN_KEY).unwrap();
        let copied = core.services().shell.read_clipboard().unwrap();
        let url = "http://127.0.0.1:37018/mcp";
        let header = format!("--header \"Authorization: Bearer {}\"", token.expose());
        assert_eq!(copied, format!("claude mcp add --transport http datardo {url} {header}"));
        assert!(!core.services().state.json().to_string().contains(token.expose()));
        let console = json!({ "intent": { "feature": "tab.open", "target": { "kind": "app" },
            "args": { "shows": { "kind": "console", "connection": "c-local" } } } });
        let refused = run(&core, "mcp.open-tab", console).await.unwrap_err();
        assert_eq!(refused.text(), "The MCP server opens no such tab.");
        let history = run(&core, "mcp.undo-history", json!({ "limit": 5 })).await.unwrap();
        assert_eq!(history["total"], json!(0));
        let missing = run(&core, "mcp.undo-write", json!({ "id": "op-none" })).await.unwrap_err();
        assert_eq!(missing.text(), "its file is missing");
        let out_of_range = run(&core, "mcp.start", json!({ "port": 70_000 })).await.unwrap_err();
        assert_eq!(out_of_range.text(), "The port 70000 is not from 1 to 65535.");
        assert_eq!(core.services().state.get().mcp.server, McpServerState::Off);
    }
}
