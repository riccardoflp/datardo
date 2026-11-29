//! The messages of the MCP server carried out (`mcp.protocol`, `mcp.server`): each JSON-RPC message answered by the
//! pure `answer`, and each call of a known tool stepped round after round by `tool_step`, its requests sent to the
//! engines and its app actions answered, until it ends. Every request passes the read-only guard first (R5.6): a
//! request that would write is never sent, whatever arguments the client crafted. A Redis request waits 30 s at most
//! (`mcp.output-limits`); a change stream its `waitSeconds` and 30 s more, for `watch_changes` to say that it did not
//! open (`mcp.debugging-tools`); any other MongoDB one carries `maxTimeMS` and is given up a little after it. Each
//! call of a known tool is one line of the Log under the source **MCP** (`mcp.log`), never with the token. Ported
//! from `src/main/mcp/calls.ts`.

use datardo_features::mcp::log::McpLogEvent;
use datardo_features::mcp::output_limits::MAX_TIME_MS;
use datardo_features::mcp::protocol::{MessageAnswer, RpcResponse, ServerInfo, answer, call_answer};
use datardo_features::mcp::tool::read_only::{TOOL_ACTIONS, is_reading_request, not_sent_sentence};
use datardo_features::mcp::tool::watch::watch_wait_ms;
use datardo_features::mcp::types::{FailedReply, TimedOutReply, ToolArguments, ToolCall, ToolDefinition, ToolEnd};
use datardo_features::mcp::types::{ToolStep, is_timed_out};
use datardo_features::mcp::{server_instructions, tool_step, tools_offered};
use datardo_features::runner::error::without_secrets;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppActions, CancellationToken, Clock, Engines, StateHolder};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{Context, Platform, StartedBy};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::target::Target;
use datardo_shared::zone::LocalZone;
use std::sync::Arc;
use std::time::Duration;

/// How much longer than its `maxTimeMS` a MongoDB request is waited for before it is given up.
const MONGO_GRACE: Duration = Duration::from_secs(15);

/// What the calls need from the core: given by the MCP area, replaced in the tests.
#[derive(Clone)]
pub struct CallPorts {
    /// The app's state.
    pub state: Arc<dyn StateHolder>,
    /// The engines the requests of the tools are sent to.
    pub engines: Arc<dyn Engines>,
    /// The app actions a tool may ask (`MCP_ACTIONS`, `saved-query.list`); only those of the guard are asked.
    pub actions: Arc<dyn AppActions>,
    /// Datardo's version, as `initialize` gives it.
    pub version: String,
    /// The system Datardo runs on.
    pub platform: Platform,
    /// The system's local time zone.
    pub zone: LocalZone,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// How long a Redis request is waited for: 30 s, shorter in a test.
    pub redis_wait: Duration,
}

/// Writes a line of the Log under the source **MCP**.
pub type CallLog<'a> = &'a (dyn Fn(McpLogEvent) + Send + Sync);

fn failed(message: impl Into<String>) -> Json {
    to_json(&FailedReply { message: message.into(), code: None, code_name: None })
}

/// The reply a request or an app action that failed gets in place of its reply: its message without secrets, and the
/// server's code and code name when it gave them. Only a MongoDB server's own answer has a code name: it tells it from
/// a network failure.
fn failed_reply(thrown: &Thrown) -> Json {
    let error = thrown.to_json();
    to_json(&FailedReply {
        message: without_secrets(&thrown.text()),
        code: error.get("code").filter(|code| code.is_number() || code.is_string()).cloned(),
        code_name: error.get("codeName").and_then(Json::as_str).map(str::to_owned),
    })
}

/// The reply of one request, or why it has none: refused by the guard, failed, or not answered in time.
async fn send_one(ports: &CallPorts, request: &ConnectionRequest) -> Json {
    if !is_reading_request(request) {
        return failed(not_sent_sentence(request));
    }
    // A Redis request and a change stream are given up by their tool, which says so (`mcp.output-limits`,
    // `mcp.debugging-tools`); any other MongoDB request carries `maxTimeMS` and is given up a little after it.
    let (wait, said_by_the_tool) = match &request.request {
        EngineRequest::Redis(_) => (ports.redis_wait, true),
        EngineRequest::Mongodb(mongo) => match watch_wait_ms(mongo) {
            Some(wait) => (Duration::from_millis(wait), true),
            None => (Duration::from_millis(MAX_TIME_MS) + MONGO_GRACE, false),
        },
    };
    let cancel = CancellationToken::new();
    let reply = match tokio::time::timeout(wait, ports.engines.send(request, &cancel)).await {
        Ok(Ok(reply)) => reply.to_json(),
        Ok(Err(thrown)) => failed_reply(&thrown),
        Err(_) => {
            cancel.cancel();
            to_json(&TimedOutReply {})
        }
    };
    if is_timed_out(&reply) && !said_by_the_tool { failed("MongoDB did not answer in time.") } else { reply }
}

/// The reply of an app action a tool asked: only those of the guard are carried out, and each is cancelled once it has
/// run as long as a MongoDB request may.
async fn app_reply(ports: &CallPorts, action: &str, args: Json) -> Json {
    if !TOOL_ACTIONS.contains(&action) {
        return failed(format!("Datardo's MCP server does not answer {action}."));
    }
    let Some(run) = ports.actions.get(action) else {
        return failed(format!("No action {action}."));
    };
    let cancel = CancellationToken::new();
    let late = cancel.clone();
    let timer = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(MAX_TIME_MS) + MONGO_GRACE).await;
        late.cancel();
    });
    let done = run(args, cancel, None).await;
    timer.abort();
    done.unwrap_or_else(|thrown| failed_reply(&thrown))
}

/// The feature a tool's context names: the card of its group, `mcp.data-tools`.
fn group_feature(tool: &ToolDefinition) -> FeatureId {
    FeatureId::from(to_json(&tool.group).as_str().unwrap_or_default())
}

/// Runs a call of a tool to its end. The context is taken once, at the start, so that every round of the call reads
/// the same state, as the pure tool expects; a tool that fails otherwise than with its own sentence ends with its
/// message, masked.
pub async fn run_tool(ports: &CallPorts, tool: &ToolDefinition, arguments: &ToolArguments) -> ToolEnd {
    let context = Context {
        feature: group_feature(tool),
        now: ports.clock.now(),
        platform: ports.platform,
        started_by: StartedBy::Mcp,
        place: None,
        target: Target::App,
        state: ports.state.get(),
        zone: ports.zone,
    };
    let mut call = ToolCall { tool: tool.name.clone(), arguments: arguments.clone(), rounds: Vec::new() };
    loop {
        match tool_step(&context, &call) {
            Ok(ToolStep::Answer { text }) => return ToolEnd::Answer { text },
            Ok(ToolStep::Fail { message }) => return ToolEnd::Fail { message },
            Ok(ToolStep::Send { requests }) => {
                let replies = requests.iter().map(|request| send_one(ports, request));
                call.rounds.push(futures_util::future::join_all(replies).await);
            }
            Ok(ToolStep::App { action, args }) => call.rounds.push(vec![app_reply(ports, &action, args).await]),
            Err(failure) => {
                return ToolEnd::Fail {
                    message: format!("{} failed: {}", tool.name, without_secrets(&failure.message)),
                };
            }
        }
    }
}

/// The answer to one message, once its tool, if any, has ended; `None` for a notification.
pub async fn answer_message(ports: &CallPorts, log: CallLog<'_>, message: &Json) -> Option<RpcResponse> {
    let state = ports.state.get();
    let info = ServerInfo { version: ports.version.clone(), instructions: server_instructions() };
    match answer(message, &tools_offered(&state.settings), &info) {
        MessageAnswer::None => None,
        MessageAnswer::Response { response, log: line } => {
            if let Some(line) = line {
                log(line);
            }
            Some(response)
        }
        MessageAnswer::Call(call) => {
            let end = run_tool(ports, &call.tool, &call.arguments).await;
            let done = call_answer(&call, &end);
            log(done.log);
            Some(done.response)
        }
    }
}

#[cfg(test)]
mod tests {
    //! The calls of the MCP server carried out in the core, with engines that a test answers: a Redis server that does
    //! not answer, an error that carries a password, the Log line of each call, and the read-only guard in front of
    //! every request. Ported from `test/unit/mcp/calls.test.ts`.

    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use datardo_features::mcp::built_tools;
    use datardo_runner::ports::{EngineReply, MemoryState, PortFuture};
    use datardo_shared::engine_request::RedisReply;
    use datardo_shared::json::Bytes;
    use datardo_shared::state::initial_state;
    use serde_json::json;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// How a test answers a request: `None` never answers.
    type Reply = Box<dyn Fn(&ConnectionRequest) -> Option<Result<EngineReply, Thrown>> + Send + Sync>;

    struct FakeEngines {
        sent: Mutex<Vec<ConnectionRequest>>,
        reply: Reply,
    }

    impl Engines for FakeEngines {
        fn send<'a>(
            &'a self,
            request: &'a ConnectionRequest,
            _cancel: &'a CancellationToken,
        ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
            self.sent.lock().unwrap().push(request.clone());
            match (self.reply)(request) {
                Some(reply) => Box::pin(async move { reply }),
                None => Box::pin(std::future::pending()),
            }
        }
    }

    struct NoActions;

    impl AppActions for NoActions {
        fn get(&self, _name: &str) -> Option<datardo_runner::ports::AppAction> {
            None
        }
    }

    struct FixedClock;

    impl Clock for FixedClock {
        fn now(&self) -> f64 {
            1_763_400_000_000.0
        }
    }

    fn connection(id: &str, name: &str, engine: &str) -> Json {
        json!({ "id": id, "name": name, "engine": engine, "hosts": "db1:27017", "readOnly": false,
            "keepsUndo": true, "address": "mongodb://ada@db1:27017/app",
            "secrets": { "connectionString": true, "password": false, "secretOptions": [], "keyPassword": false,
                "sshPassword": false, "passphrase": false } })
    }

    /// Local (MongoDB) and Cache local (Redis), both connected, with the settings given.
    fn mcp_state(settings: &Json) -> datardo_shared::state::AppState {
        let mut state = initial_state();
        state.connections = serde_json::from_value(json!({
            "loaded": true,
            "saved": [connection("c-local", "Local", "mongodb"), connection("c-cache", "Cache local", "redis")],
            "live": { "c-local": { "state": "connected" }, "c-cache": { "state": "connected" } },
            "keychain": true,
            "readOnlyFile": false,
        }))
        .unwrap();
        state.settings.stored = settings.as_object().cloned().unwrap_or_default().into_iter().collect();
        state
    }

    fn ports_with(reply: Reply, settings: &Json) -> (CallPorts, Arc<FakeEngines>) {
        let engines = Arc::new(FakeEngines { sent: Mutex::new(Vec::new()), reply });
        let ports = CallPorts {
            state: Arc::new(MemoryState::new(mcp_state(settings))),
            engines: Arc::clone(&engines) as _,
            actions: Arc::new(NoActions),
            version: "0.1.0".to_owned(),
            platform: Platform::Windows,
            zone: LocalZone::UTC,
            clock: Arc::new(FixedClock),
            redis_wait: Duration::from_millis(20),
        };
        (ports, engines)
    }

    fn tool_named(name: &str) -> ToolDefinition {
        built_tools().into_iter().find(|each| each.name == name).unwrap()
    }

    fn arguments(value: &Json) -> ToolArguments {
        value.as_object().cloned().unwrap()
    }

    fn call(name: &str, args: &Json) -> Json {
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } })
    }

    fn scan_reply() -> Option<Result<EngineReply, Thrown>> {
        let reply = RedisReply::Array(vec![RedisReply::Bytes(Bytes::from_text("0")), RedisReply::Array(vec![])]);
        Some(Ok(EngineReply::Redis(reply)))
    }

    fn empty_scan() -> Reply {
        Box::new(|_| scan_reply())
    }

    fn empty_cursor() -> Reply {
        Box::new(|_| Some(Ok(EngineReply::Mongo(json!({ "cursor": { "firstBatch": [], "id": 0 } })))))
    }

    fn no_log(_: McpLogEvent) {}

    mod mcp_output_limits {
        use super::*;

        #[tokio::test]
        async fn a_redis_server_that_does_not_answer_makes_the_tool_fail_and_the_next_call_works_again() {
            let answering = Arc::new(AtomicBool::new(false));
            let now = Arc::clone(&answering);
            let (ports, _) =
                ports_with(Box::new(move |_| now.load(Ordering::SeqCst).then(scan_reply).flatten()), &json!({}));
            let tool = tool_named("redis_scan_keys");
            let args = arguments(&json!({ "connection": "Cache local" }));
            let silent = run_tool(&ports, &tool, &args).await;
            assert_eq!(silent, ToolEnd::Fail { message: "Cache local did not answer within 30 s.".to_owned() });
            answering.store(true, Ordering::SeqCst);
            let next = run_tool(&ports, &tool, &args).await;
            assert!(matches!(next, ToolEnd::Answer { .. }), "{next:?}");
        }

        #[tokio::test]
        async fn every_mongodb_request_a_tool_sends_carries_max_time_ms() {
            let (ports, engines) = ports_with(empty_cursor(), &json!({}));
            let args = arguments(&json!({ "connection": "Local", "database": "shop", "collection": "orders" }));
            run_tool(&ports, &tool_named("find_documents"), &args).await;
            let sent = engines.sent.lock().unwrap().clone();
            let limits: Vec<Option<u64>> = sent
                .iter()
                .filter_map(|each| match &each.request {
                    EngineRequest::Mongodb(request) => Some(request.time_limit_ms),
                    EngineRequest::Redis(_) => None,
                })
                .collect();
            assert!(!limits.is_empty());
            assert!(limits.iter().all(|limit| *limit == Some(30_000)), "{limits:?}");
        }

        #[tokio::test(start_paused = true)]
        async fn gives_up_a_mongodb_request_only_after_its_max_time_ms_and_a_grace() {
            let (ports, _) = ports_with(Box::new(|_| None), &json!({}));
            let started = tokio::time::Instant::now();
            let args = arguments(&json!({ "connection": "Local" }));
            let end = run_tool(&ports, &tool_named("list_databases"), &args).await;
            assert_eq!(started.elapsed(), Duration::from_secs(45));
            let ToolEnd::Fail { message } = end else { panic!("{end:?}") };
            assert!(message.contains("MongoDB did not answer in time."), "{message}");
        }
    }

    mod mcp_debugging_tools {
        use super::*;

        /// A replica set whose change streams never open: every other request is answered.
        fn stream_never_opens() -> Reply {
            Box::new(|request| {
                let EngineRequest::Mongodb(mongo) = &request.request else { return None };
                let command = mongo.arguments.first().and_then(Json::as_object);
                let asks = |name: &str| command.is_some_and(|command| command.contains_key(name));
                let reply = match mongo.method.as_str() {
                    "watch" => return None,
                    "listCollections" => json!([{ "name": "orders", "type": "collection", "options": {} }]),
                    _ if asks("hello") => json!({ "setName": "rs0", "isWritablePrimary": true, "ok": 1 }),
                    _ if asks("buildInfo") => json!({ "version": "8.0.4", "ok": 1 }),
                    _ => json!({ "ok": 1 }),
                };
                Some(Ok(EngineReply::Mongo(reply)))
            })
        }

        #[tokio::test(start_paused = true)]
        async fn gives_up_a_change_stream_that_does_not_open_after_its_wait_and_30_seconds_more_saying_so() {
            let (ports, _) = ports_with(stream_never_opens(), &json!({}));
            let started = tokio::time::Instant::now();
            let args = arguments(&json!({ "connection": "Local", "database": "shop", "collection": "orders" }));
            let end = run_tool(&ports, &tool_named("watch_changes"), &args).await;
            assert_eq!(started.elapsed(), Duration::from_secs(40));
            assert_eq!(
                end,
                ToolEnd::Fail { message: "Local did not open the change stream within 40 seconds.".to_owned() }
            );
            let started = tokio::time::Instant::now();
            let args =
                arguments(&json!({ "connection": "Local", "database": "shop", "waitSeconds": 0, "since": "2h" }));
            let end = run_tool(&ports, &tool_named("watch_changes"), &args).await;
            assert_eq!(started.elapsed(), Duration::from_secs(30));
            assert_eq!(
                end,
                ToolEnd::Fail {
                    message: "Local did not open the change stream within 30 seconds: there may be too much of the oplog to read from `since`, give a later time.".to_owned()
                }
            );
        }
    }

    mod mcp_server {
        use super::*;

        #[tokio::test]
        async fn every_request_a_tool_sends_passes_the_read_only_guard() {
            let (ports, engines) = ports_with(empty_cursor(), &json!({}));
            let args = arguments(&json!({ "connection": "Local", "database": "shop", "collection": "orders",
                "pipeline": "[]" }));
            for tool in built_tools().iter().filter(|each| !each.name.starts_with("redis_")) {
                run_tool(&ports, tool, &args).await;
            }
            let sent = engines.sent.lock().unwrap().clone();
            assert!(!sent.is_empty());
            assert!(sent.iter().all(is_reading_request));
        }

        #[tokio::test]
        async fn never_answers_with_the_password_an_error_of_the_driver_carried() {
            let leaky = "connect failed for mongodb://ada:s3cret-unit@db1:27017/?authSource=admin";
            let (ports, _) = ports_with(Box::new(move |_| Some(Err(Thrown::message(leaky)))), &json!({}));
            let message = call("list_databases", &json!({ "connection": "Local" }));
            let text = serde_json::to_string(&answer_message(&ports, &no_log, &message).await).unwrap();
            assert!(text.contains("isError"), "{text}");
            assert!(!text.contains("s3cret-unit"), "{text}");
        }

        #[tokio::test]
        async fn a_tool_that_is_not_offered_is_an_unknown_tool_and_nothing_is_sent() {
            let (ports, engines) = ports_with(empty_scan(), &json!({ "datardo.mcp.readData": false }));
            let message = call("find_documents", &json!({ "connection": "Local" }));
            let answer = to_json(&answer_message(&ports, &no_log, &message).await);
            assert_eq!(answer["error"], json!({ "code": -32602, "message": "Unknown tool: find_documents" }));
            assert!(engines.sent.lock().unwrap().is_empty());
        }

        #[tokio::test]
        async fn refuses_an_app_action_that_is_not_one_of_the_tools() {
            let (ports, _) = ports_with(empty_scan(), &json!({}));
            let reply = app_reply(&ports, "document.delete", json!({})).await;
            assert_eq!(
                reply,
                json!({ "kind": "error", "message": "Datardo's MCP server does not answer document.delete." })
            );
        }
    }

    mod mcp_protocol {
        use super::*;

        #[tokio::test]
        async fn a_tool_that_fails_quoting_connection_strings_shows_them_without_user_and_password() {
            let leaky = "can't reach redis://:p@ss@cache:6379 nor mongodb://ada:pa/ss@db1/app";
            let (ports, _) = ports_with(Box::new(move |_| Some(Err(Thrown::message(leaky)))), &json!({}));
            let logged = Mutex::new(Vec::new());
            let log = |event: McpLogEvent| logged.lock().unwrap().push(to_json(&event));
            let message = call("list_databases", &json!({ "connection": "Local" }));
            let answer = to_json(&answer_message(&ports, &log, &message).await);
            let text = answer["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned();
            assert_eq!(answer["result"]["isError"], json!(true), "{answer}");
            assert!(text.contains("redis://…@cache:6379") && text.contains("mongodb://…@db1/app"), "{text}");
            let lines = serde_json::to_string(&*logged.lock().unwrap()).unwrap();
            assert!(lines.contains("redis://…@cache:6379") && lines.contains("mongodb://…@db1/app"), "{lines}");
            for secret in ["ada", "p@ss", "pa/ss"] {
                assert!(!text.contains(secret), "{text}");
                assert!(!lines.contains(secret), "{lines}");
            }
        }
    }

    mod mcp_log {
        use super::*;

        #[tokio::test]
        async fn writes_one_line_for_each_call_of_a_known_tool_with_how_it_ended() {
            let (ports, _) = ports_with(empty_scan(), &json!({}));
            let logged = Mutex::new(Vec::new());
            let log = |event: McpLogEvent| logged.lock().unwrap().push(to_json(&event));
            let message = call("redis_scan_keys", &json!({ "connection": "Cache local" }));
            answer_message(&ports, &log, &message).await;
            let lines = logged.lock().unwrap().clone();
            assert_eq!(lines.len(), 1);
            assert_eq!((&lines[0]["kind"], &lines[0]["tool"]), (&json!("call"), &json!("redis_scan_keys")));
            assert_eq!(lines[0]["outcome"], json!({ "kind": "ok" }));
            let notification = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
            assert_eq!(answer_message(&ports, &log, &notification).await, None);
            assert_eq!(logged.lock().unwrap().len(), 1);
        }
    }
}
