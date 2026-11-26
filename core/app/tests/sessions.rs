//! The long-lived sessions of the core against a real Redis, started as `docs/testing.md` says
//! (`DATARDO_TEST_REDIS_BINARY`, else `redis-server` from the `PATH`, on a free port): a console opened with its tab
//! and closed with its connection, and a Pub/Sub page that subscribes, receives a message and waits when its
//! connection is disconnected.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::core::{Core, Events};
use datardo::features::AppFeatures;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::services::Services;
use datardo::shell::NoWindow;
use datardo_runner::ports::StateHolder;
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::app::Runtime;
use datardo_shared::state::consoles::ConsoleStatus;
use datardo_shared::state::pubsub::{PageConnection, Row};
use datardo_shared::target::Target;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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

/// A `redis-server` of its own on a free port, without persistence, stopped when dropped.
struct Redis {
    child: std::process::Child,
    port: u16,
}

impl Drop for Redis {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn redis() -> Option<Redis> {
    let binary = std::env::var_os("DATARDO_TEST_REDIS_BINARY").unwrap_or_else(|| "redis-server".into());
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = std::process::Command::new(binary)
        .args(["--port", &port.to_string(), "--bind", "127.0.0.1", "--save", "", "--appendonly", "no"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some(Redis { child, port });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// Sends one command to the server on a connection of its own, and reads its reply's first bytes.
fn command(port: u16, words: &[&str]) -> String {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut sent = format!("*{}\r\n", words.len());
    for word in words {
        sent.push_str(&format!("${}\r\n{word}\r\n", word.len()));
    }
    stream.write_all(sent.as_bytes()).unwrap();
    let mut reply = [0_u8; 64];
    let read = stream.read(&mut reply).unwrap();
    String::from_utf8_lossy(&reply[..read]).into_owned()
}

fn started(folder: &Path) -> Arc<RealCore> {
    let (events, mut received) = Events::channel();
    tokio::spawn(async move { while received.recv().await.is_some() {} });
    RealCore::start(CoreOptions {
        data_folder: folder.to_path_buf(),
        version: "0.0.0-test".to_owned(),
        runtime: Runtime { electron: String::new(), chromium: String::new(), node: String::new() },
        shell: Arc::new(NoWindow::default()),
        cipher: Box::new(FakeCipher),
        electron: Box::new(|| ElectronScheme::Linux { password: None }),
        features: Arc::new(AppFeatures),
        playground_program: PathBuf::from(env!("CARGO_BIN_EXE_datardo")),
        zone: datardo_shared::zone::LocalZone::UTC,
        events,
    })
    .unwrap()
}

fn redis_form(name: &str, port: u16) -> Json {
    json!({
        "engine": "redis", "name": name, "connectionString": format!("redis://127.0.0.1:{port}"), "password": "",
        "redisMode": "string", "host": "127.0.0.1", "port": port.to_string(), "username": "", "database": "0",
        "folder": "", "color": "", "readOnly": false, "queriesFolder": "",
        "tls": { "on": false, "caFile": "", "certificateKeyFile": "", "keyPassword": "",
                 "allowInvalidCertificates": false, "allowInvalidHostnames": false },
        "ssh": { "on": false, "host": "", "port": "22", "username": "", "authentication": "password",
                 "password": "", "privateKeyFile": "", "passphrase": "" },
        "oplog": { "on": false, "redis": "", "channel": "", "namespace": "" }
    })
}

fn on(feature: &str, connection: &str, args: Option<Json>) -> Intent {
    Intent { feature: feature.into(), target: Target::Connection { connection: connection.into() }, place: None, args }
}

/// A Redis connection saved and connected.
async fn connected(core: &RealCore, port: u16) -> String {
    let args = json!({ "form": redis_form("Cache", port), "connection": null });
    let saved = core.start(Services::app_intent("connection.save", Some(args))).await;
    assert!(matches!(saved, IntentResult::Done), "{saved:?}");
    let state = core.services().state.get();
    let id = state.connections.saved.iter().find(|each| each.saved.name == "Cache").unwrap().saved.id.to_string();
    let result = core.start(on("connection.connect", &id, None)).await;
    assert!(matches!(result, IntentResult::Done), "{result:?}");
    let state = core.services().state.get();
    assert_eq!(
        datardo_shared::state::connections::connection_state(&state.connections, &id.as_str().into()),
        ConnectionStateName::Connected
    );
    id
}

/// Waits until the state holds what `holds` looks for, at most 10 seconds.
async fn until(core: &RealCore, holds: impl Fn(&AppState) -> bool) -> bool {
    for _ in 0..200 {
        if holds(&core.services().state.get()) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn a_console_opens_with_its_tab_and_closes_with_its_connection() {
    let Some(server) = redis() else {
        eprintln!("No redis-server: the consoles are not tried.");
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let core = started(folder.path());
    let id = connected(&core, server.port).await;
    let opened = core
        .start(Services::app_intent("tab.open", Some(json!({ "shows": { "kind": "console", "connection": id } }))))
        .await;
    assert!(matches!(opened, IntentResult::Done), "{opened:?}");
    let ready = until(&core, |state| {
        state.consoles.get(&id).is_some_and(|console| console.status == ConsoleStatus::Ready && console.opened == 1)
    })
    .await;
    assert!(ready, "{:?}", core.services().state.get().consoles.get(&id));
    let clients = command(server.port, &["CLIENT", "LIST"]);
    assert!(clients.starts_with('$'), "{clients}");
    let disconnected = core.start(on("connection.disconnect", &id, None)).await;
    assert!(matches!(disconnected, IntentResult::Done), "{disconnected:?}");
    let closed =
        until(&core, |state| state.consoles.get(&id).is_some_and(|console| console.status == ConsoleStatus::Closed))
            .await;
    assert!(closed);
    // The console's client is closed after the console says so, as `connection.disconnect` does not wait for it.
    let client = datardo_features::console::types::console_client(&id.as_str().into());
    assert!(until(&core, |_| !core.services().engines.is_connected(&client)).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pubsub_page_subscribes_receives_and_waits_while_its_connection_is_disconnected() {
    let Some(server) = redis() else {
        eprintln!("No redis-server: the Pub/Sub pages are not tried.");
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let core = started(folder.path());
    let id = connected(&core, server.port).await;
    let shows = json!({ "kind": "page", "connection": id, "title": "Pub/Sub", "page": "pubsub" });
    let opened = core.start(Services::app_intent("tab.open", Some(json!({ "shows": shows })))).await;
    assert!(matches!(opened, IntentResult::Done), "{opened:?}");
    assert!(until(&core, |state| state.pubsub_pages.contains_key(&id)).await);
    let subscribed = core.start(on("pubsub.subscribe", &id, Some(json!({ "names": "news", "kind": "channel" })))).await;
    assert!(matches!(subscribed, IntentResult::Done), "{subscribed:?}");
    let page = core.services().state.get().pubsub_pages.get(&id).cloned().unwrap();
    assert_eq!(page.fields.page_connection, PageConnection::Open);
    assert!(page.fields.subscriptions.iter().all(|each| each.answered), "{:?}", page.fields.subscriptions);
    // What the tab restores is kept with it.
    let state = core.services().state.get();
    let tab = state.tabs.tabs.iter().find(|tab| tab.memory.as_ref().is_some_and(|memory| memory.choices.is_some()));
    assert!(tab.is_some());
    assert_eq!(command(server.port, &["PUBLISH", "news", "hello"]), ":1\r\n");
    let arrived = until(&core, |state| {
        state.pubsub_pages.get(&id).is_some_and(|page| {
            page.kept.listed.iter().any(|row| matches!(row, Row::Message(message) if message.message.0 == b"hello"))
                && page.fields.subscriptions.first().is_some_and(|each| each.received == 1)
        })
    })
    .await;
    assert!(arrived, "{:?}", core.services().state.get().pubsub_pages.get(&id).map(|page| &page.kept));
    let disconnected = core.start(on("connection.disconnect", &id, None)).await;
    assert!(matches!(disconnected, IntentResult::Done), "{disconnected:?}");
    let waiting = until(&core, |state| {
        state.pubsub_pages.get(&id).is_some_and(|page| page.fields.page_connection == PageConnection::NotConnected)
    })
    .await;
    assert!(waiting);
    let reconnected = core.start(on("connection.connect", &id, None)).await;
    assert!(matches!(reconnected, IntentResult::Done), "{reconnected:?}");
    let open = until(&core, |state| {
        state.pubsub_pages.get(&id).is_some_and(|page| {
            page.fields.page_connection == PageConnection::Open
                && page.kept.listed.iter().any(|row| matches!(row, Row::Gap(_)))
        })
    })
    .await;
    assert!(open, "{:?}", core.services().state.get().pubsub_pages.get(&id).map(|page| &page.fields));
    core.services().engines.disconnect_all().await;
}
