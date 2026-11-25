//! Ported from `src/features/mcp/protocol.ts`
//! Feature: mcp.protocol — the JSON-RPC 2.0 messages of the Model Context Protocol the server understands
//! (`initialize`, `ping`, `tools/list`, `tools/call`), answered as plain JSON, and how a tool's success or failure
//! reaches the model: a failure is a result with `isError: true` and a sentence the model can act on, never a protocol
//! error. A tool is carried out by the application between [`answer`], which finds it and checks its arguments, and
//! [`call_answer`], which turns its end into the result.

use super::log::{CallOutcome, McpLogEvent};
use super::types::{ToolArguments, ToolDefinition, ToolEnd};
use datardo_shared::json::{Json, JsonObject, serialize_js_number, to_json};
use datardo_shared::text_units::{js_number_text, js_trim};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The versions of the protocol answered as asked; any other gets the first.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// The errors of JSON-RPC the server gives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RpcErrors {
    /// The body is not JSON.
    pub parse: i64,
    /// The message is not a request.
    pub invalid_request: i64,
    /// The method is unknown.
    pub method_not_found: i64,
    /// The parameters are wrong.
    pub invalid_params: i64,
}

/// The errors of JSON-RPC the server gives.
pub const RPC_ERRORS: RpcErrors =
    RpcErrors { parse: -32700, invalid_request: -32600, method_not_found: -32601, invalid_params: -32602 };

/// The id of a request: a string, a number, or `null` when it could not be read.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RpcId {
    /// A string.
    Text(String),
    /// A number, written as JavaScript writes it.
    Number(#[serde(serialize_with = "serialize_js_number")] f64),
    /// `null`.
    Null,
}

/// The error of a JSON-RPC answer.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RpcError {
    /// Its code, one of [`RPC_ERRORS`].
    pub code: i64,
    /// Its message.
    pub message: String,
}

/// What a JSON-RPC answer carries: a result or an error.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RpcOutcome {
    /// A result.
    Result {
        /// The result.
        result: Json,
    },
    /// An error.
    Error {
        /// The error.
        error: RpcError,
    },
}

/// An answer of JSON-RPC 2.0.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RpcResponse {
    /// Always `2.0`.
    pub jsonrpc: String,
    /// The id of the request.
    pub id: RpcId,
    /// Its result or its error.
    #[serde(flatten)]
    pub outcome: RpcOutcome,
}

/// What the server says of itself in `initialize`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ServerInfo {
    /// Datardo's version.
    pub version: String,
    /// The instructions to the AI.
    pub instructions: String,
}

/// A call of a known tool with its required arguments.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ToolCallMessage {
    /// The id of the request.
    pub id: RpcId,
    /// The tool.
    pub tool: ToolDefinition,
    /// Its arguments.
    pub arguments: ToolArguments,
}

/// What to do with a message.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MessageAnswer {
    /// A notification: no answer.
    None,
    /// The answer, and the line of the Log it gives, if any.
    Response {
        /// The answer.
        response: RpcResponse,
        /// The line of the Log.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        log: Option<McpLogEvent>,
    },
    /// A call of a known tool with its required arguments: carry it out, then give its end to [`call_answer`].
    Call(ToolCallMessage),
}

fn response(id: RpcId, outcome: RpcOutcome) -> RpcResponse {
    RpcResponse { jsonrpc: "2.0".to_owned(), id, outcome }
}

fn failure(id: RpcId, code: i64, message: impl Into<String>) -> MessageAnswer {
    MessageAnswer::Response {
        response: response(id, RpcOutcome::Error { error: RpcError { code, message: message.into() } }),
        log: None,
    }
}

fn success(id: RpcId, result: Json) -> MessageAnswer {
    MessageAnswer::Response { response: response(id, RpcOutcome::Result { result }), log: None }
}

/// The result of a tool: its text, with `isError: true` when it failed.
#[must_use]
pub fn tool_result(text: &str, is_error: bool) -> Json {
    if is_error {
        json!({ "content": [{ "type": "text", "text": text }], "isError": true })
    } else {
        json!({ "content": [{ "type": "text", "text": text }] })
    }
}

fn id_of(value: Option<&Json>) -> RpcId {
    match value {
        Some(Json::String(text)) => RpcId::Text(text.clone()),
        Some(Json::Number(number)) => RpcId::Number(number.as_f64().unwrap_or(f64::NAN)),
        _ => RpcId::Null,
    }
}

/// A tool as `tools/list` gives it: its name, title, description, schema and annotations, all of them read-only.
#[must_use]
pub fn listed_tool(tool: &ToolDefinition) -> Json {
    json!({
        "name": tool.name,
        "title": tool.title,
        "description": tool.description,
        "inputSchema": to_json(&tool.input_schema),
        "annotations": { "title": tool.title, "readOnlyHint": true, "destructiveHint": false, "openWorldHint": false },
    })
}

fn initialize_result(params: Option<&JsonObject>, info: &ServerInfo) -> Json {
    let asked = params.and_then(|params| params.get("protocolVersion")).and_then(Json::as_str);
    let [first, ..] = PROTOCOL_VERSIONS;
    let version = asked.filter(|asked| PROTOCOL_VERSIONS.contains(asked)).unwrap_or(first);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": "datardo", "title": "Datardo", "version": info.version },
        "instructions": info.instructions,
    })
}

/// The keys of the required arguments that are absent, `null` or `""`.
#[must_use]
pub fn missing_keys(tool: &ToolDefinition, args: &ToolArguments) -> Vec<String> {
    tool.input_schema
        .required
        .iter()
        .flatten()
        .filter(|key| match args.get(key.as_str()) {
            None | Some(Json::Null) => true,
            Some(Json::String(text)) => js_trim(text).is_empty(),
            Some(_) => false,
        })
        .cloned()
        .collect()
}

/// `Missing argument: connection.`, `Missing arguments: database, collection.`
#[must_use]
pub fn missing_sentence(keys: &[String]) -> String {
    format!("Missing argument{}: {}.", if keys.len() == 1 { "" } else { "s" }, keys.join(", "))
}

/// A value as JavaScript's `String(value)` writes it, `undefined` for a value that is not there.
fn js_string(value: Option<&Json>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Json::Null) => "null".to_owned(),
        Some(Json::Bool(flag)) => flag.to_string(),
        Some(Json::Number(number)) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Some(Json::String(text)) => text.clone(),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| if item.is_null() { String::new() } else { js_string(Some(item)) })
            .collect::<Vec<_>>()
            .join(","),
        Some(Json::Object(_)) => "[object Object]".to_owned(),
    }
}

fn tool_call(id: RpcId, params: Option<&JsonObject>, tools: &[ToolDefinition]) -> MessageAnswer {
    let name = params.and_then(|params| params.get("name"));
    let Some(tool) = tools.iter().find(|each| name.and_then(Json::as_str) == Some(each.name.as_str())) else {
        return failure(id, RPC_ERRORS.invalid_params, format!("Unknown tool: {}", js_string(name)));
    };
    let given = params.and_then(|params| params.get("arguments")).filter(|given| !given.is_null());
    let args = match given {
        None => JsonObject::new(),
        Some(Json::Object(args)) => args.clone(),
        Some(_) => return failure(id, RPC_ERRORS.invalid_params, "The arguments must be an object"),
    };
    let missing = missing_keys(tool, &args);
    if !missing.is_empty() {
        return MessageAnswer::Response {
            response: response(id, RpcOutcome::Result { result: tool_result(&missing_sentence(&missing), true) }),
            log: Some(McpLogEvent::Call {
                tool: tool.name.clone(),
                arguments: args,
                outcome: CallOutcome::Missing { keys: missing },
            }),
        };
    }
    MessageAnswer::Call(ToolCallMessage { id, tool: tool.clone(), arguments: args })
}

/// Feature: mcp.protocol — the answer to one message, given the tools offered now (`mcp.read-data`). A message that
/// is not an object gets -32600 with `id: null`; one without `jsonrpc: "2.0"` or a string `method` gets -32600 when it
/// has an `id`, nothing when it is a notification; a notification never gets an answer.
#[must_use]
pub fn answer(message: &Json, tools: &[ToolDefinition], info: &ServerInfo) -> MessageAnswer {
    let Some(record) = message.as_object() else {
        return failure(RpcId::Null, RPC_ERRORS.invalid_request, "Invalid request");
    };
    let notification = !record.contains_key("id");
    let id = id_of(record.get("id"));
    let method = record.get("method").and_then(Json::as_str);
    let Some(method) = method.filter(|_| record.get("jsonrpc").and_then(Json::as_str) == Some("2.0")) else {
        return if notification {
            MessageAnswer::None
        } else {
            failure(id, RPC_ERRORS.invalid_request, "Invalid request")
        };
    };
    if notification {
        return MessageAnswer::None;
    }
    let params = record.get("params").and_then(Json::as_object);
    match method {
        "initialize" => success(id, initialize_result(params, info)),
        "ping" => success(id, json!({})),
        "tools/list" => success(id, json!({ "tools": tools.iter().map(listed_tool).collect::<Vec<_>>() })),
        "tools/call" => tool_call(id, params, tools),
        _ => failure(id, RPC_ERRORS.method_not_found, format!("Method not found: {method}")),
    }
}

/// The answer to a call once the tool ended, and its line of the Log.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CallAnswer {
    /// The answer.
    pub response: RpcResponse,
    /// Its line of the Log: `ok` or `error: <message>`.
    pub log: McpLogEvent,
}

/// The answer to a call once the tool ended, and its line of the Log: `ok` or `error: <message>`.
#[must_use]
pub fn call_answer(call: &ToolCallMessage, end: &ToolEnd) -> CallAnswer {
    let (text, outcome) = match end {
        ToolEnd::Fail { message } => (message, CallOutcome::Error { message: message.clone() }),
        ToolEnd::Answer { text } => (text, CallOutcome::Ok),
    };
    let failed = matches!(end, ToolEnd::Fail { .. });
    CallAnswer {
        response: response(call.id.clone(), RpcOutcome::Result { result: tool_result(text, failed) }),
        log: McpLogEvent::Call { tool: call.tool.name.clone(), arguments: call.arguments.clone(), outcome },
    }
}

/// The answer to a message that is not JSON: -32700 `Parse error`, with `id: null` (HTTP 400).
#[must_use]
pub fn parse_error_response() -> RpcResponse {
    response(
        RpcId::Null,
        RpcOutcome::Error { error: RpcError { code: RPC_ERRORS.parse, message: "Parse error".to_owned() } },
    )
}

/// What the HTTP answer carries for a body: one message gets its answer, an array the array of its answers; `None`
/// when nothing is answered (only notifications), which is HTTP 202 with no body.
#[must_use]
pub fn batch_body(answers: &[Option<RpcResponse>], was_array: bool) -> Option<Json> {
    let given: Vec<Json> = answers.iter().flatten().map(to_json).collect();
    if was_array { if given.is_empty() { None } else { Some(Json::Array(given)) } } else { given.into_iter().next() }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod tests {
    use super::*;
    use crate::mcp::types::{InputSchema, ObjectType, PropertySchema, PropertyType, ToolGroup};
    use datardo_shared::state::Record;

    /// Tools with the names and the required arguments of a few of the server's, for the tests of this area's files
    /// that do not need the whole list.
    pub(crate) fn fake_tools() -> Vec<ToolDefinition> {
        let tool = |name: &str, keys: &[&str]| ToolDefinition {
            name: name.to_owned(),
            title: name.to_owned(),
            description: format!("{name}."),
            input_schema: InputSchema {
                kind: ObjectType::Object,
                properties: keys
                    .iter()
                    .map(|key| {
                        (
                            (*key).to_owned(),
                            PropertySchema {
                                kind: PropertyType::String,
                                description: None,
                                minimum: None,
                                maximum: None,
                                default: None,
                                allowed: None,
                                items: None,
                            },
                        )
                    })
                    .collect::<Record<PropertySchema>>(),
                required: if keys.is_empty() { None } else { Some(keys.iter().map(|key| (*key).to_owned()).collect()) },
                additional_properties: false,
            },
            reads_data: false,
            group: ToolGroup::DataTools,
        };
        vec![
            tool("list_connections", &[]),
            tool("list_databases", &["connection"]),
            tool("find_documents", &["connection", "database", "collection"]),
            tool("aggregate", &["connection", "database"]),
        ]
    }

    fn info() -> ServerInfo {
        ServerInfo { version: "0.1.0".into(), instructions: "Datardo.".into() }
    }

    fn response_of(message: &Json) -> Json {
        match answer(message, &fake_tools(), &info()) {
            MessageAnswer::Response { response, .. } => to_json(&response),
            other => panic!("Expected a response, got {other:?}"),
        }
    }

    mod mcp_protocol {
        use super::*;

        #[test]
        fn gives_a_missing_argument_as_a_result_with_is_error_not_a_protocol_error() {
            let message = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_databases", "arguments": {} } });
            let answered = to_json(&answer(&message, &fake_tools(), &info()));
            assert_eq!(
                answered,
                json!({
                    "kind": "response",
                    "response": {
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": { "content": [{ "type": "text", "text": "Missing argument: connection." }], "isError": true },
                    },
                    "log": { "kind": "call", "tool": "list_databases", "arguments": {}, "outcome": { "kind": "missing", "keys": ["connection"] } },
                })
            );
        }

        #[test]
        fn says_several_missing_arguments_together() {
            let message = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "find_documents", "arguments": { "connection": "Local", "database": "" } },
            });
            assert_eq!(
                response_of(&message)["result"]["content"][0]["text"],
                json!("Missing arguments: database, collection.")
            );
        }

        #[test]
        fn does_not_answer_a_notification() {
            let message = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
            assert_eq!(answer(&message, &fake_tools(), &info()), MessageAnswer::None);
            assert_eq!(to_json(&MessageAnswer::None), json!({ "kind": "none" }));
            assert_eq!(batch_body(&[None], false), None);
        }

        #[test]
        fn refuses_an_unknown_method() {
            assert_eq!(
                response_of(&json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/list" })),
                json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": RPC_ERRORS.method_not_found, "message": "Method not found: resources/list" } })
            );
        }

        #[test]
        fn answers_initialize_with_the_latest_version_for_one_it_does_not_know_and_the_instructions() {
            let result = response_of(
                &json!({ "jsonrpc": "2.0", "id": 3, "method": "initialize", "params": { "protocolVersion": "2023-01-01" } }),
            );
            assert_eq!(
                result["result"],
                json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "datardo", "title": "Datardo", "version": "0.1.0" },
                    "instructions": "Datardo.",
                })
            );
            let instructions = crate::mcp::text::instructions(|names| names.join(", "));
            assert!(instructions.starts_with("Datardo is the database client open on the user's computer."));
            assert!(instructions.contains("Start with list_connections: each connection says its engine."));
        }

        #[test]
        fn keeps_a_version_it_knows() {
            let result = response_of(
                &json!({ "jsonrpc": "2.0", "id": 3, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
            );
            assert_eq!(result["result"]["protocolVersion"], json!("2025-03-26"));
        }

        #[test]
        fn answers_ping_with_an_empty_object() {
            assert_eq!(
                response_of(&json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" })),
                json!({ "jsonrpc": "2.0", "id": 4, "result": {} })
            );
        }

        #[test]
        fn refuses_what_is_not_a_request() {
            let hello = response_of(&json!("hello"));
            assert_eq!(hello["id"], Json::Null);
            assert_eq!(hello["error"]["code"], json!(RPC_ERRORS.invalid_request));
            let no_version = response_of(&json!({ "id": 5, "method": "ping" }));
            assert_eq!(no_version["id"], json!(5));
            assert_eq!(no_version["error"]["code"], json!(RPC_ERRORS.invalid_request));
            assert_eq!(
                to_json(&parse_error_response()),
                json!({ "jsonrpc": "2.0", "id": null, "error": { "code": RPC_ERRORS.parse, "message": "Parse error" } })
            );
        }

        #[test]
        fn refuses_an_unknown_tool_and_arguments_that_are_not_an_object() {
            let unknown =
                json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": { "name": "drop_database" } });
            assert_eq!(
                response_of(&unknown)["error"],
                json!({ "code": RPC_ERRORS.invalid_params, "message": "Unknown tool: drop_database" })
            );
            let not_object = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": "list_connections", "arguments": [1] } });
            assert_eq!(
                response_of(&not_object)["error"],
                json!({ "code": RPC_ERRORS.invalid_params, "message": "The arguments must be an object" })
            );
        }

        #[test]
        fn announces_every_tool_as_read_only_and_not_destructive() {
            let listed = response_of(&json!({ "jsonrpc": "2.0", "id": 8, "method": "tools/list" }));
            let tools = listed["result"]["tools"].as_array().cloned().unwrap_or_default();
            assert_eq!(tools.len(), fake_tools().len());
            for tool in tools {
                assert_eq!(
                    tool["annotations"],
                    json!({ "title": tool["title"], "readOnlyHint": true, "destructiveHint": false, "openWorldHint": false })
                );
            }
        }

        #[test]
        fn gives_a_tool_that_failed_as_a_result_with_is_error_and_its_sentence() {
            let message = json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": "list_databases", "arguments": { "connection": "x" } } });
            let MessageAnswer::Call(call) = answer(&message, &fake_tools(), &info()) else {
                panic!("Expected a call");
            };
            let ended = call_answer(
                &call,
                &ToolEnd::Fail { message: "No connection \"x\". Connections: Local, Cache local.".into() },
            );
            assert_eq!(to_json(&ended.response)["result"]["isError"], json!(true));
            assert!(matches!(ended.log, McpLogEvent::Call { outcome: CallOutcome::Error { .. }, .. }));
        }
    }

    #[test]
    fn writes_the_listed_schema_and_the_unknown_names_as_javascript_does() {
        let listed = listed_tool(&fake_tools()[2]);
        assert_eq!(
            listed["inputSchema"],
            json!({
                "type": "object",
                "properties": { "connection": { "type": "string" }, "database": { "type": "string" }, "collection": { "type": "string" } },
                "required": ["connection", "database", "collection"],
                "additionalProperties": false,
            })
        );
        assert_eq!(js_string(None), "undefined");
        assert_eq!(js_string(Some(&json!([1, null, "a"]))), "1,,a");
        assert_eq!(js_string(Some(&json!(2.5))), "2.5");
        assert_eq!(to_json(&id_of(Some(&json!(3.0)))), json!(3));
        let both = [Some(parse_error_response()), None, Some(parse_error_response())];
        assert_eq!(batch_body(&both, true).and_then(|body| body.as_array().map(Vec::len)), Some(2));
    }
}
