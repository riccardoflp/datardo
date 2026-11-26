//! The MCP server of the core against real servers, when `MONGOMS_SYSTEM_BINARY` names a `mongod` and
//! `DATARDO_TEST_REDIS_BINARY` (else `redis-server` from the `PATH`) a Redis: a connection the tool connects itself
//! (`mcp.connect`), the documents of a collection, the advice of the Index advisor (`advisor.analyze`), what
//! `sharding_status` says of a server that is not a mongos, and the keys of a Redis database, every request sent by the
//! engines of the core. Ported from the cases of `test/integration/mcp/tools.test.ts` that go through the app actions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::core::Events;
use datardo::features::AppFeatures;
use datardo::mcp::TOKEN_KEY;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::services::Services;
use datardo::shell::NoWindow;
use datardo_runner::ports::{CancellationToken, StateHolder};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest, redis_command};
use datardo_shared::json::Json;
use datardo_shared::state::app::Runtime;
use datardo_shared::state::mcp::McpServerState;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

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

/// A server of its own on a free port, stopped when dropped.
struct Server {
    child: std::process::Child,
    port: u16,
    _folder: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn server(binary: std::ffi::OsString, args: impl Fn(&Path, u16) -> Vec<String>) -> Option<Server> {
    let port = free_port();
    let folder = tempfile::tempdir().unwrap();
    let child = std::process::Command::new(binary)
        .args(args(folder.path(), port))
        .stdout(std::process::Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some(Server { child, port, _folder: folder });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_owned()).collect()
}

fn form(engine: &str, name: &str, address: &str, port: u16) -> Json {
    json!({
        "engine": engine, "name": name, "connectionString": address, "password": "",
        "redisMode": "string", "host": "127.0.0.1", "port": port.to_string(), "username": "", "database": "0",
        "folder": "", "color": "", "readOnly": false, "queriesFolder": "",
        "tls": { "on": false, "caFile": "", "certificateKeyFile": "", "keyPassword": "",
                 "allowInvalidCertificates": false, "allowInvalidHostnames": false },
        "ssh": { "on": false, "host": "", "port": "22", "username": "", "authentication": "password",
                 "password": "", "privateKeyFile": "", "passphrase": "" },
        "oplog": { "on": false, "redis": "", "channel": "", "namespace": "" }
    })
}

/// Saves a connection, not connected; its id.
async fn saved(core: &RealCore, form: Json, name: &str) -> String {
    let args = json!({ "form": form, "connection": null });
    core.services().start(Services::app_intent("connection.save", Some(args))).await;
    let state = core.services().state.get();
    state.connections.saved.iter().find(|each| each.saved.name == name).unwrap().saved.id.to_string()
}

async fn until(test: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !test() {
        assert!(Instant::now() < end, "Timed out.");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Turns the server on, on a free port; the port.
async fn serving(core: &RealCore) -> u16 {
    let port = free_port();
    let services = core.services();
    datardo::areas::write_setting(services, "datardo.mcp.port", json!(port)).unwrap();
    datardo::areas::write_setting(services, "datardo.mcp.enabled", json!(true)).unwrap();
    until(|| services.state.get().mcp.server == McpServerState::Running { port }).await;
    port
}

/// Calls a tool over HTTP with the token: its text, and whether it is an error.
async fn tool(core: &RealCore, port: u16, name: &str, args: Json) -> (String, bool) {
    let token = core.services().secrets.get(TOKEN_KEY).unwrap();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": name, "arguments": args } })
    .to_string();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n",
        token.expose(),
        body.len()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body.as_bytes()).await.unwrap();
    let mut read = String::new();
    stream.read_to_string(&mut read).await.unwrap();
    let answer: Json = serde_json::from_str(read.split_once("\r\n\r\n").unwrap().1).unwrap();
    let result = &answer["result"];
    (result["content"][0]["text"].as_str().unwrap_or_default().to_owned(), result["isError"] == json!(true))
}

mod mcp_data_tools {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn connects_a_saved_connection_itself_and_reads_its_documents_and_the_advice() {
        let Some(binary) = std::env::var_os("MONGOMS_SYSTEM_BINARY") else {
            eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: the tools are not tried on MongoDB.");
            return;
        };
        let mongod = server(binary, |folder, port| {
            let (folder, port) = (folder.to_string_lossy().into_owned(), port.to_string());
            words(&["--dbpath", &folder, "--port", &port, "--bind_ip", "127.0.0.1"])
        })
        .expect("the mongod did not start");
        let folder = tempfile::tempdir().unwrap();
        let core = started(folder.path());
        let address = format!("mongodb://127.0.0.1:{}/?directConnection=true", mongod.port);
        let id = saved(&core, form("mongodb", "Here", &address, mongod.port), "Here").await;
        let port = serving(&core).await;

        let (listed, failed) = tool(&core, port, "list_databases", json!({ "connection": "Here" })).await;
        assert!(!failed, "{listed}");
        assert!(core.services().engines.is_connected(&id.as_str().into()), "mcp.connect connected Here");
        let insert = ConnectionRequest {
            connection: id.as_str().into(),
            request: EngineRequest::Mongodb(MongoRequest {
                database: "shop".to_owned(),
                collection: Some("orders".to_owned()),
                method: "insertMany".to_owned(),
                arguments: vec![json!([{ "_id": 1, "status": "paid" }, { "_id": 2, "status": "open" }])],
                limit: None,
                time_limit_ms: None,
                session: None,
            }),
        };
        core.services().engines.send(&insert, &CancellationToken::new()).await.unwrap();

        let args = json!({ "connection": "Here", "database": "shop", "collection": "orders" });
        let (found, failed) = tool(&core, port, "find_documents", args).await;
        assert!(!failed && found.contains("paid") && found.contains("open"), "{found}");
        let (advice, failed) =
            tool(&core, port, "index_advice", json!({ "connection": "Here", "database": "shop" })).await;
        assert!(!failed, "{advice}");
        let (sharding, failed) = tool(&core, port, "sharding_status", json!({ "connection": "Here" })).await;
        assert!(!failed && sharding.contains("not a sharded cluster"), "{sharding}");
        core.services().engines.disconnect_all().await;
    }
}

mod mcp_redis_key_tools {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn scans_the_keys_of_a_redis_database_the_tool_connected_itself() {
        let binary = std::env::var_os("DATARDO_TEST_REDIS_BINARY").unwrap_or_else(|| "redis-server".into());
        let Some(redis) = server(binary, |_, port| {
            words(&["--port", &port.to_string(), "--bind", "127.0.0.1", "--save", "", "--appendonly", "no"])
        }) else {
            eprintln!("No Redis server could be started: the tools are not tried on Redis.");
            return;
        };
        let folder = tempfile::tempdir().unwrap();
        let core = started(folder.path());
        let address = format!("redis://127.0.0.1:{}", redis.port);
        let id = saved(&core, form("redis", "Cache here", &address, redis.port), "Cache here").await;
        let port = serving(&core).await;
        let (empty, failed) = tool(&core, port, "redis_scan_keys", json!({ "connection": "Cache here" })).await;
        assert!(!failed, "{empty}");
        let set = ConnectionRequest {
            connection: id.as_str().into(),
            request: EngineRequest::Redis(redis_command(0, &["SET", "orders:42", "paid"])),
        };
        core.services().engines.send(&set, &CancellationToken::new()).await.unwrap();
        let (keys, failed) = tool(&core, port, "redis_scan_keys", json!({ "connection": "Cache here" })).await;
        assert!(!failed && keys.contains("orders:42"), "{keys}");
        core.services().engines.disconnect_all().await;
    }
}
