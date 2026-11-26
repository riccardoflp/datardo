//! The app actions of the undo, table, saved-query, palette, home, tree, manage, field and nav areas, carried out by
//! the core started without a window on a data folder that holds what the Electron application wrote, as the runner
//! carries them out for app steps; and, when `MONGOMS_SYSTEM_BINARY` names a `mongod` and `DATARDO_TEST_REDIS_BINARY`
//! (else `redis-server` from the `PATH`) a Redis, the reads of the undo history against them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::actions::app_actions;
use datardo::core::Events;
use datardo::features::AppFeatures;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::shell::NoWindow;
use datardo_runner::CancellationToken;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppActions, StateHolder};
use datardo_shared::bridge::Intent;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::app::Runtime;
use datardo_shared::state::tabs::TabsEvent;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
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

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/stored")
}

fn data_folder() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    for file in ["connections/v1/connections.json", "secrets/v1/secrets.json", "formatting/v1/formatting.json"] {
        let name = Path::new(file).file_name().unwrap();
        std::fs::copy(fixtures().join(file), folder.path().join(name)).unwrap();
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

/// Carries out an app action as the runner does for an app step.
async fn run(core: &RealCore, name: &str, args: Json) -> Result<Json, Thrown> {
    let action = app_actions(core.services()).unwrap().get(name).unwrap();
    action(args, CancellationToken::new(), None).await
}

fn read_json(path: &Path) -> Json {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn remembers_the_columns_the_pins_the_colors_and_the_choices_of_home() {
    let folder = data_folder();
    let core = started(folder.path());
    let place = json!({ "connection": "c-local", "database": "shop", "collection": "orders" });
    let mut columns = place.clone();
    columns["expanded"] = json!(["address"]);
    run(&core, "table.save-columns", columns).await.unwrap();
    let pin = json!({ "kind": "collection", "database": "shop", "collection": "orders" });
    run(&core, "nav.add-pin", json!({ "connection": "c-local", "pin": pin })).await.unwrap();
    let color = json!({ "connection": "c-local", "map": "databaseColors", "key": "shop", "color": "red" });
    run(&core, "tree.set-color", color).await.unwrap();
    run(&core, "home.choose-engine", json!({ "engine": "redis" })).await.unwrap();
    run(&core, "home.collapse-folder", json!({ "folder": "Work", "collapsed": true })).await.unwrap();
    assert!(run(&core, "home.choose-engine", json!({ "engine": "sql" })).await.is_err());
    core.services().stores.flush();
    let state = read_json(&folder.path().join("state/c-local.json"));
    assert_eq!(state["collections"]["shop"]["orders"]["expanded"], json!(["address"]));
    assert_eq!(read_json(&folder.path().join("pins.json"))["connections"]["c-local"], json!([pin]));
    let connections = read_json(&folder.path().join("connections.json"));
    let local = connections["connections"].as_array().unwrap().iter().find(|each| each["id"] == "c-local").unwrap();
    assert_eq!(local["databaseColors"], json!({ "shop": "red", "archive": "none" }));
    let home = read_json(&folder.path().join("home.json"));
    assert_eq!(home["engine"], json!("redis"));
    assert_eq!(home["collapsed"], json!(["Work"]));
    // A collection's columns follow a field renamed (`field.layout-follows`).
    let renamed = json!({ "connection": "c-local", "database": "shop", "collection": "orders",
        "from": "address", "to": "location" });
    run(&core, "table.rename-in-layout", renamed).await.unwrap();
    let remembered = datardo_shared::state::table::remembered_columns(
        &core.services().state.get().table,
        "c-local",
        "shop",
        "orders",
    );
    assert_eq!(remembered.expanded, vec!["location".to_owned()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn opens_a_slow_query_in_its_collection_tab_on_the_section_asked() {
    use datardo_shared::state::tabs::TabShows;
    let folder = data_folder();
    let core = started(folder.path());
    let find = json!({ "connection": "c-local", "database": "shop", "collection": "orders",
        "filter": { "status": "paid" }, "sort": { "createdAt": { "$numberInt": "-1" } }, "explain": true });
    run(&core, "monitor.open-query", find).await.unwrap();
    let state = core.services().state.get();
    let tab = state.tabs.tabs.iter().find(|tab| matches!(&tab.shows, TabShows::Collection { .. })).unwrap();
    assert_eq!(state.tabs.active.as_ref(), Some(&tab.id));
    assert_eq!(tab.section.as_deref(), Some("explain"));
    let load = state.saved_query.loads.get(tab.id.as_str()).unwrap();
    assert_eq!(load.query["kind"], json!("find"));
    assert_eq!(load.query["filter"], json!("{ status: \"paid\" }"));
    // The same collection with a pipeline: the same tab, made active, on Documents.
    let pipeline = json!({ "connection": "c-local", "database": "shop", "collection": "orders",
        "pipeline": [{ "$match": { "status": "paid" } }], "explain": false });
    run(&core, "monitor.open-query", pipeline).await.unwrap();
    let state = core.services().state.get();
    let load = state.saved_query.loads.get(tab.id.as_str()).unwrap();
    assert_eq!(load.query["kind"], json!("pipeline"));
    assert_eq!(load.query["stages"][0]["name"], json!("$match"));
    assert!(run(&core, "monitor.open-query", json!({ "connection": "c-local" })).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn opens_only_a_copy_this_run_wrote_and_refuses_the_chunks_of_a_read_only_connection() {
    let folder = data_folder();
    let core = started(folder.path());
    let elsewhere = folder.path().join("report.pdf");
    std::fs::write(&elsewhere, "x").unwrap();
    let refused = run(&core, "gridfs.open-copy", json!({ "path": elsewhere.to_string_lossy() })).await.unwrap_err();
    assert_eq!(refused.text(), "Datardo doesn't open files of this type: download it instead.");
    let state = core.services().state.get();
    let read_only = state.connections.saved.iter().find(|each| each.saved.read_only).unwrap().saved.id.clone();
    let chunks = json!({ "connection": read_only, "database": "shop", "bucket": "fs",
        "path": elsewhere.to_string_lossy(), "size": 1 });
    let refused = run(&core, "gridfs.write-chunks", chunks).await.unwrap_err();
    assert_eq!(refused.code(), Some(&json!("gridfs.upload/read-only")));
}

#[tokio::test(flavor = "multi_thread")]
async fn moves_what_datardo_keeps_of_a_collection_renamed() {
    let folder = data_folder();
    let core = started(folder.path());
    let mut columns = json!({ "connection": "c-local", "database": "shop", "collection": "orders" });
    columns["layout"] = json!({ "hidden": ["notes"] });
    run(&core, "table.save-columns", columns).await.unwrap();
    let query = json!({ "name": "Paid", "database": "shop", "collection": "orders",
        "query": { "kind": "find", "filter": "{ paid: true }", "sort": "", "projection": "" }, "at": 5 });
    let mine = json!({ "connection": "c-local", "database": "shop", "collection": "orders", "queries": [query] });
    run(&core, "saved-query.set-mine", mine).await.unwrap();
    let pin =
        json!({ "kind": "saved-query", "database": "shop", "collection": "orders", "name": "Paid", "place": "me" });
    run(&core, "nav.add-pin", json!({ "connection": "c-local", "pin": pin })).await.unwrap();
    let renamed = json!({ "connection": "c-local", "database": "shop", "from": "orders", "to": "orders_2024" });
    run(&core, "manage.rename-collection", renamed).await.unwrap();
    let state = core.services().state.get();
    let moved = datardo_shared::state::table::remembered_columns(&state.table, "c-local", "shop", "orders_2024");
    assert_eq!(moved.layout.hidden, Some(vec!["notes".to_owned()]));
    let pins = serde_json::to_value(&state.nav.pins).unwrap();
    assert_eq!(pins["c-local"][0]["collection"], json!("orders_2024"));
    let saved = read_json(&folder.path().join("saved-queries/c-local.json"));
    assert_eq!(saved["queries"][0]["collection"], json!("orders_2024"));
    let listed = json!({ "connection": "c-local", "database": "shop", "collection": "orders_2024" });
    let list = run(&core, "saved-query.list", listed).await.unwrap();
    assert_eq!(list["connectionName"], json!("Local"));
    assert_eq!(list["mine"][0]["name"], json!("Paid"));
    assert_eq!(list["folder"], Json::Null);
    let counts = run(&core, "connection.removal-counts", json!({ "connection": "c-local" })).await.unwrap();
    assert_eq!(counts["savedQueries"], json!(1));
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_an_operation_of_the_undo_history_and_removes_it_with_its_file() {
    let folder = data_folder();
    let core = started(folder.path());
    let records = json!({ "docs": [{ "id": 1, "before": { "_id": 1 }, "after": null }] });
    let size = run(&core, "undo.write-operation", json!({ "operation": "op-1", "records": records })).await.unwrap();
    assert!(size.as_u64().unwrap() > 0);
    let entry = json!({ "id": "op-1", "time": 1, "connection": "c-local", "connectionName": "Local",
        "title": "Delete 1 document from shop.orders", "inserted": 0, "updated": 0, "deleted": 1, "size": 0,
        "engine": "mongodb", "database": "shop", "collection": "orders" });
    run(&core, "undo.add-operation", json!({ "entry": entry })).await.unwrap();
    let listed = core.services().state.get().undo.entries.clone();
    assert_eq!(listed.len(), 1);
    assert_eq!(Some(listed[0].size), size.as_u64());
    core.services().stores.flush();
    let index = read_json(&folder.path().join("undo/index.json"));
    assert_eq!(index["version"], json!(1));
    assert_eq!(index["operations"][0]["id"], json!("op-1"));
    assert!(folder.path().join("undo/op-1.json.gz").exists());
    run(&core, "undo.remove", json!({ "operation": "op-1" })).await.unwrap();
    assert!(core.services().state.get().undo.entries.is_empty());
    assert!(!folder.path().join("undo/op-1.json.gz").exists());
    let missing = run(&core, "undo.read-operation", json!({ "operation": "op-1", "first": 1 })).await.unwrap();
    assert_eq!(missing, json!({ "kind": "missing" }));
}

/// `connection.save-password` (`user.change-password`, D49).
#[tokio::test(flavor = "multi_thread")]
async fn keeps_a_new_password_in_the_secrets_of_the_connection_and_tells_the_state_only_that_it_is_saved() {
    let folder = data_folder();
    let core = started(folder.path());
    let services = core.services();
    let form = form("mongodb", "Signed in", "mongodb://alice:old@127.0.0.1:27999/shop", 27999);
    let saving = services.start(datardo::services::Services::app_intent(
        "connection.save",
        Some(json!({ "form": form, "connection": null })),
    ));
    saving.await;
    let state = services.state.get();
    let id = state.connections.saved.iter().find(|each| each.saved.name == "Signed in").unwrap().saved.id.clone();
    let args = json!({ "connection": id.as_str(), "password": "n3w/p@ss" });
    run(&core, "connection.save-password", args).await.unwrap();
    let full = datardo::connections::full_connection_string(services, &id).unwrap();
    assert!(full.expose().contains(":n3w%2Fp%40ss@"), "the password is in the connection string, percent-encoded");
    let state = serde_json::to_string(&services.state.get()).unwrap();
    assert!(!state.contains("n3w"), "nothing of the password is in the state");
    let state = services.state.get();
    let view = state.connections.saved.iter().find(|each| each.saved.id == id).unwrap();
    assert!(view.secrets.password);
    let refused = run(&core, "connection.save-password", json!({ "connection": id.as_str(), "password": "" })).await;
    assert_eq!(refused.unwrap_err().text(), "The action needs a saved connection and a password.");
}

/// `saved-query.read-folder`: the warning about the files that cannot be read, once for each.
#[tokio::test(flavor = "multi_thread")]
async fn warns_once_about_a_file_of_the_queries_folder_it_cannot_read_with_reveal_file() {
    let folder = data_folder();
    let queries = tempfile::tempdir().unwrap();
    std::fs::write(queries.path().join("broken.json"), "{ not json").unwrap();
    std::fs::write(queries.path().join("fine.json"), r#"{ "database": "shop", "collection": "orders" }"#).unwrap();
    let core = started(folder.path());
    let services = core.services();
    let mut form = form("mongodb", "With queries", "mongodb://127.0.0.1:27999/", 27999);
    form["queriesFolder"] = json!(queries.path().to_string_lossy());
    services
        .start(datardo::services::Services::app_intent(
            "connection.save",
            Some(json!({ "form": form, "connection": null })),
        ))
        .await;
    let args = json!({ "queriesFolder": queries.path().to_string_lossy() });
    let warned = |services: &datardo::services::Services| {
        services
            .state
            .get()
            .runner
            .notifications
            .iter()
            .filter(|each| each.element.as_deref() == Some("saved-query.read-folder@notification"))
            .cloned()
            .collect::<Vec<_>>()
    };
    run(&core, "saved-query.read-folder", args.clone()).await.unwrap();
    let first = warned(services);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].text.contains("broken.json"), "{}", first[0].text);
    let reveal = first[0].actions.as_ref().unwrap();
    assert_eq!(reveal[0].element.as_deref(), Some("saved-query.reveal-file@notification"));
    run(&core, "saved-query.read-folder", args).await.unwrap();
    let lines = services.state.get().runner.log.iter().filter(|line| line.source == "saved-query.read-folder").count();
    assert_eq!(lines, 1, "a file already reported is not warned about again");
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_the_state_file_of_a_removed_connection_no_more() {
    let folder = data_folder();
    let core = started(folder.path());
    let services = core.services();
    // Each saved connection's state store is in the flush list from the start.
    let before = services.stores.len();
    let columns = json!({ "connection": "c-plain", "database": "app", "collection": "users", "expanded": ["a"] });
    run(&core, "table.save-columns", columns).await.unwrap();
    assert_eq!(services.stores.len(), before);
    services.state.dispatch(AppEvent::Tabs(TabsEvent::ConnectionRemoved { connection: "c-plain".into(), at: 0.0 }));
    for _ in 0..50 {
        if services.stores.len() < before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(services.stores.len(), before - 1);
    let file = folder.path().join("state/c-plain.json");
    let _ = std::fs::remove_file(&file);
    services.stores.flush();
    assert!(!file.exists(), "the store of a removed connection is written no more");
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

fn server(binary: std::ffi::OsString, args: impl Fn(&Path, u16) -> Vec<String>) -> Option<Server> {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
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

/// Saves a connection and connects it; its id.
async fn connected(core: &RealCore, form: Json, name: &str) -> String {
    let saved = core.services().start(datardo::services::Services::app_intent(
        "connection.save",
        Some(json!({ "form": form, "connection": null })),
    ));
    saved.await;
    let state = core.services().state.get();
    let id = state.connections.saved.iter().find(|each| each.saved.name == name).unwrap().saved.id.to_string();
    for _ in 0..20 {
        let intent = Intent {
            feature: "connection.connect".into(),
            target: datardo_shared::target::Target::Connection { connection: id.as_str().into() },
            place: None,
            args: None,
        };
        core.services().start(intent).await;
        let now = datardo_shared::state::connections::connection_state(
            &core.services().state.get().connections,
            &id.as_str().into(),
        );
        if now == ConnectionStateName::Connected {
            return id;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("{name} could not be connected");
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_documents_before_a_write_and_their_fingerprints_after_it() {
    let Some(binary) = std::env::var_os("MONGOMS_SYSTEM_BINARY") else {
        eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: the reads are not tried.");
        return;
    };
    let Some(mongod) = server(binary, |folder, port| {
        vec![
            "--dbpath".to_owned(),
            folder.to_string_lossy().into_owned(),
            "--port".to_owned(),
            port.to_string(),
            "--bind_ip".to_owned(),
            "127.0.0.1".to_owned(),
        ]
    }) else {
        panic!("the mongod did not start");
    };
    let folder = data_folder();
    let core = started(folder.path());
    let address = format!("mongodb://127.0.0.1:{}/?directConnection=true", mongod.port);
    let id = connected(&core, form("mongodb", "Here", &address, mongod.port), "Here").await;
    let insert = datardo_shared::engine_request::ConnectionRequest {
        connection: id.as_str().into(),
        request: datardo_shared::engine_request::EngineRequest::Mongodb(datardo_shared::engine_request::MongoRequest {
            database: "shop".to_owned(),
            collection: Some("orders".to_owned()),
            method: "insertMany".to_owned(),
            arguments: vec![json!([{ "_id": 1, "paid": true }, { "_id": 2, "paid": false }])],
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
    };
    core.services().engines.send(&insert, &CancellationToken::new()).await.unwrap();
    let keeps = json!({ "kind": "filter", "database": "shop", "collection": "orders", "filter": { "paid": true } });
    let before = run(&core, "undo.keep", json!({ "phase": "before", "connection": id, "keeps": keeps, "limit": 10 }))
        .await
        .unwrap();
    assert_eq!(before["kind"], json!("documents"));
    let docs = before["docs"].as_array().unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0]["before"]["paid"], json!(true));
    let fingerprint = docs[0]["beforeFingerprint"].clone();
    assert!(fingerprint.is_string());
    assert!(docs[0]["size"].as_f64().unwrap() > 0.0);
    let after_args = json!({ "phase": "after", "connection": id, "database": "shop", "collection": "orders",
        "ids": [docs[0]["id"].clone(), { "$numberInt": "9" }] });
    let after = run(&core, "undo.keep", after_args).await.unwrap();
    assert_eq!(after["docs"][0]["after"], fingerprint);
    assert_eq!(after["docs"][1]["after"], Json::Null);
    core.services().engines.disconnect_all().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_keys_before_a_write_with_their_dump_and_expiry() {
    let binary = std::env::var_os("DATARDO_TEST_REDIS_BINARY").unwrap_or_else(|| "redis-server".into());
    let Some(redis) = server(binary, |_, port| {
        ["--port", &port.to_string(), "--bind", "127.0.0.1", "--save", "", "--appendonly", "no"]
            .iter()
            .map(|word| (*word).to_owned())
            .collect()
    }) else {
        eprintln!("No Redis server could be started: the reads are not tried.");
        return;
    };
    let folder = data_folder();
    let core = started(folder.path());
    let address = format!("redis://127.0.0.1:{}", redis.port);
    let id = connected(&core, form("redis", "Cache here", &address, redis.port), "Cache here").await;
    let set = datardo_shared::engine_request::ConnectionRequest {
        connection: id.as_str().into(),
        request: datardo_shared::engine_request::EngineRequest::Redis(datardo_shared::engine_request::redis_command(
            0,
            &["SET", "orders:42", "paid", "PX", "60000"],
        )),
    };
    core.services().engines.send(&set, &CancellationToken::new()).await.unwrap();
    // `orders:42` and `orders:43`, as their bytes in base64.
    let keeps = json!({ "kind": "keys", "database": 0, "keys": ["b3JkZXJzOjQy", "b3JkZXJzOjQz"] });
    let before = run(&core, "undo.keep", json!({ "phase": "before", "connection": id, "keeps": keeps, "limit": 0 }))
        .await
        .unwrap();
    assert_eq!(before["kind"], json!("keys"), "{before}");
    assert_eq!(before["keys"][0]["before"]["type"], json!("string"));
    assert!(before["keys"][0]["before"]["pttl"].as_f64().unwrap() > 0.0);
    assert!(before["keys"][0]["beforeFingerprint"]["expiresAt"].is_number());
    assert_eq!(before["keys"][1]["before"], Json::Null);
    let after_args = json!({ "phase": "after", "connection": id, "database": 0, "keys": ["b3JkZXJzOjQy"] });
    let after = run(&core, "undo.keep", after_args).await.unwrap();
    assert_eq!(after["keys"][0]["after"]["sha1"], before["keys"][0]["beforeFingerprint"]["sha1"]);
    core.services().engines.disconnect_all().await;
}
