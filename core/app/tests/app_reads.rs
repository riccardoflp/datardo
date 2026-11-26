//! The app reads of the pages against a real `mongod` started as a replica set of one member
//! (`MONGOMS_SYSTEM_BINARY`): the history of a document read from the oplog (`history.read`), two collections compared
//! (`compare.compare`), a sample analyzed for the Schema section (`schema.sample`), a search of a Search documents tab
//! (`search.run`), and a collection tab opened with a filter (`query.open-filtered`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use datardo::actions::app_actions;
use datardo::core::{Core, Events};
use datardo::features::AppFeatures;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::services::Services;
use datardo::shell::NoWindow;
use datardo_engines::{ClientSettings, EngineReply};
use datardo_runner::ports::{AppActions, StateHolder};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, MongoRequest};
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::app::Runtime;
use datardo_shared::state::tabs::TabShows;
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

async fn act(core: &RealCore, name: &str, args: Json) -> Json {
    let action = app_actions(core.services()).unwrap().get(name).unwrap();
    action(args, CancellationToken::new(), None).await.unwrap()
}

/// The core connected to a replica set of one member, with the connection's id; `None` without a `mongod`.
async fn connected(server: &Mongod, folder: &Path) -> (Arc<RealCore>, String) {
    let core = started(folder);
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
    (core, id)
}

fn documents(names: &[&str]) -> Json {
    let documents: Vec<Json> = names
        .iter()
        .enumerate()
        .map(|(index, name)| json!({ "_id": { "$numberInt": (index + 1).to_string() }, "name": name }))
        .collect();
    Json::Array(documents)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_reads_of_the_pages_answer_from_a_real_server() {
    let Some(server) = mongod() else {
        eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: the app reads are not tried.");
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let (core, id) = connected(&server, folder.path()).await;
    let insert = json!({ "insert": "orders", "documents": documents(&["mario rossi", "anna", "luigi"]) });
    assert!(run(&core, &id, "shop", insert).await.is_some());
    let insert = json!({ "insert": "copies", "documents": documents(&["mario rossi", "anna bianchi"]) });
    assert!(run(&core, &id, "shop", insert).await.is_some());
    let update = json!({ "update": "orders", "updates": [{ "q": { "_id": { "$numberInt": "1" } },
        "u": { "$set": { "name": "mario verdi" } } }] });
    assert!(run(&core, &id, "shop", update).await.is_some());

    // history.read: the insert and the update of the document, newest first, and the document as it is now.
    let history = act(
        &core,
        "history.read",
        json!({ "connection": id, "database": "shop", "collection": "orders", "id": { "$numberInt": "1" } }),
    )
    .await;
    assert_eq!(history["kind"], json!("read"), "{history}");
    assert_eq!(history["writes"].as_array().map(Vec::len), Some(2), "{history}");
    assert_eq!(history["current"]["name"], json!("mario verdi"));
    assert_eq!(history["stop"]["complete"], json!(true));

    // compare.compare: one identical, one different, one only on the left.
    let side =
        |collection: &str| json!({ "connection": id, "database": "shop", "collection": collection, "view": false });
    let compared = act(
        &core,
        "compare.compare",
        json!({ "left": side("orders"), "right": side("copies"),
            "options": { "filter": "", "ignore": "", "ignoreOrder": false, "numbersByValue": false } }),
    )
    .await;
    assert_eq!(compared["counts"], json!({ "identical": 0, "different": 2, "onlyLeft": 1, "onlyRight": 0 }));
    let refused = act(
        &core,
        "compare.compare",
        json!({ "left": side("orders"), "right": side("copies"), "options": { "filter": "{ a: " } }),
    )
    .await;
    assert_eq!(refused["kind"], json!("refuse"));
    assert_eq!(refused["code"], json!("compare.read/filter"));

    // schema.sample, through the runner: the app read `schema.read-sample` and its analysis.
    let sampled = core
        .start(Intent {
            feature: "schema.sample".into(),
            target: Target::Collection {
                connection: id.as_str().into(),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            },
            place: None,
            args: Some(json!({ "size": 100 })),
        })
        .await;
    let IntentResult::Read { result } = sampled else { panic!("{sampled:?}") };
    assert_eq!(result["outOf"], json!(3), "{result}");
    assert_eq!(result["summary"]["analyzed"], json!(3), "{result}");

    // search.run: a search of a tab, followed in the app's state to its end.
    let input = json!({ "text": "mario", "mode": "contains", "database": "shop", "collections": [],
        "matchCase": false, "fieldNames": false, "views": false, "read": 0 });
    act(&core, "search.run", json!({ "tab": "t-search", "connection": id, "input": input, "fallback": "test" })).await;
    let done = until(&core, |state| {
        state.search.tabs.get("t-search").and_then(|tab| tab.run.as_ref()).is_some_and(|run| run["state"] == "done")
    })
    .await;
    let search = core.services().state.get().search.tabs.get("t-search").cloned();
    assert!(done, "{search:?}");
    let scans = search.map(|tab| tab.scans).unwrap_or_default();
    let mut found: Vec<(Json, Json)> =
        scans.iter().map(|scan| (scan["collection"]["collection"].clone(), scan["found"].clone())).collect();
    found.sort_by_key(|(collection, _)| collection.to_string());
    assert_eq!(found, [(json!("copies"), json!(1)), (json!("orders"), json!(1))]);
    assert!(!core.services().searches.is_running(&"t-search".into()));

    // query.open-filtered: the collection tab opened with the query in its bar.
    act(
        &core,
        "query.open-filtered",
        json!({ "connection": id, "database": "shop", "collection": "orders", "filter": "{ name: 'anna' }" }),
    )
    .await;
    let state = core.services().state.get();
    let tab = state.tabs.tabs.iter().find(|tab| matches!(&tab.shows, TabShows::Collection { .. })).unwrap();
    assert_eq!(state.tabs.active.as_ref(), Some(&tab.id));
    assert_eq!(
        serde_json::to_value(&state.saved_query).unwrap()["loads"][tab.id.as_str()]["query"],
        json!({ "kind": "find", "filter": "{ name: 'anna' }", "sort": "", "projection": "" })
    );
    core.services().engines.disconnect_all().await;
}
