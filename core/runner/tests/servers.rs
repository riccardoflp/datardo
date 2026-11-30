//! The runner against a real MongoDB (docs/testing.md), from `test/integration/oplog/oplog.test.ts` and
//! `test/integration/transfer/round-trips.test.ts`: the reads of redis-oplog before and after a write, and the
//! documents of a fed step sent in batches, with the duplicates the server refuses counted. The `mongod` is started
//! from `MONGOMS_SYSTEM_BINARY` on a free port, with no persistence, and stopped when the tests end; without it a test
//! says it is skipped and passes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use datardo_engines::{ClientSettings, Engines as EngineClients};
use datardo_runner::ports::{
    AppActions, CancellationToken, Catalog, Clock, Connections, Dialogs, EngineReply, Engines, FedBatch, FedSummary,
    FeedReader, Feeds, FileWriter, MemoryState, OplogClients, PortFuture, Progress, RunnerPorts, StateHolder,
};
use datardo_runner::{Runner, StartOptions, Thrown};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, MongoRequest, RedisRequest};
use datardo_shared::feature::{
    After, Answers, Danger, EngineStep, FileStep, Level, OperationFeature, Plan, Platform, RunnableFeature, Step, Undo,
    args_of, run,
};
use datardo_shared::feed::{DocumentsFeed, FedTotals, FeedBatches, StepFeed};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Bytes, Json, to_json};
use datardo_shared::question::Question;
use datardo_shared::state::initial_state;
use datardo_shared::state::runner::Confirmation;
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::VecDeque;
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::OnceCell;

static MONGOD: OnceCell<Option<String>> = OnceCell::const_new();

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").and_then(|listener| listener.local_addr()).map_or(0, |address| address.port())
}

/// A `mongod` on a free port, which a watchdog stops when this test process ends; its connection string.
fn start_mongod() -> Option<String> {
    let binary = std::env::var("MONGOMS_SYSTEM_BINARY").ok().filter(|value| !value.is_empty())?;
    let port = free_port();
    let folder = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("datardo-runner-{}-mongod", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).ok()?;
    let script = "\"$@\" >/dev/null 2>&1 & child=$!; \
                  while kill -0 \"$WATCHED\" 2>/dev/null && kill -0 \"$child\" 2>/dev/null; do sleep 0.5; done; \
                  kill \"$child\" 2>/dev/null; wait \"$child\"";
    Command::new("sh")
        .arg("-c")
        .arg(script)
        .arg("watchdog")
        .arg(binary)
        .args(["--port", &port.to_string(), "--bind_ip", "127.0.0.1", "--dbpath"])
        .arg(&folder)
        .arg("--logpath")
        .arg(folder.join("mongod.log"))
        .env("WATCHED", std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some(format!("mongodb://127.0.0.1:{port}"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

async fn mongod() -> Option<String> {
    let uri = MONGOD.get_or_init(|| async { start_mongod() }).await.clone();
    if uri.is_none() {
        eprintln!("skipped: no MongoDB (set MONGOMS_SYSTEM_BINARY)");
    }
    uri
}

struct EnginesPort(Arc<EngineClients>);

impl Engines for EnginesPort {
    fn send<'a>(
        &'a self,
        request: &'a ConnectionRequest,
        cancel: &'a CancellationToken,
    ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
        Box::pin(async move {
            match self.0.send(request, cancel).await {
                Ok(datardo_engines::EngineReply::Mongo(json)) => Ok(EngineReply::Mongo(json)),
                Ok(datardo_engines::EngineReply::Redis(reply)) => Ok(EngineReply::Redis(reply)),
                Ok(datardo_engines::EngineReply::Console(answer)) => Ok(EngineReply::Console(answer)),
                // What a cancel stopped is a cancel, as `core/app` wires the engines.
                Err(_) if cancel.is_cancelled() => Err(Thrown::cancelled()),
                Err(error) => Err(Thrown::Error(error.to_json())),
            }
        })
    }
}

struct NoActions;

impl AppActions for NoActions {
    fn get(&self, _name: &str) -> Option<datardo_runner::ports::AppAction> {
        None
    }
}

struct NoFiles;

impl FileWriter for NoFiles {
    fn write<'a>(
        &'a self,
        _step: &'a FileStep,
        _cancel: &'a CancellationToken,
        _progress: Progress,
    ) -> PortFuture<'a, Result<(), Thrown>> {
        Box::pin(async { Ok(()) })
    }
}

struct Yes;

impl Dialogs for Yes {
    fn ask(&self, _feature: &FeatureId, _question: Question) -> PortFuture<'static, Option<Answers>> {
        Box::pin(async { Some(Answers::new()) })
    }

    fn confirm(&self, _feature: &FeatureId, _confirmation: Confirmation) -> PortFuture<'static, bool> {
        Box::pin(async { true })
    }
}

struct Local;

impl Connections for Local {
    fn is_read_only(&self, _connection: &ConnectionId) -> bool {
        false
    }

    fn name(&self, _connection: &ConnectionId) -> String {
        "Local".to_owned()
    }
}

struct Now;

impl Clock for Now {
    fn now(&self) -> f64 {
        1000.0
    }
}

/// The documents a feed holds, cut into batches of the step's size.
struct HeldFeeds;

struct Held(VecDeque<FedBatch>);

impl FeedReader for Held {
    fn next(&mut self) -> PortFuture<'_, Option<Result<FedBatch, Thrown>>> {
        let batch = self.0.pop_front();
        Box::pin(async move { batch.map(Ok) })
    }
}

impl Feeds for HeldFeeds {
    fn read(&self, feeds: Vec<DocumentsFeed>, batches: FeedBatches, _cancel: CancellationToken) -> Box<dyn FeedReader> {
        let size = usize::try_from(batches.documents).unwrap().max(1);
        let mut all = VecDeque::new();
        for (feed, each) in feeds.into_iter().enumerate() {
            if let DocumentsFeed::Documents { documents } = each {
                all.extend(documents.chunks(size).map(|chunk| FedBatch { feed, documents: chunk.to_vec() }));
            }
        }
        Box::new(Held(all))
    }
}

/// The oplog clients of the tests: what they were given to publish, as channel and message.
struct Published(Arc<Mutex<Vec<(String, String)>>>);

impl OplogClients for Published {
    fn send<'a>(
        &'a self,
        _mongo: &'a ConnectionId,
        _linked: &'a ConnectionId,
        requests: &'a [RedisRequest],
    ) -> PortFuture<'a, Result<(), Thrown>> {
        let mut published = self.0.lock().unwrap();
        for request in requests {
            let word = |at: usize| request.command.get(at).and_then(Bytes::as_text).unwrap_or_default().to_owned();
            published.push((word(1), word(2)));
        }
        Box::pin(async { Ok(()) })
    }

    fn secrets(&self, _linked: &ConnectionId) -> Vec<String> {
        vec![]
    }
}

/// Runs the plan it is started with, under `plan`.
fn plan_in_args(
    _context: &datardo_shared::feature::Context,
    answers: &Answers,
) -> datardo_shared::feature::Decided<datardo_shared::feature::Outcome> {
    let plan: Plan = serde_json::from_value(args_of(answers)["plan"].clone())?;
    Ok(run(plan))
}

/// Every feature of the catalog, and `test.write`, which runs the plan it is given.
struct Features;

impl datardo_runner::ports::Features for Features {
    fn get(&self, id: &str) -> Option<RunnableFeature> {
        if id == "test.write" {
            return Some(RunnableFeature::Operation(OperationFeature { id: "test.write", plan: plan_in_args }));
        }
        datardo_runner::ports::Features::get(&Catalog, id)
    }

    fn ids(&self) -> Vec<String> {
        let mut ids = datardo_runner::ports::Features::ids(&Catalog);
        ids.push("test.write".to_owned());
        ids
    }
}

/// The runner on a real `mongod`, as the connection `local` of database `database`, linked to `cache` for
/// redis-oplog.
struct Live {
    runner: Arc<Runner>,
    state: Arc<MemoryState>,
    clients: Arc<EngineClients>,
    published: Arc<Mutex<Vec<(String, String)>>>,
    totals: Arc<Mutex<Vec<FedTotals>>>,
}

impl Live {
    async fn open(uri: &str) -> Self {
        let clients = EngineClients::new();
        let local = ConnectionId::from("local");
        let cancel = CancellationToken::new();
        let connected = clients.connect(&local, &ClientSettings::new(EngineName::Mongodb, uri, 10_000), &cancel).await;
        assert!(connected.is_ok(), "{connected:?}");
        let mut state = initial_state();
        let secrets = json!({ "connectionString": false, "password": false, "secretOptions": [], "keyPassword": false,
                              "sshPassword": false, "passphrase": false });
        state.connections = serde_json::from_value(json!({
            "loaded": true,
            "saved": [
                { "id": "local", "name": "Local", "engine": "mongodb", "hosts": "127.0.0.1", "readOnly": false,
                  "keepsUndo": true, "address": "mongodb://127.0.0.1", "secrets": secrets, "publishesTo": "cache" },
                { "id": "cache", "name": "Cache", "engine": "redis", "hosts": "127.0.0.1", "readOnly": false,
                  "keepsUndo": true, "address": "redis://127.0.0.1", "secrets": secrets },
            ],
            "live": {}, "keychain": true, "readOnlyFile": false,
        }))
        .unwrap();
        let state = Arc::new(MemoryState::new(state));
        let published = Arc::new(Mutex::new(Vec::new()));
        let totals: Arc<Mutex<Vec<FedTotals>>> = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&totals);
        let summary: FedSummary = Arc::new(move |_context, _plan, counted| {
            kept.lock().unwrap().push(counted.clone());
            None
        });
        let runner = Runner::new(RunnerPorts {
            features: Arc::new(Features),
            engines: Arc::new(EnginesPort(Arc::clone(&clients))),
            app_actions: Arc::new(NoActions),
            files: Arc::new(NoFiles),
            dialogs: Arc::new(Yes),
            state: Arc::clone(&state) as Arc<dyn StateHolder>,
            platform: Platform::Linux,
            zone: datardo_shared::zone::LocalZone::UTC,
            connections: Arc::new(Local),
            clock: Arc::new(Now),
            oplog: Some(Arc::new(Published(Arc::clone(&published)))),
            feeds: Some(Arc::new(HeldFeeds)),
            fed_summary: Some(summary),
            ends_with_own_message: None,
        });
        Self { runner, state, clients, published, totals }
    }

    async fn start(&self, plan: &Plan) -> IntentResult {
        let intent = Intent {
            feature: FeatureId::from("test.write"),
            target: Target::App,
            place: None,
            args: Some(json!({ "plan": to_json(plan) })),
        };
        self.runner.start(intent, StartOptions::default()).await
    }

    async fn find(&self, database: &str) -> Json {
        let request = ConnectionRequest {
            connection: ConnectionId::from("local"),
            request: EngineRequest::Mongodb(MongoRequest {
                limit: Some(10_000),
                ..mongo(database, "find", vec![json!({})])
            }),
        };
        match self.clients.send(&request, &CancellationToken::new()).await {
            Ok(datardo_engines::EngineReply::Mongo(json)) => json,
            other => panic!("find failed: {other:?}"),
        }
    }

    async fn published(&self) -> Vec<(String, String)> {
        self.runner.publishing().idle().await;
        self.published.lock().unwrap().clone()
    }
}

fn mongo(database: &str, method: &str, arguments: Vec<Json>) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: Some("orders".to_owned()),
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

fn step(database: &str, method: &str, arguments: Vec<Json>, fed: Option<StepFeed>) -> Step {
    Step::Engine(EngineStep {
        text: format!("db.orders.{method}(…)"),
        on_failure: None,
        group: None,
        connection: ConnectionId::from("local"),
        request: EngineRequest::Mongodb(mongo(database, method, arguments)),
        writes: true,
        fed: fed.map(Box::new),
    })
}

fn plan(steps: Vec<Step>, publishes: bool) -> Plan {
    Plan {
        title: "Write".into(),
        steps,
        danger: Danger::None,
        touches: None,
        undo: Undo::Cannot { cannot: "Nothing is kept.".into() },
        publishes,
        after: vec![After::Notify {
            level: Level::Success,
            text: "Done.".into(),
            actions: None,
            details: None,
            element: None,
        }],
    }
}

fn int(value: i32) -> Json {
    json!({ "$numberInt": value.to_string() })
}

mod oplog_publish {
    use super::*;

    #[tokio::test]
    async fn publishes_an_update_to_the_collection_s_channel_and_to_the_document_s_with_the_fields_it_changed() {
        let Some(uri) = mongod().await else { return };
        let live = Live::open(&uri).await;
        let database = "runner_oplog_update";
        let seed = step(database, "insertMany", vec![json!([{ "_id": "o1", "status": "new" }])], None);
        assert_eq!(live.start(&plan(vec![seed], false)).await, IntentResult::Done);
        let update =
            step(database, "updateOne", vec![json!({ "_id": "o1" }), json!({ "$set": { "status": "paid" } })], None);
        assert_eq!(live.start(&plan(vec![update], true)).await, IntentResult::Done);
        let message = r#"{"e":"u","d":{"_id":"o1"},"f":["status"]}"#.to_owned();
        assert_eq!(
            live.published().await,
            vec![("orders".to_owned(), message.clone()), ("orders::o1".to_owned(), message)]
        );
    }

    #[tokio::test]
    async fn publishes_a_delete_by_filter_for_each_document_it_matched() {
        let Some(uri) = mongod().await else { return };
        let live = Live::open(&uri).await;
        let database = "runner_oplog_delete";
        let documents =
            json!([{ "_id": "a", "kind": "old" }, { "_id": "b", "kind": "old" }, { "_id": "c", "kind": "new" }]);
        assert_eq!(
            live.start(&plan(vec![step(database, "insertMany", vec![documents], None)], false)).await,
            IntentResult::Done
        );
        let delete = step(database, "deleteMany", vec![json!({ "kind": "old" })], None);
        assert_eq!(live.start(&plan(vec![delete], true)).await, IntentResult::Done);
        let channels: Vec<String> = live.published().await.into_iter().map(|(channel, _)| channel).collect();
        assert_eq!(channels, vec!["orders", "orders::a", "orders", "orders::b"]);
        assert_eq!(live.find(database).await, json!([{ "_id": "c", "kind": "new" }]));
    }
}

mod transfer_import {
    use super::*;

    #[tokio::test]
    async fn inserts_the_documents_after_the_duplicates_and_says_how_many_failed() {
        let Some(uri) = mongod().await else { return };
        let live = Live::open(&uri).await;
        let database = "runner_fed_import";
        let existing = step(database, "insertMany", vec![json!([{ "_id": int(2) }, { "_id": int(5) }])], None);
        assert_eq!(live.start(&plan(vec![existing], false)).await, IntentResult::Done);
        let documents: Vec<Json> = (1..=2500).map(|n| json!({ "_id": int(n), "n": int(n) })).collect();
        let fed = StepFeed {
            feed: DocumentsFeed::Documents { documents },
            batches: FeedBatches { documents: 1000, bytes: None },
            work: None,
            whole: false,
        };
        let import = step(database, "insertMany", vec![json!([]), json!({ "ordered": false })], Some(fed));
        assert_eq!(live.start(&plan(vec![import], false)).await, IntentResult::Done);
        let totals = to_json(&live.totals.lock().unwrap()[0]);
        assert_eq!(totals["ended"], "done");
        let counted = &totals["steps"][0];
        assert_eq!(counted["read"], 2500);
        assert_eq!(counted["inserted"], 2498);
        assert_eq!(counted["duplicates"], 2);
        assert_eq!(counted["failed"], 0);
        assert!(counted["firstError"].as_str().unwrap().contains("E11000"));
        assert_eq!(live.find(database).await.as_array().unwrap().len(), 2500);
        assert!(live.state.get().runner.log.iter().any(|line| line.text == "[test.write] 2498 changed"));
    }
}

mod transfer_move {
    use super::*;

    #[tokio::test]
    async fn moves_a_collection_to_another_database_with_rename_collection_on_admin_and_no_insert() {
        let Some(uri) = mongod().await else { return };
        let live = Live::open(&uri).await;
        let documents = json!([{ "_id": int(1) }, { "_id": int(2) }]);
        let seeded = step("runner_move_a", "insertMany", vec![documents], None);
        assert_eq!(live.start(&plan(vec![seeded], false)).await, IntentResult::Done);
        let command =
            json!({ "renameCollection": "runner_move_a.orders", "to": "runner_move_b.orders", "dropTarget": false });
        let Step::Engine(mut rename) = step("admin", "runCommand", vec![command], None) else { unreachable!() };
        if let EngineRequest::Mongodb(request) = &mut rename.request {
            request.collection = None;
        }
        assert_eq!(live.start(&plan(vec![Step::Engine(rename)], true)).await, IntentResult::Done);
        assert_eq!(live.find("runner_move_b").await.as_array().unwrap().len(), 2);
        assert!(live.find("runner_move_a").await.as_array().unwrap().is_empty());
        assert!(live.published().await.is_empty());
    }

    #[tokio::test]
    async fn keeps_the_source_when_a_document_of_its_copy_fails_and_names_the_group() {
        let Some(uri) = mongod().await else { return };
        let live = Live::open(&uri).await;
        let database = "runner_move_whole";
        let validator = json!({ "validator": { "n": { "$type": "int" } } });
        let Step::Engine(mut create) = step(database, "createCollection", vec![json!("orders"), validator], None)
        else {
            unreachable!()
        };
        if let EngineRequest::Mongodb(request) = &mut create.request {
            request.collection = None;
        }
        let documents = vec![json!({ "_id": int(1), "n": int(1) }), json!({ "_id": int(2), "n": "two" })];
        let fed = StepFeed {
            feed: DocumentsFeed::Documents { documents },
            batches: FeedBatches { documents: 1000, bytes: None },
            work: None,
            whole: true,
        };
        let mut steps = vec![
            Step::Engine(create),
            step(database, "insertMany", vec![json!([]), json!({ "ordered": false })], Some(fed)),
            step(database, "deleteMany", vec![json!({})], None),
        ];
        for each in &mut steps {
            if let Step::Engine(engine) = each {
                engine.group = Some("orders".to_owned());
            }
        }
        assert_eq!(live.start(&plan(steps, false)).await, IntentResult::Done);
        assert_eq!(live.find(database).await.as_array().unwrap().len(), 1, "the delete after the copy did not run");
        let totals = to_json(&live.totals.lock().unwrap()[0]);
        assert_eq!(totals["failedGroups"][0]["group"], "orders");
        assert!(totals["failedGroups"][0]["error"].as_str().unwrap().starts_with("1 documents were not written"));
    }
}

/// Sends a request on the connection `local` through the runner's engines, as a feature's read is sent.
async fn sent_by_runner(live: &Live, request: MongoRequest, cancel: &CancellationToken) -> Result<EngineReply, Thrown> {
    let request =
        ConnectionRequest { connection: ConnectionId::from("local"), request: EngineRequest::Mongodb(request) };
    live.runner.ports().engines.send(&request, cancel).await
}

/// The operations of Datardo's runs still on the server in `database`: those whose comment starts with `datardo:`.
async fn operations_of_runs(live: &Live, database: &str) -> Vec<Json> {
    let datardo = json!({ "$regex": "^datardo:" });
    let listed = MongoRequest {
        collection: None,
        ..mongo(
            "admin",
            "runCommand",
            vec![json!({
                "aggregate": int(1),
                "pipeline": [
                    { "$currentOp": { "allUsers": false, "idleCursors": false } },
                    { "$match": {
                        "ns": { "$regex": format!("^{database}\\.") },
                        "$or": [{ "command.comment": datardo }, { "cursor.originatingCommand.comment": datardo }],
                    } },
                ],
                "cursor": {},
            })],
        )
    };
    let request =
        ConnectionRequest { connection: ConnectionId::from("local"), request: EngineRequest::Mongodb(listed) };
    match live.clients.send(&request, &CancellationToken::new()).await {
        Ok(datardo_engines::EngineReply::Mongo(reply)) => {
            reply["cursor"]["firstBatch"].as_array().cloned().unwrap_or_default()
        }
        other => panic!("$currentOp failed: {other:?}"),
    }
}

/// Waits until no operation of Datardo's runs is on the server, at most `within`; whether none is left.
async fn none_left_within(live: &Live, database: &str, within: Duration) -> bool {
    let until = Instant::now() + within;
    loop {
        if operations_of_runs(live, database).await.is_empty() {
            return true;
        }
        if Instant::now() > until {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn seeded(live: &Live, database: &str, count: i32) {
    let documents: Vec<Json> = (1..=count).map(|n| json!({ "_id": int(n) })).collect();
    let seed = step(database, "insertMany", vec![Json::Array(documents)], None);
    assert_eq!(live.start(&plan(vec![seed], false)).await, IntentResult::Done);
}

mod runner_cancel {
    use super::*;

    #[tokio::test]
    async fn a_find_of_30_seconds_cancelled_after_1_second_is_gone_from_the_server_within_2_seconds_and_the_next_query_works()
     {
        let Some(uri) = mongod().await else { return };
        let live = Live::open(&uri).await;
        let database = "runner_cancel_find";
        seeded(&live, database, 1).await;
        let slow = MongoRequest {
            limit: Some(50),
            ..mongo(
                database,
                "find",
                vec![
                    json!({ "$expr": { "$function": {
                        "body": "function() { sleep(30000); return true; }", "args": [], "lang": "js" } } }),
                    json!({ "comment": "datardo:run" }),
                ],
            )
        };
        let cancel = CancellationToken::new();
        let stopping = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            stopping.cancel();
        });
        let begun = Instant::now();
        let reply = sent_by_runner(&live, slow, &cancel).await;
        assert!(reply.is_err(), "{reply:?}");
        assert!(begun.elapsed() < Duration::from_secs(3), "the wait stops at once");
        assert!(
            none_left_within(&live, database, Duration::from_secs(2)).await,
            "{:?}",
            operations_of_runs(&live, database).await
        );
        let next = MongoRequest {
            limit: Some(50),
            ..mongo(database, "find", vec![json!({}), json!({ "comment": "datardo:run" })])
        };
        let found = sent_by_runner(&live, next, &CancellationToken::new()).await;
        assert!(
            matches!(found, Ok(EngineReply::Mongo(Json::Array(ref documents))) if documents.len() == 1),
            "{found:?}"
        );
    }

    #[tokio::test]
    async fn a_pipeline_that_writes_is_cancelled_too_and_leaves_its_target_as_it_was() {
        let Some(uri) = mongod().await else { return };
        let live = Live::open(&uri).await;
        let database = "runner_cancel_out";
        seeded(&live, database, 3).await;
        let target = MongoRequest {
            collection: Some("paid".to_owned()),
            ..mongo(database, "insertMany", vec![json!([{ "_id": "kept" }])])
        };
        let request =
            ConnectionRequest { connection: ConnectionId::from("local"), request: EngineRequest::Mongodb(target) };
        assert!(live.clients.send(&request, &CancellationToken::new()).await.is_ok());
        let slow = json!({ "$match": { "$expr": { "$function": {
            "body": "function() { sleep(10000); return true; }", "args": [], "lang": "js" } } } });
        let written = step(
            database,
            "aggregate",
            vec![json!([slow, { "$out": "paid" }]), json!({ "allowDiskUse": true, "comment": "datardo:run" })],
            None,
        );
        let runner = Arc::clone(&live.runner);
        let cancelling = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            runner.cancel_latest()
        });
        let ended = live.start(&plan(vec![written], false)).await;
        assert!(cancelling.await.unwrap(), "a plan of one step that carries its comment can be cancelled");
        assert_eq!(ended, IntentResult::Cancelled);
        assert!(
            none_left_within(&live, database, Duration::from_secs(2)).await,
            "{:?}",
            operations_of_runs(&live, database).await
        );
        let paid = ConnectionRequest {
            connection: ConnectionId::from("local"),
            request: EngineRequest::Mongodb(MongoRequest {
                collection: Some("paid".to_owned()),
                limit: Some(10),
                ..mongo(database, "find", vec![json!({})])
            }),
        };
        match live.clients.send(&paid, &CancellationToken::new()).await {
            Ok(datardo_engines::EngineReply::Mongo(documents)) => assert_eq!(documents, json!([{ "_id": "kept" }])),
            other => panic!("find failed: {other:?}"),
        }
    }
}

mod runner_error {
    use super::*;
    use datardo_features::query::run::failure_line;

    #[tokio::test]
    async fn a_find_stopped_by_the_time_limit_of_the_setting_names_the_setting() {
        let Some(uri) = mongod().await else { return };
        let live = Live::open(&uri).await;
        let database = "runner_error_time_limit";
        seeded(&live, database, 64).await;
        // What `query.run` sends with `datardo.query.timeLimitSeconds` at 2: `maxTimeMS` 2000 and the time limit.
        let slow = MongoRequest {
            limit: Some(64),
            time_limit_ms: Some(2000),
            ..mongo(
                database,
                "find",
                vec![
                    json!({ "$where": "sleep(300) || true" }),
                    json!({ "maxTimeMS": int(2000), "comment": "datardo:run" }),
                ],
            )
        };
        let failed = sent_by_runner(&live, slow, &CancellationToken::new()).await;
        let Err(Thrown::Error(error)) = failed else { panic!("Expected the time limit, got {failed:?}") };
        let line = failure_line(error.get("code"), error["message"].as_str().unwrap_or_default(), 2000.0);
        assert_eq!(
            line.message,
            "Stopped after 2 seconds, the time limit of the setting datardo.query.timeLimitSeconds. Raise it, or narrow the query."
        );
    }
}

mod transfer_export {
    use super::*;
    use datardo_features::transfer::export::{ExportWriterArgs, export_request};

    fn writer_args(database: &str, query: Json) -> ExportWriterArgs {
        let mut args = json!({
            "task": null, "connection": "local", "database": database, "collection": "orders", "format": "jsonl",
            "filter": "", "projection": "", "batchSize": 1000,
        });
        args.as_object_mut().unwrap().extend(query.as_object().cloned().unwrap());
        serde_json::from_value(args).unwrap()
    }

    async fn exported(live: &Live, args: &ExportWriterArgs) -> Result<EngineReply, Thrown> {
        let request = MongoRequest { limit: Some(1000), ..export_request(args).unwrap() };
        sent_by_runner(live, request, &CancellationToken::new()).await
    }

    #[tokio::test]
    async fn exports_the_documents_of_a_query_with_its_collation_and_reads_with_its_hint() {
        let Some(uri) = mongod().await else { return };
        let live = Live::open(&uri).await;
        let database = "transfer_export_collation";
        let names = json!([{ "name": "mario" }, { "name": "Mario" }, { "name": "MARIO" }, { "name": "luigi" }]);
        assert_eq!(
            live.start(&plan(vec![step(database, "insertMany", vec![names], None)], false)).await,
            IntentResult::Done
        );
        let index = step(database, "createIndex", vec![json!({ "status": int(1) })], None);
        assert_eq!(live.start(&plan(vec![index], false)).await, IntentResult::Done);
        let query = json!({ "filter": "{ name: \"mario\" }", "collation": "{ locale: \"en\", strength: 2 }" });
        let found = exported(&live, &writer_args(database, query)).await;
        assert!(
            matches!(found, Ok(EngineReply::Mongo(Json::Array(ref documents))) if documents.len() == 3),
            "{found:?}"
        );
        let hinted = exported(&live, &writer_args(database, json!({ "hint": "status_1" }))).await;
        assert!(
            matches!(hinted, Ok(EngineReply::Mongo(Json::Array(ref documents))) if documents.len() == 4),
            "{hinted:?}"
        );
        let Err(Thrown::Error(error)) =
            exported(&live, &writer_args(database, json!({ "hint": "no_such_index" }))).await
        else {
            panic!("Expected MongoDB's error")
        };
        assert!(error["message"].as_str().unwrap_or_default().contains("hint"), "{error}");
    }
}
