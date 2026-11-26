//! Ports of the runner for the unit tests: features, a server that answers or fails as a test says, dialogs that
//! answer as given, and the app's state, kept and reduced as the core keeps it. Ported from
//! `test/unit/runner/harness.ts`.
//!
//! A feature of the contract is a plain function, which captures nothing: the test features below take the plan they
//! return from their arguments ([`plan_intent`]).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use crate::ports::{
    AppAction, AppActions, CancellationToken, Clock, Connections, Dialogs, EngineReply, Engines, FedBatch, FedSummary,
    FeedReader, Feeds, FileWriter, MemoryState, OplogClients, PortFuture, Progress, RunnerPorts, StateHolder,
};
use crate::runtime::Runner;
use crate::thrown::Thrown;
use datardo_shared::bridge::Intent;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest, RedisReply, redis_command};
use datardo_shared::feature::{
    Answers, Danger, Decided, EngineStep, FileStep, OperationFeature, Outcome, Plan, Platform, RunnableFeature, Step,
    Undo, args_of, run,
};
use datardo_shared::feed::{DocumentsFeed, FedWork, FeedBatches, StepFeed};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Bytes, Json};
use datardo_shared::question::Question;
use datardo_shared::state::runner::Confirmation;
use datardo_shared::state::{AppState, initial_state};
use datardo_shared::target::Target;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// What the server answers to a request, or fails with.
pub type Server =
    Arc<dyn Fn(ConnectionRequest, CancellationToken) -> PortFuture<'static, Result<EngineReply, Thrown>> + Send + Sync>;

/// A test of a connection's name.
pub type ConnectionTest = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// What a test changes in the ports.
pub struct Options {
    pub features: Vec<RunnableFeature>,
    /// The answers of every question; `None` cancels it.
    pub answers: Option<Answers>,
    /// Whether every confirmation is accepted.
    pub confirmed: bool,
    pub read_only: ConnectionTest,
    pub connected: ConnectionTest,
    pub server: Option<Server>,
    pub app_actions: HashMap<String, AppAction>,
    pub state: AppState,
    pub feeds: Option<Arc<dyn Feeds>>,
    pub fed_summary: Option<FedSummary>,
    pub oplog: Option<Arc<dyn OplogClients>>,
    /// The state, when the test holds it as well (an action that dispatches).
    pub holder: Option<Arc<MemoryState>>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            features: Vec::new(),
            answers: Some(Answers::new()),
            confirmed: true,
            read_only: Arc::new(|_| false),
            connected: Arc::new(|_| true),
            server: None,
            app_actions: HashMap::new(),
            state: initial_state(),
            feeds: None,
            fed_summary: None,
            oplog: None,
            holder: None,
        }
    }
}

/// A clock a test moves on.
pub struct TestClock(Mutex<f64>);

impl Clock for TestClock {
    fn now(&self) -> f64 {
        *self.0.lock().unwrap()
    }
}

struct FakeEngines {
    sent: Arc<Mutex<Vec<ConnectionRequest>>>,
    server: Option<Server>,
}

impl Engines for FakeEngines {
    fn send<'a>(
        &'a self,
        request: &'a ConnectionRequest,
        cancel: &'a CancellationToken,
    ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
        self.sent.lock().unwrap().push(request.clone());
        match &self.server {
            None => Box::pin(async { Ok(EngineReply::Redis(RedisReply::Bytes(Bytes::from_text("OK")))) }),
            Some(server) => server(request.clone(), cancel.clone()),
        }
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

struct FakeDialogs {
    answers: Option<Answers>,
    confirmed: bool,
    questions: Arc<Mutex<Vec<Question>>>,
    confirmations: Arc<Mutex<Vec<Confirmation>>>,
}

impl Dialogs for FakeDialogs {
    fn ask(&self, _feature: &FeatureId, question: Question) -> PortFuture<'static, Option<Answers>> {
        self.questions.lock().unwrap().push(question);
        let answers = self.answers.clone();
        Box::pin(async move { answers })
    }

    fn confirm(&self, _feature: &FeatureId, confirmation: Confirmation) -> PortFuture<'static, bool> {
        self.confirmations.lock().unwrap().push(confirmation);
        let confirmed = self.confirmed;
        Box::pin(async move { confirmed })
    }
}

struct FakeConnections {
    read_only: ConnectionTest,
    connected: ConnectionTest,
}

impl Connections for FakeConnections {
    fn is_read_only(&self, connection: &ConnectionId) -> bool {
        (self.read_only)(connection.as_str())
    }

    fn name(&self, connection: &ConnectionId) -> String {
        if connection == "local" { "Local".to_owned() } else { connection.0.clone() }
    }

    fn is_connected(&self, connection: &ConnectionId) -> bool {
        (self.connected)(connection.as_str())
    }
}

/// The ports, and what they saw.
pub struct Harness {
    pub runner: Arc<Runner>,
    pub sent: Arc<Mutex<Vec<ConnectionRequest>>>,
    pub questions: Arc<Mutex<Vec<Question>>>,
    pub confirmations: Arc<Mutex<Vec<Confirmation>>>,
    state: Arc<MemoryState>,
    clock: Arc<TestClock>,
}

impl Harness {
    /// The app's state now.
    pub fn state(&self) -> Arc<AppState> {
        self.state.get()
    }

    /// The texts of the Log, in order.
    pub fn log(&self) -> Vec<String> {
        self.state().runner.log.iter().map(|line| line.text.clone()).collect()
    }

    /// The keys the requests sent so far delete.
    pub fn sent_keys(&self) -> Vec<String> {
        self.sent.lock().unwrap().iter().map(key_of).collect()
    }

    /// How many requests were sent.
    pub fn sent_count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }

    /// Moves the time on.
    pub fn advance(&self, milliseconds: f64) {
        *self.clock.0.lock().unwrap() += milliseconds;
    }
}

/// Ports of the runner for a test.
pub fn harness(options: Options) -> Harness {
    let state = options.holder.unwrap_or_else(|| Arc::new(MemoryState::new(options.state)));
    let clock = Arc::new(TestClock(Mutex::new(1000.0)));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let questions = Arc::new(Mutex::new(Vec::new()));
    let confirmations = Arc::new(Mutex::new(Vec::new()));
    let features: HashMap<String, RunnableFeature> =
        options.features.into_iter().map(|feature| (feature.id().to_owned(), feature)).collect();
    let app_actions: Arc<dyn AppActions> = Arc::new(options.app_actions);
    let ports = RunnerPorts {
        features: Arc::new(features),
        engines: Arc::new(FakeEngines { sent: Arc::clone(&sent), server: options.server }),
        app_actions,
        files: Arc::new(NoFiles),
        dialogs: Arc::new(FakeDialogs {
            answers: options.answers,
            confirmed: options.confirmed,
            questions: Arc::clone(&questions),
            confirmations: Arc::clone(&confirmations),
        }),
        state: Arc::clone(&state) as Arc<dyn StateHolder>,
        platform: Platform::Windows,
        zone: datardo_shared::zone::LocalZone::UTC,
        connections: Arc::new(FakeConnections { read_only: options.read_only, connected: options.connected }),
        clock: Arc::clone(&clock) as Arc<dyn Clock>,
        oplog: options.oplog,
        feeds: options.feeds,
        fed_summary: options.fed_summary,
        ends_with_own_message: None,
    };
    Harness { runner: Runner::new(ports), sent, questions, confirmations, state, clock }
}

/// A step that deletes a Redis key on the connection `local`.
pub fn del_step(key: &str) -> EngineStep {
    EngineStep {
        text: format!("DEL {key}"),
        on_failure: None,
        group: None,
        connection: ConnectionId::from("local"),
        request: EngineRequest::Redis(redis_command(0, &["DEL", key])),
        writes: true,
        fed: None,
    }
}

/// A plan of these steps, with no danger unless one is given.
pub fn plan_of(title: &str, steps: Vec<EngineStep>, danger: Danger) -> Plan {
    Plan {
        title: title.to_owned(),
        steps: steps.into_iter().map(Step::Engine).collect(),
        danger,
        touches: None,
        undo: Undo::Cannot { cannot: "Nothing is kept.".to_owned() },
        publishes: false,
        after: Vec::new(),
    }
}

/// The key a request deletes.
pub fn key_of(request: &ConnectionRequest) -> String {
    match &request.request {
        EngineRequest::Redis(redis) => redis.command.get(1).and_then(Bytes::as_text).unwrap_or_default().to_owned(),
        EngineRequest::Mongodb(_) => String::new(),
    }
}

/// Runs the plan given in its arguments, under `plan`.
fn plan_in_args(_context: &datardo_shared::feature::Context, answers: &Answers) -> Decided<Outcome> {
    let plan: Plan = serde_json::from_value(args_of(answers)["plan"].clone())?;
    Ok(run(plan))
}

/// An operation that runs the plan it is started with ([`plan_intent`]).
pub fn plan_feature(id: &'static str) -> RunnableFeature {
    RunnableFeature::Operation(OperationFeature { id, plan: plan_in_args })
}

/// The intent that starts a feature of [`plan_feature`] with its plan.
pub fn plan_intent(id: &str, plan: &Plan) -> Intent {
    Intent {
        feature: FeatureId::from(id),
        target: Target::App,
        place: None,
        args: Some(serde_json::json!({ "plan": datardo_shared::json::to_json(plan) })),
    }
}

/// The intent that starts a feature on the app, with nothing.
pub fn intent(id: &str) -> Intent {
    Intent { feature: FeatureId::from(id), target: Target::App, place: None, args: None }
}

/// A server that fails for these keys, with this error, and answers 1 otherwise.
pub fn failing(keys: &'static [&'static str], error: Thrown) -> Server {
    Arc::new(move |request, _cancel| {
        let fails = keys.contains(&key_of(&request).as_str());
        let error = error.clone();
        Box::pin(async move { if fails { Err(error) } else { Ok(EngineReply::Redis(RedisReply::Number(1.0))) } })
    })
}

/// The JSON of a value, for comparisons.
pub fn json_of<T: serde::Serialize>(value: &T) -> Json {
    datardo_shared::json::to_json(value)
}

/// Lets the tasks spawned so far run until they wait for something.
pub async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

/// An insert step on `local`, `shop.<collection>`, whose documents come from a feed, as `fedStep` of the transfer area
/// makes it: sent with an empty list, in batches of 1,000.
pub fn fed_insert_step(
    collection: &str,
    method: &str,
    options: Json,
    feed: DocumentsFeed,
    work: Option<FedWork>,
) -> EngineStep {
    EngineStep {
        text: format!("db.{collection}.{method}([<documents>], {options})"),
        on_failure: None,
        group: None,
        connection: ConnectionId::from("local"),
        request: EngineRequest::Mongodb(MongoRequest {
            database: "shop".into(),
            collection: Some(collection.into()),
            method: method.into(),
            arguments: vec![Json::Array(vec![]), options],
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
        writes: true,
        fed: Some(Box::new(StepFeed { feed, batches: FeedBatches { documents: 1000, bytes: None }, work })),
    }
}

/// A reading of batches made beforehand, each given after a turn of the runtime.
struct GivenBatches(std::collections::VecDeque<FedBatch>);

impl FeedReader for GivenBatches {
    fn next(&mut self) -> PortFuture<'_, Option<Result<FedBatch, Thrown>>> {
        let batch = self.0.pop_front();
        Box::pin(async move {
            tokio::task::yield_now().await;
            batch.map(Ok)
        })
    }
}

/// The feeds of the tests: the documents a feed holds, cut into batches of the step's size.
pub struct TestFeeds;

impl Feeds for TestFeeds {
    fn read(&self, feeds: Vec<DocumentsFeed>, batches: FeedBatches, _cancel: CancellationToken) -> Box<dyn FeedReader> {
        let size = usize::try_from(batches.documents).unwrap().max(1);
        let mut all = std::collections::VecDeque::new();
        for (feed, each) in feeds.into_iter().enumerate() {
            let documents = match each {
                DocumentsFeed::Documents { documents } => documents,
                _ => vec![],
            };
            for chunk in documents.chunks(size) {
                all.push_back(FedBatch { feed, documents: chunk.to_vec() });
            }
        }
        Box::new(GivenBatches(all))
    }
}

/// The runner with its hooks of the undo history and of redis-oplog (`test/unit/undo/world.ts`): `undo.record`,
/// `undo.keep` and `oplog.publish` of the catalog, the actions of the undo history kept in memory, and a server that
/// keeps the documents of `shop.orders` of `local` in memory and answers the methods they use.
pub mod world {
    use super::*;
    use datardo_shared::feature::{After, Level};
    use datardo_shared::state::AppEvent;
    use datardo_shared::state::undo::UndoEntry;
    use datardo_shared::state::undo::UndoEvent;
    use serde_json::json;

    /// The documents of `shop.orders`, in the order they were written.
    pub type Orders = Arc<Mutex<Vec<Json>>>;

    /// What the actions of the undo history were given, and what the oplog clients sent.
    #[derive(Default)]
    pub struct Seen {
        /// The arguments of each `undo.write-operation`.
        pub written: Vec<Json>,
        /// The channel and message of each `PUBLISH`.
        pub published: Vec<(String, String)>,
    }

    /// The world of a test.
    pub struct World {
        pub test: Harness,
        pub orders: Orders,
        pub seen: Arc<Mutex<Seen>>,
    }

    impl World {
        /// Runs a plan as the feature `test.write`.
        pub async fn start(&self, plan: &Plan) -> datardo_shared::bridge::IntentResult {
            self.test.runner.start(plan_intent("test.write", plan), crate::start::StartOptions::default()).await
        }

        /// The newest operation of the history.
        pub fn newest(&self) -> UndoEntry {
            self.test.state().undo.entries.first().cloned().expect("nothing was recorded")
        }

        /// The documents of `shop.orders` now.
        pub fn orders(&self) -> Vec<Json> {
            self.orders.lock().unwrap().clone()
        }

        /// What the oplog clients sent so far, once every queued event went out.
        pub async fn published(&self) -> Vec<(String, String)> {
            self.test.runner.publishing().idle().await;
            self.seen.lock().unwrap().published.clone()
        }
    }

    fn ids_in(filter: Option<&Json>) -> Option<Vec<Json>> {
        let id = filter?.get("_id")?;
        Some(match id.get("$in").and_then(Json::as_array) {
            Some(ids) => ids.clone(),
            None => vec![id.clone()],
        })
    }

    fn matches(document: &Json, filter: Option<&Json>) -> bool {
        if let Some(ids) = ids_in(filter) {
            return document.get("_id").is_some_and(|id| ids.contains(id));
        }
        filter
            .and_then(Json::as_object)
            .is_none_or(|fields| fields.iter().all(|(name, value)| document.get(name) == Some(value)))
    }

    fn mongo(orders: &Orders, method: &str, arguments: &[Json]) -> Json {
        let mut data = orders.lock().unwrap();
        let filter = arguments.first();
        match method {
            "find" => Json::Array(data.iter().filter(|each| matches(each, filter)).cloned().collect()),
            "updateMany" => {
                let set = arguments.get(1).and_then(|update| update.get("$set")).and_then(Json::as_object).cloned();
                let mut count = 0;
                for document in data.iter_mut().filter(|each| matches(each, filter)) {
                    count += 1;
                    if let (Some(set), Json::Object(fields)) = (&set, document) {
                        for (name, value) in set {
                            fields.insert(name.clone(), value.clone());
                        }
                    }
                }
                json!({ "matchedCount": count, "modifiedCount": count })
            }
            "deleteMany" => {
                let before = data.len();
                data.retain(|each| !matches(each, filter));
                json!({ "deletedCount": before - data.len() })
            }
            "insertMany" => {
                let documents = filter.and_then(Json::as_array).cloned().unwrap_or_default();
                let count = documents.len();
                data.extend(documents);
                json!({ "insertedCount": count })
            }
            _ => json!({ "ok": 1 }),
        }
    }

    /// The server of `shop.orders`.
    fn orders_server(orders: &Orders) -> Server {
        let orders = Arc::clone(orders);
        Arc::new(move |request, _cancel| {
            let reply = match &request.request {
                EngineRequest::Mongodb(request) => {
                    EngineReply::Mongo(mongo(&orders, &request.method, &request.arguments))
                }
                EngineRequest::Redis(_) => EngineReply::Redis(RedisReply::Number(1.0)),
            };
            Box::pin(async move { Ok(reply) })
        })
    }

    /// `undo.keep`: the documents as they are before the steps, or their fingerprints after.
    fn keep_action(orders: &Orders) -> AppAction {
        let orders = Arc::clone(orders);
        Arc::new(move |args, _cancel, _progress| {
            let data = orders.lock().unwrap().clone();
            let reply = if args.get("phase").and_then(Json::as_str) == Some("after") {
                let ids = args.get("ids").and_then(Json::as_array).cloned().unwrap_or_default();
                let docs: Vec<Json> = ids
                    .iter()
                    .map(|id| {
                        let found = data.iter().find(|each| each.get("_id") == Some(id));
                        json!({ "id": id, "after": found.map(Json::to_string) })
                    })
                    .collect();
                json!({ "kind": "documents", "docs": docs })
            } else {
                let keeps = args.get("keeps").cloned().unwrap_or(Json::Null);
                let found: Vec<&Json> = match keeps.get("kind").and_then(Json::as_str) {
                    Some("ids") => {
                        let ids = keeps.get("ids").and_then(Json::as_array).cloned().unwrap_or_default();
                        data.iter().filter(|each| each.get("_id").is_some_and(|id| ids.contains(id))).collect()
                    }
                    Some("filter") => data.iter().filter(|each| matches(each, keeps.get("filter"))).collect(),
                    _ => vec![],
                };
                let docs: Vec<Json> = found
                    .into_iter()
                    .map(|each| {
                        json!({ "id": each["_id"], "before": each, "beforeFingerprint": each.to_string(), "size": 40 })
                    })
                    .collect();
                json!({ "kind": "documents", "docs": docs })
            };
            Box::pin(async move { Ok(reply) })
        })
    }

    /// What a test changes in the world.
    pub struct WorldOptions {
        /// The connection `local` links to for redis-oplog: `cache` unless said.
        pub publishes_to: Option<&'static str>,
        /// The stored settings.
        pub settings: Json,
        /// The answers of every question; `None` cancels it.
        pub answers: Option<Answers>,
        /// The error `undo.add-operation` fails with.
        pub add_fails: Option<&'static str>,
        /// The error the oplog clients fail with.
        pub publish_fails: Option<&'static str>,
        /// More features.
        pub features: Vec<RunnableFeature>,
    }

    impl Default for WorldOptions {
        fn default() -> Self {
            Self {
                publishes_to: Some("cache"),
                settings: json!({}),
                answers: Some(Answers::new()),
                add_fails: None,
                publish_fails: None,
                features: vec![],
            }
        }
    }

    struct TestOplog {
        seen: Arc<Mutex<Seen>>,
        fails: Option<&'static str>,
    }

    impl OplogClients for TestOplog {
        fn send<'a>(
            &'a self,
            _mongo: &'a ConnectionId,
            _linked: &'a ConnectionId,
            requests: &'a [datardo_shared::engine_request::RedisRequest],
        ) -> PortFuture<'a, Result<(), Thrown>> {
            if let Some(error) = self.fails {
                return Box::pin(async move { Err(Thrown::message(error)) });
            }
            let mut seen = self.seen.lock().unwrap();
            for request in requests {
                let word = |at: usize| request.command.get(at).and_then(Bytes::as_text).unwrap_or_default().to_owned();
                seen.published.push((word(1), word(2)));
            }
            Box::pin(async { Ok(()) })
        }

        fn secrets(&self, _linked: &ConnectionId) -> Vec<String> {
            vec!["s3cret".to_owned()]
        }
    }

    fn connections(publishes_to: Option<&str>) -> Json {
        let secrets = json!({ "connectionString": false, "password": false, "secretOptions": [], "keyPassword": false,
                              "sshPassword": false, "passphrase": false });
        let mut local = json!({ "id": "local", "name": "Local", "engine": "mongodb", "hosts": "db1:27017",
                                "readOnly": false, "keepsUndo": true, "address": "mongodb://db1:27017",
                                "secrets": secrets });
        if let Some(linked) = publishes_to {
            local["publishesTo"] = json!(linked);
        }
        let cache = json!({ "id": "cache", "name": "Cache local", "engine": "redis", "hosts": "cache:6379",
                            "readOnly": false, "keepsUndo": true, "address": "redis://cache", "secrets": secrets });
        json!({ "loaded": true, "saved": [local, cache], "live": {}, "keychain": true, "readOnlyFile": false })
    }

    /// Does nothing: `undo.limits`, which the record of each write starts after it.
    fn nothing(_context: &datardo_shared::feature::Context, _answers: &Answers) -> Decided<Outcome> {
        Ok(run(Plan { after: vec![], ..plan_of("Nothing", vec![], Danger::None) }))
    }

    /// The world of a test, with the documents o1, o2 and o3 of `shop.orders`, all `new`.
    pub fn world(options: WorldOptions) -> World {
        let orders: Orders = Arc::new(Mutex::new(
            (1..=3)
                .map(|n| json!({ "_id": format!("o{n}"), "status": "new", "n": { "$numberInt": n.to_string() } }))
                .collect(),
        ));
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut state = initial_state();
        state.connections = serde_json::from_value(connections(options.publishes_to)).unwrap();
        state.settings = serde_json::from_value(json!({ "stored": options.settings, "writable": true })).unwrap();
        let holder: Arc<MemoryState> = Arc::new(MemoryState::new(state));
        let mut app_actions: HashMap<String, AppAction> = HashMap::new();
        app_actions.insert("undo.keep".into(), keep_action(&orders));
        let written = Arc::clone(&seen);
        app_actions.insert(
            "undo.write-operation".into(),
            Arc::new(move |args, _cancel, _progress| {
                written.lock().unwrap().written.push(args);
                Box::pin(async { Ok(json!(2048)) })
            }),
        );
        let added = Arc::clone(&holder);
        let add_fails = options.add_fails;
        app_actions.insert(
            "undo.add-operation".into(),
            Arc::new(move |args, _cancel, _progress| {
                let outcome = match add_fails {
                    Some(error) => Err(Thrown::message(error)),
                    None => {
                        // The size of the file `undo.write-operation` wrote, as the actions of the undo history keep it.
                        let entry = UndoEntry { size: 2048, ..serde_json::from_value(args["entry"].clone()).unwrap() };
                        added.dispatch(AppEvent::Undo(UndoEvent::Recorded { entry }));
                        Ok(Json::Null)
                    }
                };
                Box::pin(async move { outcome })
            }),
        );
        let mut features = vec![
            plan_feature("test.write"),
            RunnableFeature::Operation(datardo_features::undo::record::RECORD),
            RunnableFeature::Read(datardo_features::undo::reads::keep::KEEP),
            RunnableFeature::Operation(datardo_features::oplog::publish::PUBLISH),
            RunnableFeature::Operation(OperationFeature { id: "undo.limits", plan: nothing }),
        ];
        features.extend(options.features);
        let oplog: Arc<dyn OplogClients> =
            Arc::new(TestOplog { seen: Arc::clone(&seen), fails: options.publish_fails });
        let test = harness(Options {
            features,
            answers: options.answers,
            server: Some(orders_server(&orders)),
            app_actions,
            holder: Some(holder),
            oplog: Some(oplog),
            ..Options::default()
        });
        World { test, orders, seen }
    }

    /// A step of `local` on `shop.orders`.
    pub fn orders_step(method: &str, arguments: Vec<Json>) -> EngineStep {
        EngineStep {
            text: format!("db.orders.{method}(…)"),
            on_failure: None,
            group: None,
            connection: ConnectionId::from("local"),
            request: EngineRequest::Mongodb(MongoRequest {
                database: "shop".into(),
                collection: Some("orders".into()),
                method: method.into(),
                arguments,
                limit: None,
                time_limit_ms: None,
                session: None,
            }),
            writes: true,
            fed: None,
        }
    }

    /// The plan of a write to `shop.orders` that keeps what `keeps` names, publishes, and says `<done>.`.
    pub fn orders_plan(done: &str, step: EngineStep, keeps: Json) -> Plan {
        Plan {
            title: done.to_owned(),
            steps: vec![Step::Engine(step)],
            danger: Danger::Confirm { text: format!("{done} in shop.orders?"), button: "Continue".into() },
            touches: None,
            undo: Undo::Keeps { keeps },
            publishes: true,
            after: vec![
                After::Notify {
                    level: Level::Success,
                    text: format!("{done}."),
                    actions: None,
                    details: None,
                    element: None,
                },
                After::Refresh { connection: Some(ConnectionId::from("local")) },
            ],
        }
    }

    /// `test.update-documents`: sets fields of the documents with these `_id`s.
    pub fn update_documents(ids: &[&str], set: Json) -> Plan {
        let ids: Vec<Json> = ids.iter().map(|id| json!(id)).collect();
        let step = orders_step("updateMany", vec![json!({ "_id": { "$in": ids } }), json!({ "$set": set })]);
        let keeps = json!({ "kind": "ids", "database": "shop", "collection": "orders", "ids": ids });
        orders_plan(&format!("Update {} documents", ids.len()), step, keeps)
    }

    /// `test.delete-documents`: deletes the documents matching a filter.
    pub fn delete_documents(filter: Json) -> Plan {
        let step = orders_step("deleteMany", vec![filter.clone()]);
        let keeps = json!({ "kind": "filter", "database": "shop", "collection": "orders", "filter": filter });
        orders_plan("Delete documents", step, keeps)
    }
}
