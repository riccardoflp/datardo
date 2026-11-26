//! What the unit tests of the MCP server's area build their inputs from (`test/unit/mcp/harness.ts`): the connections
//! Local (MongoDB) and Cache local (Redis), both connected, a context at a fixed time with the settings given, and a
//! driver that steps a tool's call round after round, answering each request with the replies a test gives, as the
//! app will.
//!
//! The TypeScript driver steps a call through `toolStep` of the area's index, which is not ported yet: here it is
//! given the step of the tool's group (or any function of that shape).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
// The harness carries every helper of `harness.ts`; not every one is used by the tests ported so far.
#![allow(dead_code)]

use super::types::{ToolArguments, ToolCall, ToolEnd, ToolStep};
use crate::connection::testing::{app_context, mongo_connection, redis_connection, state_with};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest, RedisRequest};
use datardo_shared::feature::{Context, Failure, Outcome, Plan};
use datardo_shared::ids::Place;
use datardo_shared::json::{Json, bytes_json};
use datardo_shared::state::AppState;
use datardo_shared::state::mcp::{McpServerState, McpState};
use serde_json::json;

/// Local: a MongoDB connection.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(&json!({}))
}

/// Cache local: a Redis connection.
pub(crate) fn cache() -> ConnectionView {
    redis_connection(&json!({}))
}

/// Prod: a read-only MongoDB connection.
pub(crate) fn prod() -> ConnectionView {
    mongo_connection(&json!({ "id": "c-prod", "name": "Prod", "readOnly": true }))
}

/// 17 November 2025, 17:20 UTC.
pub(crate) const NOW: f64 = 1_763_400_000_000.0;

/// What a state is made with.
#[derive(Default)]
pub(crate) struct StateOptions {
    /// The settings stored.
    pub settings: Option<Json>,
    /// The server's state.
    pub server: Option<McpServerState>,
    /// The ports warned of.
    pub warned_ports: Vec<u16>,
    /// The connections, Local and Cache local unless given.
    pub connections: Option<Vec<ConnectionView>>,
    /// Whether they are connected (they are unless `Some(false)`).
    pub connected: Option<bool>,
}

/// The app's state with Local and Cache local connected, the settings given, and the server's state.
pub(crate) fn mcp_state(options: StateOptions) -> AppState {
    let connections = options.connections.unwrap_or_else(|| vec![local(), cache()]);
    let ids: Vec<String> = connections.iter().map(|each| each.saved.id.to_string()).collect();
    let states: Vec<(&str, &str)> = if options.connected == Some(false) {
        vec![]
    } else {
        ids.iter().map(|id| (id.as_str(), "connected")).collect()
    };
    let mut state = state_with(&connections, &states, true);
    state.settings.stored =
        options.settings.and_then(|settings| settings.as_object().cloned()).unwrap_or_default().into_iter().collect();
    state.mcp = McpState { server: options.server.unwrap_or(McpServerState::Off), warned_ports: options.warned_ports };
    state
}

/// [`mcp_state`] with nothing but the settings given.
pub(crate) fn mcp_state_with_settings(settings: Json) -> AppState {
    mcp_state(StateOptions { settings: Some(settings), ..StateOptions::default() })
}

/// A context of a feature of this area, started by the user, at [`NOW`].
pub(crate) fn mcp_context(feature: &str, state: AppState) -> Context {
    app_context(feature, state)
}

/// [`mcp_context`] for a control at a place: `mcp_context_at("mcp.setup", state, Place::TopBar)`.
pub(crate) fn mcp_context_at(feature: &str, state: AppState, place: Place) -> Context {
    Context { place: Some(place), ..app_context(feature, state) }
}

/// The plan of an outcome that runs.
pub(crate) fn plan_of(outcome: Outcome) -> Plan {
    match outcome {
        Outcome::Run { plan } => *plan,
        other => panic!("Expected a plan, got {}", serde_json::to_string(&other).unwrap()),
    }
}

/// How a test answers a MongoDB request.
pub(crate) type MongoReplies<'a> = Box<dyn Fn(&MongoRequest) -> Option<Json> + 'a>;

/// How a test answers a Redis command, from its words as text and its database.
pub(crate) type RedisReplies<'a> = Box<dyn Fn(&[String], u32) -> Option<Json> + 'a>;

/// How a test answers an app action.
pub(crate) type AppReplies<'a> = Box<dyn Fn(&str, &Json) -> Option<Json> + 'a>;

/// How a test answers the requests to the engines and the app actions; `None` is no reply.
#[derive(Default)]
pub(crate) struct Replies<'a> {
    /// The replies of MongoDB.
    pub mongo: Option<MongoReplies<'a>>,
    /// The replies of Redis, from the words of the command as text and the database.
    pub redis: Option<RedisReplies<'a>>,
    /// The replies of the app actions.
    pub app: Option<AppReplies<'a>>,
}

impl<'a> Replies<'a> {
    /// Replies of MongoDB only.
    pub(crate) fn mongo(reply: impl Fn(&MongoRequest) -> Option<Json> + 'a) -> Self {
        Self { mongo: Some(Box::new(reply)), ..Self::default() }
    }

    /// Replies of Redis only.
    pub(crate) fn redis(reply: impl Fn(&[String], u32) -> Option<Json> + 'a) -> Self {
        Self { redis: Some(Box::new(reply)), ..Self::default() }
    }

    /// Replies of the app actions only.
    pub(crate) fn app(reply: impl Fn(&str, &Json) -> Option<Json> + 'a) -> Self {
        Self { app: Some(Box::new(reply)), ..Self::default() }
    }
}

/// An app action a call asked for.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct AppAsked {
    /// The action.
    pub action: String,
    /// Its arguments.
    pub args: Json,
}

/// What a call did: how it ended, and what it sent.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Driven {
    /// How it ended.
    pub end: ToolEnd,
    /// The requests sent.
    pub sent: Vec<ConnectionRequest>,
    /// The app actions asked for.
    pub apps: Vec<AppAsked>,
}

/// The words of a Redis request as text.
pub(crate) fn words_of(request: &RedisRequest) -> Vec<String> {
    request.command.iter().map(|word| String::from_utf8_lossy(word.as_slice()).into_owned()).collect()
}

/// The name of a MongoDB request: `runCommand:hello`, `find`, `aggregate`.
pub(crate) fn name_of(request: &MongoRequest) -> String {
    if request.method == "runCommand" {
        let first =
            request.arguments.first().and_then(Json::as_object).and_then(|command| command.keys().next().cloned());
        return format!("runCommand:{}", first.unwrap_or_default());
    }
    request.method.clone()
}

fn reply_to(request: &ConnectionRequest, replies: &Replies<'_>) -> Json {
    let (reply, name) = match &request.request {
        EngineRequest::Mongodb(asked) => {
            (replies.mongo.as_ref().and_then(|mongo| mongo(asked)), format!("no reply for {}", name_of(asked)))
        }
        EngineRequest::Redis(asked) => {
            (replies.redis.as_ref().and_then(|redis| redis(&words_of(asked), asked.database)), "no reply".to_owned())
        }
    };
    reply.unwrap_or_else(|| json!({ "kind": "error", "message": name }))
}

/// How a call is stepped: the step of a tool's group.
pub(crate) type StepOf = fn(&Context, &ToolCall) -> Result<ToolStep, Failure>;

/// Steps a call of a tool until it ends, answering each round.
pub(crate) fn drive(step: StepOf, tool: &str, args: Json, replies: &Replies<'_>, state: AppState) -> Driven {
    let arguments: ToolArguments = args.as_object().cloned().unwrap_or_default();
    let mut call = ToolCall { tool: tool.to_owned(), arguments, rounds: vec![] };
    let mut sent = vec![];
    let mut apps = vec![];
    let context = mcp_context(&format!("mcp.{tool}"), state);
    for _ in 0..70 {
        match step(&context, &call).unwrap_or_else(|failure| panic!("the tool failed: {}", failure.message)) {
            ToolStep::Answer { text } => return Driven { end: ToolEnd::Answer { text }, sent, apps },
            ToolStep::Fail { message } => return Driven { end: ToolEnd::Fail { message }, sent, apps },
            ToolStep::Send { requests } => {
                call.rounds.push(requests.iter().map(|each| reply_to(each, replies)).collect());
                sent.extend(requests);
            }
            ToolStep::App { action, args } => {
                let reply = replies
                    .app
                    .as_ref()
                    .and_then(|app| app(&action, &args))
                    .unwrap_or_else(|| json!({ "kind": "error", "message": format!("no reply for {action}") }));
                call.rounds.push(vec![reply]);
                apps.push(AppAsked { action, args });
            }
        }
    }
    panic!("The tool did not end");
}

/// The text of a call that answered, or a failure of the test with its message.
pub(crate) fn answer_of(driven: &Driven) -> String {
    match &driven.end {
        ToolEnd::Answer { text } => text.clone(),
        ToolEnd::Fail { message } => panic!("Expected an answer, got: {message}"),
    }
}

/// The sentence of a call that failed.
pub(crate) fn failure_of(driven: &Driven) -> String {
    match &driven.end {
        ToolEnd::Fail { message } => message.clone(),
        ToolEnd::Answer { text } => panic!("Expected a failure, got: {text}"),
    }
}

/// A failed reply, as the main process gives it for a request that failed.
pub(crate) fn failed(message: &str, code: Option<i64>) -> Json {
    match code {
        Some(code) => json!({ "kind": "error", "message": message, "code": code }),
        None => json!({ "kind": "error", "message": message }),
    }
}

/// `{ $numberLong: "…" }` of a number.
pub(crate) fn long(value: i64) -> Json {
    json!({ "$numberLong": value.to_string() })
}

/// `{ $date: { $numberLong } }` of a time.
pub(crate) fn date(milliseconds: i64) -> Json {
    json!({ "$date": { "$numberLong": milliseconds.to_string() } })
}

/// `{ $timestamp: { t, i } }`.
pub(crate) fn timestamp(seconds: i64, increment: i64) -> Json {
    json!({ "$timestamp": { "t": seconds, "i": increment } })
}

/// A `hello` of a replica set member (`primary`), a standalone server, or a mongos.
pub(crate) fn hello(kind: &str) -> Json {
    match kind {
        "mongos" => json!({ "isWritablePrimary": true, "msg": "isdbgrid", "ok": 1 }),
        "standalone" => json!({ "isWritablePrimary": true, "me": "host:27017", "ok": 1 }),
        _ => json!({
            "isWritablePrimary": true,
            "setName": "rs0",
            "hosts": ["host:27017"],
            "primary": "host:27017",
            "me": "host:27017",
            "ok": 1,
        }),
    }
}

/// A Redis string reply, as the engine gives it: bytes.
pub(crate) fn bytes(value: &str) -> Json {
    bytes_json(value.as_bytes())
}

/// The step of the tools ported so far, in place of `toolStep` of the area's index: the groups `mcp.data-tools`,
/// `mcp.debugging-tools`, `mcp.deployment-tools`, `mcp.performance-tools` and `mcp.redis-key-tools`, and
/// `redis_oplog_status` (whose group is not ported yet) as its group runs it.
pub(crate) fn ported_step(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    if call.tool == "redis_oplog_status" {
        return super::tool::program::step_of(super::tool::oplog_status::redis_oplog_status, context, call);
    }
    let groups = [
        super::debugging_tools::group(),
        super::deployment_tools::group(),
        super::performance_tools::group(),
        super::redis_key_tools::group(),
    ];
    for group in groups {
        if group.tools.iter().any(|tool| tool.name == call.tool) {
            return (group.step)(context, call);
        }
    }
    super::data_tools::step(context, call)
}
