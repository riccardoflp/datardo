//! The change streams of the Watch changes pages against a real `mongod` started as a replica set of one member
//! (`MONGOMS_SYSTEM_BINARY`): a page opened with its tab watches, receives an insert, and its stream closes with the
//! tab.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::core::{Core, Events};
use datardo::features::AppFeatures;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::services::Services;
use datardo::shell::NoWindow;
use datardo::tabs::{Remembered, close_tab};
use datardo_engines::{ClientSettings, EngineReply};
use datardo_runner::ports::StateHolder;
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, MongoRequest};
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::app::Runtime;
use datardo_shared::state::watch::StreamStatus;
use datardo_shared::target::Target;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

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

/// A `mongod` of its own on a free port, as a replica set `rs0`, stopped when dropped.
struct Mongod {
    child: std::process::Child,
    port: u16,
    _folder: tempfile::TempDir,
}

impl Drop for Mongod {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn mongod() -> Option<Mongod> {
    let binary = std::env::var_os("MONGOMS_SYSTEM_BINARY")?;
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let folder = tempfile::tempdir().unwrap();
    let child = std::process::Command::new(binary)
        .args(["--dbpath", &folder.path().to_string_lossy(), "--port", &port.to_string(), "--bind_ip", "127.0.0.1"])
        .args(["--replSet", "rs0"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .ok()?;
    Some(Mongod { child, port, _folder: folder })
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

fn command(database: &str, body: Json) -> EngineRequest {
    EngineRequest::Mongodb(MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![body],
        limit: None,
        time_limit_ms: None,
        session: None,
    })
}

async fn run(core: &RealCore, connection: &str, database: &str, body: Json) -> Option<Json> {
    let request = ConnectionRequest { connection: connection.into(), request: command(database, body) };
    match core.services().engines.send(&request, &CancellationToken::new()).await {
        Ok(EngineReply::Mongo(json)) => Some(json),
        _ => None,
    }
}

/// The member made primary of its replica set, through a client of its own.
async fn initiated(core: &RealCore, address: &str) -> bool {
    let settings = ClientSettings::new(EngineName::Mongodb, address, 10_000);
    let init = datardo_shared::ids::ConnectionId::from("init");
    for _ in 0..40 {
        if core.services().engines.connect(&init, &settings, &CancellationToken::new()).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let _ = run(core, "init", "admin", json!({ "replSetInitiate": {} })).await;
    for _ in 0..80 {
        let hello = run(core, "init", "admin", json!({ "hello": { "$numberInt": "1" } })).await;
        if hello.is_some_and(|hello| hello["isWritablePrimary"] == json!(true)) {
            core.services().engines.disconnect(&init).await;
            return true;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    false
}

fn form(name: &str, connection_string: &str) -> Json {
    json!({
        "engine": "mongodb", "name": name, "connectionString": connection_string, "password": "",
        "redisMode": "fields", "host": "localhost", "port": "6379", "username": "", "database": "0", "folder": "",
        "color": "", "readOnly": false, "queriesFolder": "",
        "tls": { "on": false, "caFile": "", "certificateKeyFile": "", "keyPassword": "",
                 "allowInvalidCertificates": false, "allowInvalidHostnames": false },
        "ssh": { "on": false, "host": "", "port": "22", "username": "", "authentication": "password",
                 "password": "", "privateKeyFile": "", "passphrase": "" },
        "oplog": { "on": false, "redis": "", "channel": "", "namespace": "" }
    })
}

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
async fn a_page_opened_with_its_tab_watches_receives_and_closes_with_the_tab() {
    let Some(server) = mongod() else {
        eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: the change streams are not tried.");
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let core = started(folder.path());
    let address = format!("mongodb://127.0.0.1:{}/?directConnection=true", server.port);
    assert!(initiated(&core, &address).await, "the replica set has a primary");
    let saved = core
        .start(Services::app_intent(
            "connection.save",
            Some(json!({ "form": form("Here", &address), "connection": null })),
        ))
        .await;
    assert!(matches!(saved, IntentResult::Done), "{saved:?}");
    let id = core.services().state.get().connections.saved[0].saved.id.to_string();
    let intent = Intent {
        feature: "connection.connect".into(),
        target: Target::Connection { connection: id.as_str().into() },
        place: None,
        args: None,
    };
    let connected = core.start(intent).await;
    assert!(matches!(connected, IntentResult::Done), "{connected:?}");
    let shows = json!({
        "kind": "page", "connection": id, "title": "Watch", "page": "watch", "database": "shop", "of": ["orders"]
    });
    let opened = core.start(Services::app_intent("tab.open", Some(json!({ "shows": shows })))).await;
    assert!(matches!(opened, IntentResult::Done), "{opened:?}");
    // Home is opened at start when no tab is left (`palette.home`): the page's tab is the one opened, now active.
    let tab = core.services().state.get().tabs.active.clone().unwrap().to_string();
    let watching =
        until(&core, |state| state.watch.get(&tab).is_some_and(|page| page.status == StreamStatus::Watching)).await;
    assert!(watching, "{:?}", core.services().state.get().watch.get(&tab));
    assert!(core.services().watch.is_open(&tab));
    let insert = json!({ "insert": "orders", "documents": [{ "_id": { "$numberInt": "1" }, "item": "pen" }] });
    assert!(run(&core, &id, "shop", insert).await.is_some());
    let received = until(&core, |state| {
        state
            .watch
            .get(&tab)
            .is_some_and(|page| page.events.iter().any(|event| event.r#type == "insert") && page.resume_token.is_some())
    })
    .await;
    assert!(received, "{:?}", core.services().state.get().watch.get(&tab));
    let stopped = core
        .start(Intent {
            feature: "watch.stop".into(),
            target: Target::Tab { tab: tab.as_str().into() },
            place: None,
            args: None,
        })
        .await;
    assert!(matches!(stopped, IntentResult::Done), "{stopped:?}");
    assert!(!core.services().watch.is_open(&tab));
    assert_eq!(core.services().state.get().watch.get(&tab).map(|page| page.status), Some(StreamStatus::Stopped));
    let state = core.services().state.get();
    let shown = state.tabs.tabs.iter().find(|each| each.id.to_string() == tab).unwrap();
    close_tab(core.services(), shown, Remembered::Forget);
    assert!(until(&core, |state| state.watch.get(&tab).is_none()).await);
    core.services().engines.disconnect_all().await;
}
