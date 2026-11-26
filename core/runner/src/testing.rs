//! Ports of the runner for the unit tests: features, a server that answers or fails as a test says, dialogs that
//! answer as given, and the app's state, kept and reduced as the core keeps it. Ported from
//! `test/unit/runner/harness.ts`.
//!
//! A feature of the contract is a plain function, which captures nothing: the test features below take the plan they
//! return from their arguments ([`plan_intent`]).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use crate::ports::{
    AppAction, AppActions, CancellationToken, Clock, Connections, Dialogs, EngineReply, Engines, FileWriter,
    MemoryState, PortFuture, Progress, RunnerPorts, StateHolder,
};
use crate::runtime::Runner;
use crate::thrown::Thrown;
use datardo_shared::bridge::Intent;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, redis_command};
use datardo_shared::feature::{
    Answers, Danger, Decided, EngineStep, FileStep, OperationFeature, Outcome, Plan, Platform, RunnableFeature, Step,
    Undo, args_of, run,
};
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
    let state = Arc::new(MemoryState::new(options.state));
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
        oplog: None,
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
