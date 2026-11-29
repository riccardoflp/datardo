//! Playgrounds run end to end in the core started without a window, against a `mongod` of their own
//! (`MONGOMS_SYSTEM_BINARY`, as `docs/testing.md` says): the run started as the window starts it (`playground.run`),
//! the script in the process of a run (this Datardo started with `--playground`), its calls answered by the host with
//! the engines. A run and its result with the types kept, the error of the server on the line of its call, a write
//! refused on a read-only connection with nothing sent, a drop confirmed, one cancelled and one of a collection that
//! does not exist, Stop in the script and while a drop waits, and sessions and transactions with what the end of the
//! run closes (on a replica set of one member). Ported from `test/integration/playground/run.test.ts`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::core::{Core, Events};
use datardo::features::AppFeatures;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::services::Services;
use datardo::shell::NoWindow;
use datardo_runner::CancellationToken;
use datardo_runner::ports::{AppActions, StateHolder};
use datardo_shared::bridge::{DialogAnswer, Intent, IntentResult};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::Answers;
use datardo_shared::json::Json;
use datardo_shared::state::app::Runtime;
use datardo_shared::state::playgrounds::{RunResult, RunValue};
use datardo_shared::state::runner::OpenDialog;
use datardo_shared::target::Target;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DATABASE: &str = "playground_it";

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

/// A `mongod` of its own on a free port, stopped when dropped.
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

/// A `mongod`, a replica set of one member when `replica_set`; none when `MONGOMS_SYSTEM_BINARY` names none.
fn mongod(replica_set: bool) -> Option<Mongod> {
    let Some(binary) = std::env::var_os("MONGOMS_SYSTEM_BINARY") else {
        eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: the playground is not run.");
        return None;
    };
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let folder = tempfile::tempdir().unwrap();
    let mut command = std::process::Command::new(binary);
    command.args(["--dbpath", &folder.path().to_string_lossy(), "--port", &port.to_string(), "--bind_ip", "127.0.0.1"]);
    if replica_set {
        command.args(["--replSet", "rs0"]);
    }
    let child = command.stdout(std::process::Stdio::null()).spawn().ok()?;
    Some(Mongod { child, port, _folder: folder })
}

/// A core on an empty data folder, a MongoDB connection saved (read-only when asked) and connected to `server`.
struct Started {
    core: Arc<RealCore>,
    connection: String,
    _folder: tempfile::TempDir,
}

fn form(name: &str, connection_string: &str, read_only: bool) -> Json {
    json!({
        "engine": "mongodb", "name": name, "connectionString": connection_string, "password": "",
        "redisMode": "fields", "host": "localhost", "port": "6379", "username": "", "database": "0", "folder": "",
        "color": "", "readOnly": read_only, "queriesFolder": "",
        "tls": { "on": false, "caFile": "", "certificateKeyFile": "", "keyPassword": "",
                 "allowInvalidCertificates": false, "allowInvalidHostnames": false },
        "ssh": { "on": false, "host": "", "port": "22", "username": "", "authentication": "password",
                 "password": "", "privateKeyFile": "", "passphrase": "" },
        "oplog": { "on": false, "redis": "", "channel": "", "namespace": "" }
    })
}

async fn started(server: &Mongod, read_only: bool) -> Started {
    let folder = tempfile::tempdir().unwrap();
    let (events, mut received) = Events::channel();
    tokio::spawn(async move { while received.recv().await.is_some() {} });
    let core = RealCore::start(CoreOptions {
        data_folder: folder.path().to_path_buf(),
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
    .unwrap();
    let address = format!("mongodb://127.0.0.1:{}/?directConnection=true", server.port);
    let saved = core
        .start(Services::app_intent(
            "connection.save",
            Some(json!({ "form": form("Here", &address, read_only), "connection": null })),
        ))
        .await;
    assert!(matches!(saved, IntentResult::Done), "{saved:?}");
    let state = core.services().state.get();
    let connection =
        state.connections.saved.iter().find(|each| each.saved.name == "Here").unwrap().saved.id.to_string();
    for _ in 0..40 {
        let intent = Intent {
            feature: "connection.connect".into(),
            target: Target::Connection { connection: connection.as_str().into() },
            place: None,
            args: None,
        };
        let _ = core.start(intent).await;
        let state = core.services().state.get();
        if datardo_shared::state::connections::connection_state(&state.connections, &connection.as_str().into())
            == ConnectionStateName::Connected
        {
            return Started { core, connection, _folder: folder };
        }
        // The server may still be starting.
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!("the connection did not connect");
}

/// Sends one request to the server, outside any playground.
async fn send(started: &Started, collection: Option<&str>, method: &str, arguments: Vec<Json>) -> Result<Json, String> {
    let request = ConnectionRequest {
        connection: started.connection.as_str().into(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: DATABASE.to_owned(),
            collection: collection.map(str::to_owned),
            method: method.to_owned(),
            arguments,
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
    };
    match started.core.services().engines.send(&request, &CancellationToken::new()).await {
        Ok(datardo_engines::EngineReply::Mongo(json)) => Ok(json),
        Ok(_) => Err("not a reply of MongoDB".to_owned()),
        Err(error) => Err(error.message),
    }
}

async fn collections(started: &Started) -> Vec<String> {
    let names = send(started, None, "getCollectionNames", Vec::new()).await.unwrap();
    names.as_array().unwrap().iter().filter_map(Json::as_str).map(str::to_owned).collect()
}

/// Makes the server a replica set of one member, and waits for it to be its primary.
async fn initiate(started: &Started, port: u16) {
    let address = format!("127.0.0.1:{port}");
    let request = ConnectionRequest {
        connection: started.connection.as_str().into(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: "admin".to_owned(),
            collection: None,
            method: "runCommand".to_owned(),
            arguments: vec![json!({ "replSetInitiate": { "_id": "rs0", "members": [{ "_id": 0, "host": address }] } })],
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
    };
    let _ = started.core.services().engines.send(&request, &CancellationToken::new()).await;
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until {
        let hello = ConnectionRequest {
            request: EngineRequest::Mongodb(MongoRequest {
                arguments: vec![json!({ "hello": 1 })],
                ..match &request.request {
                    EngineRequest::Mongodb(request) => request.clone(),
                    EngineRequest::Redis(_) => unreachable!(),
                }
            }),
            ..request.clone()
        };
        if let Ok(datardo_engines::EngineReply::Mongo(reply)) =
            started.core.services().engines.send(&hello, &CancellationToken::new()).await
            && reply.get("isWritablePrimary") == Some(&json!(true))
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("the replica set has no primary");
}

/// Opens a playground on the connection and `playground_it`, and gives its tab.
async fn open_playground(started: &Started) -> String {
    let actions = datardo::actions::app_actions(started.core.services()).unwrap();
    let open = actions.get("playground.open").unwrap();
    let args = json!({
        "connection": started.connection, "database": DATABASE, "title": "Playground 1", "text": "", "caret": "end"
    });
    open(args, CancellationToken::new(), None).await.unwrap();
    let state = started.core.services().state.get();
    state.playgrounds.keys().next().unwrap().to_owned()
}

/// Starts the run of `text` in the playground of `tab`, as the window starts it.
async fn start_run(started: &Started, tab: &str, text: &str) {
    let intent = Intent {
        feature: "playground.run".into(),
        target: Target::App,
        place: None,
        args: Some(json!({ "tab": tab, "text": text })),
    };
    let result = started.core.start(intent).await;
    assert!(matches!(result, IntentResult::Done), "{result:?}");
}

/// Runs `text` in the playground of `tab`, and gives its result once shown.
async fn run(started: &Started, tab: &str, text: &str) -> RunResult {
    start_run(started, tab, text).await;
    tokio::time::timeout(Duration::from_secs(60), started.core.services().playgrounds.wait()).await.unwrap();
    started.core.services().state.get().playgrounds.get(tab).unwrap().result.clone().expect("the run left a result")
}

fn log_text(started: &Started) -> String {
    let state = started.core.services().state.get();
    state.runner.log.iter().map(|line| line.text.clone()).collect::<Vec<_>>().join("\n")
}

/// Answers the confirmation of a drop when it opens: **Drop** when `drop`, else **Cancel**. Gives how many were asked.
fn answering(started: &Started, drop: bool) -> tokio::task::JoinHandle<usize> {
    let core = Arc::clone(&started.core);
    tokio::spawn(async move {
        let mut asked = 0;
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until && core.services().playgrounds.is_running() {
            let open = core.services().state.get().runner.dialogs.iter().find_map(|dialog| match dialog {
                OpenDialog::Confirmation { id, feature, .. } if feature.as_str() == "playground.writes" => {
                    Some(id.clone())
                }
                _ => None,
            });
            if let Some(id) = open {
                asked += 1;
                core.answer(DialogAnswer { id, answers: drop.then(Answers::new) }).await;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        asked
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn runs_a_script_that_inserts_finds_with_a_cursor_aggregates_and_prints() {
    let Some(server) = mongod(false) else { return };
    let started = started(&server, false).await;
    let tab = open_playground(&started).await;
    let result = run(
        &started,
        &tab,
        &[
            "db.orders.insertMany([{ _id: 1, status: \"paid\", total: 30 }, { _id: 2, status: \"new\", total: 10 },",
            "  { _id: 3, status: \"paid\", total: 20 }]);",
            "print(\"inserted\");",
            "const cursor = db.orders.find({}).sort({ _id: 1 });",
            "while (cursor.hasNext()) { print(cursor.next().total); }",
            "const sums = db.orders.aggregate([{ $group: { _id: \"$status\", sum: { $sum: \"$total\" } } }, { $sort: { _id: 1 } }]).toArray();",
            "printjson(sums.map((each) => each.sum));",
            "print(db.orders.find({ status: \"paid\" }).count(), db.orders.find().itcount());",
            "db.orders.find({ status: \"paid\" }).sort({ total: -1 })",
        ]
        .join("\n"),
    )
    .await;
    assert_eq!(result.error, None, "{result:?}");
    assert_eq!(result.output, ["inserted", "30", "10", "20", "[10, 50]", "2 3"]);
    assert_eq!(
        serde_json::to_value(&result.value).unwrap(),
        json!({
            "kind": "documents",
            "documents": [
                { "_id": { "$numberInt": "1" }, "status": "paid", "total": { "$numberInt": "30" } },
                { "_id": { "$numberInt": "3" }, "status": "paid", "total": { "$numberInt": "20" } },
            ],
            "more": false,
        })
    );
    let state = started.core.services().state.get();
    assert_eq!(state.runner.refreshed.connection.as_ref().map(ToString::to_string), Some(started.connection.clone()));
    assert!(log_text(&started).contains("[Playground] inserted"));
    // The run is over: no work in progress is left, and another run may start.
    assert!(!started.core.services().playgrounds.is_running());
    let again = run(&started, &tab, "db.orders.countDocuments()").await;
    assert_eq!(serde_json::to_value(&again.value).unwrap(), json!({ "kind": "value", "value": { "$numberInt": "3" } }));
    started.core.services().engines.disconnect_all().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_types_and_reports_the_error_of_the_server_on_the_line_of_its_call() {
    let Some(server) = mongod(false) else { return };
    let started = started(&server, false).await;
    let tab = open_playground(&started).await;
    let typed = run(
        &started,
        &tab,
        &[
            "db.kinds.insertOne({ _id: ObjectId(\"65f1c0ffee0000000000a2c1\"), long: NumberLong(\"9007199254740993\"),",
            "  price: NumberDecimal(\"19.90\"), double: Double(3), int: NumberInt(7) });",
            "db.copies.insertOne(db.kinds.findOne());",
            "db.copies.findOne()",
        ]
        .join("\n"),
    )
    .await;
    assert_eq!(typed.error, None, "{typed:?}");
    assert_eq!(
        serde_json::to_value(&typed.value).unwrap(),
        json!({ "kind": "value", "value": {
            "_id": { "$oid": "65f1c0ffee0000000000a2c1" },
            "long": { "$numberLong": "9007199254740993" },
            "price": { "$numberDecimal": "19.90" },
            "double": { "$numberDouble": "3.0" },
            "int": { "$numberInt": "7" },
        } })
    );
    let failed = run(
        &started,
        &tab,
        "db.kinds.countDocuments();\ndb.kinds.insertOne({ _id: ObjectId(\"65f1c0ffee0000000000a2c1\") })",
    )
    .await;
    let error = failed.error.expect("the insert failed");
    assert_eq!(error.line, Some(2));
    assert!(error.message.contains("duplicate key"), "{error:?}");
    started.core.services().engines.disconnect_all().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_write_on_a_read_only_connection_and_sends_nothing() {
    let Some(server) = mongod(false) else { return };
    let started = started(&server, true).await;
    let tab = open_playground(&started).await;
    let result = run(&started, &tab, "db.untouched.insertOne({ _id: 1 })").await;
    let error = result.error.expect("the write is refused");
    assert!(error.message.contains("read-only"), "{error:?}");
    assert_eq!(
        send(&started, Some("untouched"), "countDocuments", vec![json!({})]).await,
        Ok(json!({ "$numberInt": "0" }))
    );
    started.core.services().engines.disconnect_all().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_changing_the_profiler_and_validate_with_repair_on_a_read_only_connection() {
    let Some(server) = mongod(false) else { return };
    let started = started(&server, true).await;
    // The collection is made outside the playground, which may not write.
    send(&started, Some("orders"), "insertOne", vec![json!({ "_id": 1 })]).await.unwrap();
    let tab = open_playground(&started).await;
    let result = run(
        &started,
        &tab,
        &[
            "const refused = [];",
            "for (const command of [{ profile: 2 }, { profile: 0, slowms: 5 }, { profile: -1, slowms: 5 },",
            "  { validate: \"orders\", repair: true }]) {",
            "  try { db.runCommand(command); refused.push(\"sent\"); } catch (e) { refused.push(e.message); }",
            "}",
            "refused.forEach((message) => print(message));",
            "print(db.runCommand({ profile: -1 }).was, db.runCommand({ validate: \"orders\" }).valid);",
        ]
        .join("\n"),
    )
    .await;
    assert_eq!(result.error, None, "{result:?}");
    let level = "Changing the profiler (the command profile with a level other than -1) is not allowed: the \
                 connection is read-only.";
    let settings = "Changing the profiler's settings (the command profile with slowms, sampleRate or filter) is not \
                    allowed: the connection is read-only.";
    assert_eq!(
        result.output,
        [
            level,
            level,
            settings,
            "The command validate with repair is not allowed: the connection is read-only.",
            "0 true",
        ]
    );
    // Nothing of the refused commands reached the server.
    assert!(!collections(&started).await.contains(&"system.profile".to_owned()));
    let profiler = send(&started, None, "runCommand", vec![json!({ "profile": -1 })]).await.unwrap();
    assert_eq!(profiler.get("was"), Some(&json!({ "$numberInt": "0" })), "{profiler}");
    assert_eq!(profiler.get("slowms"), Some(&json!({ "$numberInt": "100" })), "{profiler}");
    started.core.services().engines.disconnect_all().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn asks_before_a_drop_drops_once_confirmed_and_throws_once_cancelled() {
    let Some(server) = mongod(false) else { return };
    let started = started(&server, false).await;
    let tab = open_playground(&started).await;
    send(&started, Some("dropped"), "insertOne", vec![json!({ "_id": 1 })]).await.unwrap();
    send(&started, Some("kept"), "insertOne", vec![json!({ "_id": 1 })]).await.unwrap();

    start_run(&started, &tab, "db.dropped.drop()").await;
    let asked = answering(&started, true).await.unwrap();
    started.core.services().playgrounds.wait().await;
    let confirmed = started.core.services().state.get().playgrounds.get(&tab).unwrap().result.clone().unwrap();
    assert_eq!(asked, 1);
    assert_eq!(confirmed.error, None, "{confirmed:?}");
    assert!(!collections(&started).await.contains(&"dropped".to_owned()));
    assert!(log_text(&started).contains("[Playground] db.dropped.drop(): confirmed"), "{}", log_text(&started));

    start_run(&started, &tab, "db.kept.drop();\nprint(\"after\")").await;
    let asked = answering(&started, false).await.unwrap();
    started.core.services().playgrounds.wait().await;
    let cancelled = started.core.services().state.get().playgrounds.get(&tab).unwrap().result.clone().unwrap();
    assert_eq!(asked, 1);
    assert_eq!(cancelled.error.as_ref().and_then(|error| error.line), Some(1), "{cancelled:?}");
    assert!(cancelled.output.is_empty());
    assert!(collections(&started).await.contains(&"kept".to_owned()));

    // The drop of a collection that does not exist is sent without asking.
    let absent = run(&started, &tab, "db.neverThere.drop()").await;
    assert_eq!(absent.error, None);
    assert!(started.core.services().state.get().runner.dialogs.is_empty());
    started.core.services().engines.disconnect_all().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stops_a_run_waiting_in_the_script_or_for_a_drop_and_shows_that_it_was_stopped() {
    let Some(server) = mongod(false) else { return };
    let started = started(&server, false).await;
    let tab = open_playground(&started).await;
    let services = Arc::clone(started.core.services());

    let began = Instant::now();
    start_run(&started, &tab, "print(\"before\");\nsleep(60000);\nprint(\"after\")").await;
    // The script is in its sleep once it has printed: the process may take a while to start while others run.
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until && !log_text(&started).contains("[Playground] before") {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    services.playgrounds.stop(&services).await;
    assert!(began.elapsed() < Duration::from_secs(10));
    let stopped = services.state.get().playgrounds.get(&tab).unwrap().result.clone().unwrap();
    assert_eq!(stopped.stopped, Some(true));
    assert_eq!(stopped.output.first().map(String::as_str), Some("before"));
    assert!(!stopped.output.iter().any(|line| line == "after"));
    assert!(services.state.get().runner.work.is_empty(), "the work in progress ended");

    send(&started, Some("waiting"), "insertOne", vec![json!({ "_id": 1 })]).await.unwrap();
    start_run(&started, &tab, "db.waiting.drop()").await;
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until
        && services
            .state
            .get()
            .playgrounds
            .get(&tab)
            .and_then(|playground| playground.run.as_ref())
            .and_then(|run| run.waiting_for_drop)
            != Some(true)
    {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(services.state.get().runner.dialogs.len(), 1);
    services.playgrounds.stop(&services).await;
    let state = services.state.get();
    assert!(state.runner.dialogs.is_empty(), "the confirmation is closed");
    assert_eq!(state.playgrounds.get(&tab).unwrap().result.as_ref().and_then(|result| result.stopped), Some(true));
    assert!(collections(&started).await.contains(&"waiting".to_owned()));
    started.core.services().engines.disconnect_all().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn commits_the_transactions_of_a_script_and_closes_what_it_left_open() {
    let Some(server) = mongod(true) else { return };
    let started = started(&server, false).await;
    initiate(&started, server.port).await;
    let tab = open_playground(&started).await;
    let committed = run(
        &started,
        &tab,
        &[
            "const session = db.getMongo().startSession();",
            "const orders = session.getDatabase(\"playground_it\").tx;",
            "session.startTransaction();",
            "orders.insertOne({ _id: 1 });",
            "const outside = db.tx.countDocuments();",
            "session.commitTransaction();",
            "session.endSession();",
            "[outside, db.tx.countDocuments()]",
        ]
        .join("\n"),
    )
    .await;
    assert_eq!(committed.error, None, "{committed:?}");
    assert_eq!(
        serde_json::to_value(&committed.value).unwrap(),
        json!({ "kind": "value", "value": [{ "$numberInt": "0" }, { "$numberInt": "1" }] })
    );

    let retried = run(
        &started,
        &tab,
        &[
            "const session = db.getMongo().startSession();",
            "const value = session.withTransaction(async (s) => {",
            "  s.getDatabase(\"playground_it\").withCallback.insertOne({ _id: 1 });",
            "  return \"done\";",
            "});",
            "session.endSession();",
            "value",
        ]
        .join("\n"),
    )
    .await;
    assert_eq!(retried.error, None, "{retried:?}");
    assert_eq!(retried.value, RunValue::Text { text: "done".to_owned() });

    let left = run(
        &started,
        &tab,
        &[
            "const session = db.getMongo().startSession();",
            "session.startTransaction();",
            "session.getDatabase(\"playground_it\").leftOpen.insertOne({ _id: 1 });",
            "\"left\"",
        ]
        .join("\n"),
    )
    .await;
    assert_eq!(left.error, None, "{left:?}");
    assert!(!left.output.is_empty(), "the output says what was closed");
    assert_eq!(
        send(&started, Some("leftOpen"), "countDocuments", vec![json!({})]).await,
        Ok(json!({ "$numberInt": "0" }))
    );
    started.core.services().engines.disconnect_all().await;
}

/// The database of the worked examples of `playground.rewrite`: `items` with `{ _id: 1, n: 1, name: "pen" }` and `{
/// _id: 2, n: 2, name: "ink" }`, and `stock` with `{ _id: 9, n: 9 }`.
async fn insert_items(started: &Started) {
    let items = json!([{ "_id": 1, "n": 1, "name": "pen" }, { "_id": 2, "n": 2, "name": "ink" }]);
    send(started, Some("items"), "insertMany", vec![items]).await.unwrap();
    send(started, Some("stock"), "insertOne", vec![json!({ "_id": 9, "n": 9 })]).await.unwrap();
}

/// The functions of a script and the callbacks of an array's methods wait for the database, against a real server: the
/// exit criteria of M48.
mod playground_rewrite {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn runs_the_two_scripts_of_mongosters_notes_and_keeps_the_lines_of_1000() {
        let Some(server) = mongod(false) else { return };
        let started = started(&server, false).await;
        insert_items(&started).await;
        let tab = open_playground(&started).await;

        let printed = run(
            &started,
            &tab,
            "db.getCollectionNames().forEach((name) => { db[name].find().toArray().forEach((d) => print(d)) })",
        )
        .await;
        assert_eq!(printed.error, None, "{printed:?}");
        assert_eq!(
            printed.output,
            [r#"{ _id: 1, n: 1, name: "pen" }"#, r#"{ _id: 2, n: 2, name: "ink" }"#, "{ _id: 9, n: 9 }"]
        );

        let ids = run(
            &started,
            &tab,
            "function ids(name) { return db[name].find().toArray().map((d) => d._id) }\nids(\"items\")",
        )
        .await;
        assert_eq!(ids.error, None, "{ids:?}");
        assert_eq!(
            serde_json::to_value(&ids.value).unwrap(),
            json!({ "kind": "value", "value": [{ "$numberInt": "1" }, { "$numberInt": "2" }] })
        );

        let mut lines: Vec<String> = (1..=996).map(|n| format!("var x{n} = db.items.countDocuments()")).collect();
        lines.extend(
            ["function f() {", "throw new Error(\"after \" + db.items.countDocuments())", "}", "f()"].map(String::from),
        );
        let long = run(&started, &tab, &lines.join("\n")).await;
        let error = long.error.expect("the script fails");
        assert_eq!((error.message.as_str(), error.line), ("after 2", Some(998)));
        started.core.services().engines.disconnect_all().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn writes_in_a_for_each_one_after_the_other_and_names_what_cannot_wait() {
        let Some(server) = mongod(false) else { return };
        let started = started(&server, false).await;
        insert_items(&started).await;
        let tab = open_playground(&started).await;

        let logged = run(
            &started,
            &tab,
            "[1, 2, 3].forEach((n) => db.log.insertOne({ _id: n }))\ndb.log.find().sort({ _id: 1 }).toArray().map((d) => d._id)",
        )
        .await;
        assert_eq!(logged.error, None, "{logged:?}");
        assert_eq!(
            serde_json::to_value(&logged.value).unwrap(),
            json!({ "kind": "value", "value": [{ "$numberInt": "1" }, { "$numberInt": "2" }, { "$numberInt": "3" }] })
        );

        let sorted =
            run(&started, &tab, "[2, 1].sort((a, b) => db.items.findOne({ n: a }).n - db.items.findOne({ n: b }).n)")
                .await;
        let error = sorted.error.expect("the sort fails");
        assert_eq!(
            error.message,
            "db.items.findOne({ n: a }) gives its result later, and the function given to sort() cannot wait for it: \
             move the call to a function or a method, which can."
        );
        assert_eq!(error.line, Some(1));
        started.core.services().engines.disconnect_all().await;
    }
}

/// The methods of an array and a cursor's `map` wait for a function that calls the database, against a real server.
mod playground_runtime {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn maps_and_updates_with_functions_that_call_the_database() {
        let Some(server) = mongod(false) else { return };
        let started = started(&server, false).await;
        let orders = json!([{ "_id": 1, "userId": 7 }, { "_id": 2, "userId": 8 }]);
        send(&started, Some("orders"), "insertMany", vec![orders]).await.unwrap();
        let users = json!([{ "_id": 7, "name": "Ada" }, { "_id": 8, "name": "Bob" }]);
        send(&started, Some("users"), "insertMany", vec![users]).await.unwrap();
        let tab = open_playground(&started).await;

        let names = run(
            &started,
            &tab,
            &[
                "const mapped = db.orders.find().sort({ _id: 1 }).map((o) => db.users.findOne({ _id: o.userId }).name).toArray();",
                "[7, 8].forEach((id) => db.users.updateOne({ _id: id }, { $set: { seen: true } }));",
                "[mapped, [7, 8].map((id) => db.users.findOne({ _id: id }).name), db.users.countDocuments({ seen: true })]",
            ]
            .join("\n"),
        )
        .await;
        assert_eq!(names.error, None, "{names:?}");
        assert_eq!(
            serde_json::to_value(&names.value).unwrap(),
            json!({ "kind": "value", "value": [["Ada", "Bob"], ["Ada", "Bob"], { "$numberInt": "2" }] })
        );
        started.core.services().engines.disconnect_all().await;
    }
}
