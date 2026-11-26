//! Ported from `src/features/mcp/server.ts`
//! Feature: mcp.server
//!
//! While `datardo.mcp.enabled` is on, Datardo answers the Model Context Protocol on `127.0.0.1`, on the port of
//! `datardo.mcp.port`. The plan is one app step, `start the MCP server on http://127.0.0.1:37018/mcp` or `stop the
//! MCP server`; the HTTP server itself is the application's. What it decides is here and pure: the checks of each
//! request, in their order, the HTTP answer of a body, and the warning of a port another program uses.
//!
//! No MCP SDK is used: the protocol is JSON-RPC 2.0 over plain HTTP POST (the Streamable HTTP transport without
//! server-sent events or sessions), answered by `mcp.protocol`.

use super::access_token::same_token;
use super::output_limits::MAX_BATCH;
use super::protocol::{RPC_ERRORS, parse_error_response};
use super::read_data::mcp_settings;
use super::text;
use super::tool::server_state::{mcp_state_of, url_of};
use super::types::MCP_PATH;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, Level, NO_DANGER, NotificationAction, OperationFeature, Outcome, Plan,
    Step, Undo, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppState;
use datardo_shared::target::Target;
use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::json;

/// The only address the server listens on.
pub const LISTEN_HOST: &str = "127.0.0.1";

/// How long the server waits before it tries a port again, while it is on and could not start.
pub const RETRY_MS: u64 = 3000;

/// The largest body read: 1 MB.
pub const MOST_BODY_BYTES: u64 = 1024 * 1024;

/// The app action that starts (or starts again) the server on a port: `{ port }`.
pub const START_ACTION: &str = "mcp.start";

/// The app action that stops the server, letting the calls in progress finish.
pub const STOP_ACTION: &str = "mcp.stop";

/// Feature: mcp.server — start the server on the port of the settings, or stop it.
///
/// # Errors
/// None: it always plans.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let settings = mcp_settings(&context.state.settings);
    let url = url_of(&context.state);
    let step = if settings.enabled {
        AppStep {
            text: text::server::start_title(&url),
            on_failure: None,
            group: None,
            action: START_ACTION.to_owned(),
            args: json!({ "port": settings.port }),
        }
    } else {
        AppStep {
            text: text::server::STOP_TITLE.to_owned(),
            on_failure: None,
            group: None,
            action: STOP_ACTION.to_owned(),
            args: json!({}),
        }
    };
    Ok(run(Plan {
        title: step.text.clone(),
        steps: vec![Step::App(step)],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::server::NOTHING_TO_UNDO.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// Feature: mcp.server.
pub const SERVER: OperationFeature = OperationFeature { id: "mcp.server", plan };

/// What the checks read of a request: its method, path and headers, and its announced length.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct HttpHead {
    /// The method: `POST`.
    pub method: String,
    /// The path without its query: `/mcp`.
    pub path: String,
    /// The header `Host`.
    pub host: Option<String>,
    /// The header `Origin`.
    pub origin: Option<String>,
    /// The header `Authorization`.
    pub authorization: Option<String>,
    /// `Content-Length`, when given; the application also stops reading past [`MOST_BODY_BYTES`].
    pub length: Option<u64>,
}

/// An HTTP answer: its status, its headers in their order, and its body as JSON (none for 202). It serializes as
/// TypeScript's `HttpAnswer`, the headers as an object.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct HttpAnswer {
    /// The status.
    pub status: u16,
    /// The headers, by their names.
    #[serde(serialize_with = "headers_object")]
    pub headers: Vec<(String, String)>,
    /// The body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Json>,
}

impl HttpAnswer {
    /// The value of a header, by its name as written.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(each, _)| each == name).map(|(_, value)| value.as_str())
    }
}

fn headers_object<S: Serializer>(headers: &[(String, String)], serializer: S) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(headers.len()))?;
    for (name, value) in headers {
        map.serialize_entry(name, value)?;
    }
    map.end()
}

fn header(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

/// `Connection: close`, then `Content-Type: application/json`.
fn json_headers() -> Vec<(String, String)> {
    vec![header("Connection", "close"), header("Content-Type", "application/json")]
}

fn refusal(status: u16, error: &str, more: &[(&str, &str)]) -> HttpAnswer {
    let mut headers = json_headers();
    headers.extend(more.iter().map(|(name, value)| header(name, value)));
    HttpAnswer { status, headers, body: Some(json!({ "error": error })) }
}

/// Whether an origin is local: what `/^https?:\/\/(?:127\.0\.0\.1|localhost)(?::\d+)?$/u` matches.
fn is_local_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")) else {
        return false;
    };
    let Some(port) = rest.strip_prefix("127.0.0.1").or_else(|| rest.strip_prefix("localhost")) else {
        return false;
    };
    port.is_empty()
        || port.strip_prefix(':').is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// The token of `Authorization: Bearer <token>`: what `/^Bearer (.+)$/u` captures, `.` matching any character but a
/// line terminator.
fn bearer_token(authorization: &str) -> Option<&str> {
    authorization
        .strip_prefix("Bearer ")
        .filter(|token| !token.is_empty() && !token.contains(['\n', '\r', '\u{2028}', '\u{2029}']))
}

/// The refusal of a request, or `None` when it may reach the protocol. In this order: a `Host` other than
/// `127.0.0.1:<port>` or `localhost:<port>` (403), an `Origin` that is not local (403), a path other than `/mcp` (404),
/// a missing or wrong token (401, compared in constant time), a method other than POST (405), a body over 1 MB (413).
#[must_use]
pub fn check_request(head: &HttpHead, port: u32, token: &str) -> Option<HttpAnswer> {
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !head.host.as_ref().is_some_and(|host| hosts.contains(&host.to_lowercase())) {
        return Some(refusal(403, "Forbidden host", &[]));
    }
    if head.origin.as_ref().is_some_and(|origin| !is_local_origin(&origin.to_lowercase())) {
        return Some(refusal(403, "Forbidden origin", &[]));
    }
    if head.path != MCP_PATH {
        return Some(refusal(404, "Not found", &[]));
    }
    let given = bearer_token(head.authorization.as_deref().unwrap_or(""));
    if !given.is_some_and(|given| same_token(given, token)) {
        return Some(refusal(401, "Unauthorized", &[("WWW-Authenticate", "Bearer")]));
    }
    if head.method.to_uppercase() != "POST" {
        return Some(refusal(405, "Method not allowed", &[("Allow", "POST")]));
    }
    if head.length.is_some_and(|length| length > MOST_BODY_BYTES) {
        return Some(refusal(413, "Request too large", &[]));
    }
    None
}

/// The answer to a body larger than 1 MB, once the application has read that much of it.
#[must_use]
pub fn too_large_answer() -> HttpAnswer {
    refusal(413, "Request too large", &[])
}

/// The answer to a body that is not JSON: 400 with the JSON-RPC error -32700.
#[must_use]
pub fn parse_error_answer() -> HttpAnswer {
    HttpAnswer { status: 400, headers: json_headers(), body: Some(to_json(&parse_error_response())) }
}

/// The answer to a JSON-RPC batch of more than [`MAX_BATCH`] messages, each of which could run a command for 30 s:
/// 400 with the JSON-RPC error -32600 and `id: null`, and none of its messages runs.
#[must_use]
pub fn too_many_answer() -> HttpAnswer {
    HttpAnswer {
        status: 400,
        headers: json_headers(),
        body: Some(json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": {
                "code": RPC_ERRORS.invalid_request,
                "message": format!("Too many requests in one batch: at most {MAX_BATCH}"),
            },
        })),
    }
}

/// The refusal of a body read as JSON before any of its messages runs: a batch of more than 20 messages.
#[must_use]
pub fn batch_refusal(parsed: &Json) -> Option<HttpAnswer> {
    parsed.as_array().is_some_and(|messages| messages.len() > MAX_BATCH).then(too_many_answer)
}

/// The answer that carries what `mcp.protocol` answered: 200 with it, or 202 with no body for notifications only.
#[must_use]
pub fn body_answer(body: Option<Json>) -> HttpAnswer {
    match body {
        None => HttpAnswer { status: 202, headers: vec![header("Connection", "close")], body: None },
        Some(body) => HttpAnswer { status: 200, headers: json_headers(), body: Some(body) },
    }
}

/// Why a port cannot be used: `Port 37018 is used by another program.` for `EADDRINUSE`, else the system's message.
#[must_use]
pub fn listen_problem(port: u32, code: Option<&str>, message: &str) -> String {
    if code == Some("EADDRINUSE") { text::server::taken(port) } else { message.to_owned() }
}

/// What follows a start that failed: the warning *Datardo's MCP server is not running. Port 37018 is used by another
/// program.* with **Change port**, once per port until Datardo quits (`warnedPorts`); nothing for a port already
/// warned of, or while the server tries the port again.
#[must_use]
pub fn not_started_after(state: &AppState, port: u32, why: &str) -> Vec<After> {
    if mcp_state_of(state).warned_ports.iter().any(|each| u32::from(*each) == port) {
        return vec![];
    }
    vec![After::Notify {
        level: Level::Warning,
        text: text::server::warning(why),
        actions: Some(vec![NotificationAction {
            label: text::server::CHANGE_PORT.to_owned(),
            element: Some("mcp.change-port@notification".to_owned()),
            feature: FeatureId::from("mcp.change-port"),
            target: Target::App,
            args: None,
        }]),
        details: None,
        element: None,
    }]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_server {
        use super::super::*;
        use crate::mcp::testing::{StateOptions, mcp_context, mcp_state, plan_of};

        const TOKEN: &str = "right-token";

        fn good() -> HttpHead {
            HttpHead {
                method: "POST".to_owned(),
                path: "/mcp".to_owned(),
                host: Some("127.0.0.1:37018".to_owned()),
                origin: None,
                authorization: Some(format!("Bearer {TOKEN}")),
                length: Some(100),
            }
        }

        /// A request like the good one, changed by `change`.
        fn check(change: impl FnOnce(&mut HttpHead)) -> Option<Json> {
            let mut head = good();
            change(&mut head);
            check_request(&head, 37018, TOKEN).map(|answer| to_json(&answer))
        }

        fn settings(settings: Json) -> AppState {
            mcp_state(StateOptions { settings: Some(settings), ..StateOptions::default() })
        }

        fn some(text: &str) -> Option<String> {
            Some(text.to_owned())
        }

        #[test]
        fn plans_to_start_on_127_0_0_1_at_the_port_of_the_settings_while_enabled_and_to_stop_otherwise() {
            let on = plan_of(
                plan(&mcp_context("mcp.server", settings(json!({ "datardo.mcp.enabled": true }))), &Answers::new())
                    .unwrap(),
            );
            assert_eq!(
                to_json(&on.steps),
                json!([{
                    "kind": "app",
                    "action": "mcp.start",
                    "args": { "port": 37018 },
                    "text": "start the MCP server on http://127.0.0.1:37018/mcp",
                }])
            );
            let moved = plan_of(
                plan(
                    &mcp_context(
                        "mcp.server",
                        settings(json!({ "datardo.mcp.enabled": true, "datardo.mcp.port": 37019 })),
                    ),
                    &Answers::new(),
                )
                .unwrap(),
            );
            assert_eq!(moved.title, "start the MCP server on http://127.0.0.1:37019/mcp");
            let off =
                plan_of(plan(&mcp_context("mcp.server", mcp_state(StateOptions::default())), &Answers::new()).unwrap());
            assert_eq!(
                to_json(&off.steps),
                json!([{ "kind": "app", "action": "mcp.stop", "args": {}, "text": "stop the MCP server" }])
            );
            assert_eq!(LISTEN_HOST, "127.0.0.1");
        }

        #[test]
        fn lets_a_local_post_mcp_with_the_token_through() {
            assert_eq!(check(|_| {}), None);
            assert_eq!(
                check(|head| {
                    head.host = some("localhost:37018");
                    head.origin = some("http://localhost:5173");
                }),
                None
            );
            assert_eq!(check(|head| head.origin = some("https://127.0.0.1")), None);
        }

        #[test]
        fn refuses_in_order_host_origin_path_token_method_size() {
            let refused = |answer: Option<Json>, status: u16, error: &str| {
                let answer = answer.unwrap();
                assert_eq!(answer["status"], json!(status));
                assert_eq!(answer["body"], json!({ "error": error }));
                answer
            };
            refused(
                check(|head| {
                    head.host = some("evil.example:37018");
                    head.path = "/x".to_owned();
                    head.authorization = None;
                }),
                403,
                "Forbidden host",
            );
            refused(check(|head| head.host = some("127.0.0.1:37017")), 403, "Forbidden host");
            refused(
                check(|head| {
                    head.origin = some("https://evil.example");
                    head.path = "/x".to_owned();
                }),
                403,
                "Forbidden origin",
            );
            refused(
                check(|head| {
                    head.path = "/mcp/release".to_owned();
                    head.authorization = None;
                }),
                404,
                "Not found",
            );
            let unauthorized = refused(
                check(|head| {
                    head.authorization = some("Bearer wrong");
                    head.method = "GET".to_owned();
                }),
                401,
                "Unauthorized",
            );
            assert_eq!(unauthorized["headers"]["WWW-Authenticate"], json!("Bearer"));
            assert_eq!(check(|head| head.authorization = None).unwrap()["status"], json!(401));
            assert_eq!(
                check(|head| head.authorization = Some(format!("Basic {TOKEN}"))).unwrap()["status"],
                json!(401)
            );
            let method = refused(
                check(|head| {
                    head.method = "GET".to_owned();
                    head.length = Some(MOST_BODY_BYTES + 1);
                }),
                405,
                "Method not allowed",
            );
            assert_eq!(method["headers"]["Allow"], json!("POST"));
            refused(check(|head| head.length = Some(MOST_BODY_BYTES + 1)), 413, "Request too large");
            assert_eq!(too_large_answer().status, 413);
        }

        #[test]
        fn answers_plain_json_each_answer_with_connection_close_and_202_with_no_body_for_notifications() {
            assert_eq!(
                to_json(&body_answer(Some(json!({ "jsonrpc": "2.0", "id": 1, "result": {} })))),
                json!({
                    "status": 200,
                    "headers": { "Connection": "close", "Content-Type": "application/json" },
                    "body": { "jsonrpc": "2.0", "id": 1, "result": {} },
                })
            );
            assert_eq!(to_json(&body_answer(None)), json!({ "status": 202, "headers": { "Connection": "close" } }));
            let parse = to_json(&parse_error_answer());
            assert_eq!(parse["status"], json!(400));
            assert_eq!(parse["headers"]["Connection"], json!("close"));
            assert_eq!(parse["body"]["error"], json!({ "code": -32700, "message": "Parse error" }));
            assert_eq!(check(|head| head.host = some("x")).unwrap()["headers"]["Connection"], json!("close"));
        }

        #[test]
        fn says_a_port_used_by_another_program_and_any_other_error_with_its_own_message() {
            assert_eq!(
                listen_problem(37018, Some("EADDRINUSE"), "listen EADDRINUSE"),
                "Port 37018 is used by another program."
            );
            assert_eq!(
                listen_problem(37018, Some("EACCES"), "listen EACCES: permission denied"),
                "listen EACCES: permission denied"
            );
        }

        #[test]
        fn warns_once_per_port_with_change_port() {
            let why = "Port 37018 is used by another program.";
            assert_eq!(
                to_json(&not_started_after(&mcp_state(StateOptions::default()), 37018, why)),
                json!([{
                    "kind": "notify",
                    "level": "warning",
                    "text": "Datardo's MCP server is not running. Port 37018 is used by another program.",
                    "actions": [{
                        "label": "Change port",
                        "element": "mcp.change-port@notification",
                        "feature": "mcp.change-port",
                        "target": { "kind": "app" },
                    }],
                }])
            );
            let warned = mcp_state(StateOptions { warned_ports: vec![37018], ..StateOptions::default() });
            assert!(not_started_after(&warned, 37018, why).is_empty());
            assert_eq!(not_started_after(&warned, 37019, "Port 37019 is used by another program.").len(), 1);
            assert_eq!(RETRY_MS, 3000);
        }

        #[test]
        fn refuses_a_batch_of_more_than_20_messages_with_400_before_any_of_them_runs() {
            let message = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });
            let batch = |length: usize| Json::Array(vec![message.clone(); length]);
            assert_eq!(batch_refusal(&batch(21)), Some(too_many_answer()));
            let too_many = to_json(&too_many_answer());
            assert_eq!(too_many["status"], json!(400));
            assert_eq!(
                too_many["body"],
                json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32600, "message": "Too many requests in one batch: at most 20" },
                })
            );
            assert_eq!(too_many_answer().header("Connection"), Some("close"));
            assert_eq!(batch_refusal(&batch(20)), None);
            assert_eq!(batch_refusal(&message), None);
        }
    }
}
