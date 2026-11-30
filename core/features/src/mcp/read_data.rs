//! Ported from `src/features/mcp/read-data.ts`
//! Feature: mcp.read-data
//!
//! `datardo.mcp.readData` decides whether the AI may read documents, field values and the values of Redis keys. Off,
//! the eight tools that return them (`explain_query` among them) are neither listed nor callable, and the tools that
//! stay give no value by another way: query shapes, Redis commands with `?` for every argument, titles of the undo
//! history without their values, validators as field names and types, view pipelines and partial filters as their
//! shapes, and a MongoDB server's error as its code and code name, since the server quotes the values it failed on.
//! The names of databases, collections, fields, indexes and keys are structure, not data, and stay.

use super::types::{DEFAULT_PORT, FailedReply, McpSettings, ToolDefinition};
use crate::query::format::{Layout, formatted_value, key_text};
use crate::query::mongosh::ejson::{is_operator_object, is_subdocument};
use crate::query::mongosh::ejson::{json_object, number_of};
use crate::settings::read::setting;
use datardo_shared::js::{js_entries, string_of};
use datardo_shared::json::Json;
use datardo_shared::state::settings::SettingsState;

/// The tools that are neither listed nor callable with the setting off.
pub const HIDDEN_WITHOUT_READ_DATA: [&str; 8] = [
    "find_documents",
    "aggregate",
    "distinct_values",
    "explain_query",
    "watch_changes",
    "write_history",
    "datardo_write_details",
    "redis_read_value",
];

/// The settings of the server, read again at every request: no restart is needed. The three settings are declared,
/// so their defaults stand only for what cannot happen.
#[must_use]
pub fn mcp_settings(settings: &SettingsState) -> McpSettings {
    let enabled = setting(settings, "datardo.mcp.enabled").ok().and_then(|value| value.as_bool()).unwrap_or(false);
    let port = setting(settings, "datardo.mcp.port")
        .ok()
        .and_then(|value| value.as_number())
        .filter(|port| port.is_finite() && *port >= 0.0 && *port <= f64::from(u32::MAX))
        .map_or(DEFAULT_PORT, |port| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let port = port as u32;
            port
        });
    let read_data = setting(settings, "datardo.mcp.readData").ok().and_then(|value| value.as_bool()).unwrap_or(true);
    McpSettings { enabled, port, read_data }
}

/// Feature: mcp.read-data — the tools listed and callable: all with the setting on, the others without the eight.
#[must_use]
pub fn offered_tools(tools: &[ToolDefinition], read_data: bool) -> Vec<ToolDefinition> {
    if read_data { tools.to_vec() } else { tools.iter().filter(|tool| !tool.reads_data).cloned().collect() }
}

/// What stands for a value.
pub const HIDDEN_VALUE: &str = "?";

fn is_logical(key: &str) -> bool {
    matches!(key, "$and" | "$or" | "$nor")
}

fn shape_of_entry(key: &str, value: &Json) -> String {
    if is_logical(key)
        && let Json::Array(items) = value
    {
        return format!("[ {} ]", items.iter().map(shape_of).collect::<Vec<_>>().join(", "));
    }
    if is_operator_object(Some(value)) || (key.starts_with('$') && is_subdocument(Some(value))) {
        return shape_of(value);
    }
    HIDDEN_VALUE.to_owned()
}

/// A query, a sort-free filter or an update as its shape: the keys and the operators kept, every value written `?`.
/// `{ status: "paid", total: { $gt: 100 } }` → `{ status: ?, total: { $gt: ? } }`;
/// `{ $set: { email: "ada@example.com" } }` → `{ $set: { email: ? } }`.
#[must_use]
pub fn shape_of(value: &Json) -> String {
    let Some(object) = json_object(Some(value)).filter(|_| is_subdocument(Some(value))) else {
        return HIDDEN_VALUE.to_owned();
    };
    let entries = js_entries(object);
    if entries.is_empty() {
        return "{}".to_owned();
    }
    let written: Vec<String> =
        entries.into_iter().map(|(key, each)| format!("{}: {}", key_text(key), shape_of_entry(key, each))).collect();
    format!("{{ {} }}", written.join(", "))
}

/// A pipeline, or any list of stages, as its shape: `[ { $match: { status: ? } } ]`.
#[must_use]
pub fn pipeline_shape(value: &Json) -> String {
    let Json::Array(stages) = value else {
        return shape_of(value);
    };
    if stages.is_empty() {
        return "[]".to_owned();
    }
    format!("[ {} ]", stages.iter().map(shape_of).collect::<Vec<_>>().join(", "))
}

/// A definition the server keeps that can hold literal values, a view's pipeline or a partial filter expression: in
/// mongosh syntax with the setting on, as its shape with it off.
#[must_use]
pub fn definition_text(value: &Json, read_data: bool) -> String {
    if read_data {
        return formatted_value(value, Layout::OneLine, None);
    }
    if value.is_array() { pipeline_shape(value) } else { shape_of(value) }
}

/// A Redis command with its name and `?` for every argument: `HSET ? ? ?`.
#[must_use]
pub fn command_shape<T: AsRef<str>>(words: &[T]) -> String {
    let mut written = vec![words.first().map_or("", AsRef::as_ref)];
    written.extend(words.iter().skip(1).map(|_| HIDDEN_VALUE));
    written.join(" ")
}

/// The `$jsonSchema` keywords that say a type or a size, not a value a document can have: kept as they are.
fn is_schema_kept(key: &str) -> bool {
    matches!(
        key,
        "bsonType"
            | "type"
            | "required"
            | "minItems"
            | "maxItems"
            | "minLength"
            | "maxLength"
            | "minProperties"
            | "maxProperties"
            | "uniqueItems"
    )
}

/// The keywords whose value maps names to schemas.
fn is_schema_map(key: &str) -> bool {
    matches!(key, "properties" | "patternProperties")
}

/// The keywords whose value is a schema or a list of schemas, followed inside.
fn is_schema_nested(key: &str) -> bool {
    matches!(key, "items" | "allOf" | "anyOf" | "oneOf" | "not" | "additionalProperties")
}

/// A type name, a size or a switch: what the kept keywords hold.
fn is_plain_word(value: &Json) -> bool {
    matches!(value, Json::String(_) | Json::Number(_) | Json::Bool(_)) || number_of(Some(value)).is_some()
}

fn kept_text(value: &Json) -> String {
    if is_plain_word(value) {
        return formatted_value(value, Layout::OneLine, None);
    }
    if let Json::Array(items) = value
        && items.iter().all(is_plain_word)
    {
        let written: Vec<String> = items.iter().map(|each| formatted_value(each, Layout::OneLine, None)).collect();
        return format!("[{}]", written.join(", "));
    }
    HIDDEN_VALUE.to_owned()
}

fn schema_entry(key: &str, value: &Json) -> String {
    if is_schema_kept(key) {
        return format!("{}: {}", key_text(key), kept_text(value));
    }
    if is_schema_map(key)
        && let Some(object) = json_object(Some(value))
    {
        let fields: Vec<String> = js_entries(object)
            .into_iter()
            .map(|(name, each)| format!("{}: {}", key_text(name), schema_shape(each)))
            .collect();
        let written = if fields.is_empty() { "{}".to_owned() } else { format!("{{ {} }}", fields.join(", ")) };
        return format!("{}: {written}", key_text(key));
    }
    let shown = if is_schema_nested(key) { schema_shape(value) } else { HIDDEN_VALUE.to_owned() };
    format!("{}: {shown}", key_text(key))
}

/// A `$jsonSchema` with its field names, types and sizes: `properties`, `patternProperties`, `bsonType`, `type`,
/// `required` and the sizes stay; `items`, `allOf`, `anyOf`, `oneOf`, `not` and `additionalProperties` are followed
/// inside; `enum`, `pattern`, the bounds, `description` and any other keyword become `?`.
#[must_use]
pub fn schema_shape(schema: &Json) -> String {
    match schema {
        Json::Array(items) => format!("[{}]", items.iter().map(schema_shape).collect::<Vec<_>>().join(", ")),
        Json::Bool(flag) => flag.to_string(),
        Json::Object(object) => {
            let entries: Vec<String> =
                js_entries(object).into_iter().map(|(key, value)| schema_entry(key, value)).collect();
            if entries.is_empty() { "{}".to_owned() } else { format!("{{ {} }}", entries.join(", ")) }
        }
        _ => HIDDEN_VALUE.to_owned(),
    }
}

/// A validator without its literal values: its `$jsonSchema` as [`schema_shape`] gives it, its query conditions as
/// their shape. `{ $jsonSchema: { required: ["plan"], properties: { plan: { bsonType: "string", enum: […] } } } }` →
/// `{ $jsonSchema: { required: ["plan"], properties: { plan: { bsonType: "string", enum: ? } } } }`.
#[must_use]
pub fn validator_shape(validator: &Json) -> String {
    let Some(object) = json_object(Some(validator)) else {
        return shape_of(validator);
    };
    let entries: Vec<String> = js_entries(object)
        .into_iter()
        .map(|(key, value)| {
            let shown = if key == "$jsonSchema" { schema_shape(value) } else { shape_of_entry(key, value) };
            format!("{}: {shown}", key_text(key))
        })
        .collect();
    if entries.is_empty() { "{}".to_owned() } else { format!("{{ {} }}", entries.join(", ")) }
}

/// Whether a code name is one word of 1 to 80 letters, digits or `_` (`/^\w{1,80}$/u`).
fn is_code_name(name: &str) -> bool {
    (1..=80).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// A server's error without its text: `server error 241 (ConversionFailure)`.
#[must_use]
pub fn error_code(failure: &FailedReply) -> String {
    let number = failure.code.as_ref().map_or_else(String::new, |code| {
        let units: Vec<u16> = string_of(Some(code)).encode_utf16().take(20).collect();
        format!(" {}", String::from_utf16_lossy(&units))
    });
    let name = failure
        .code_name
        .as_deref()
        .filter(|name| is_code_name(name))
        .map_or_else(String::new, |name| format!(" ({name})"));
    format!("server error{number}{name}")
}

/// The text of a failed request as the model reads it. With the setting off, the error of a MongoDB server, which
/// quotes the values it failed on, is reduced to its code and code name: `server error 241 (ConversionFailure); its
/// text is left out because datardo.mcp.readData is off`. Errors that are not a server's (the network, a time limit of
/// Datardo's, a refusal of Datardo's own) and Redis errors, which have no code name, keep their text.
#[must_use]
pub fn error_text(failure: &FailedReply, read_data: bool) -> String {
    if read_data || failure.code_name.is_none() {
        failure.message.clone()
    } else {
        format!("{}; its text is left out because datardo.mcp.readData is off", error_code(failure))
    }
}

/// Whether a word of a title is a value: `/^(?:["'{[/]|[A-Z][A-Za-z0-9]*\(|-?\d+(?:\.\d+)?(?:,|$))/u`.
fn starts_with_value(word: &str) -> bool {
    let bytes = word.as_bytes();
    let Some(&first) = bytes.first() else {
        return false;
    };
    if matches!(first, b'"' | b'\'' | b'{' | b'[' | b'/') {
        return true;
    }
    if first.is_ascii_uppercase() {
        let rest = bytes.iter().skip(1).position(|byte| !byte.is_ascii_alphanumeric());
        if let Some(at) = rest
            && bytes.get(at + 1) == Some(&b'(')
        {
            return true;
        }
    }
    let mut at = usize::from(first == b'-');
    let digits = |from: usize| bytes.iter().skip(from).take_while(|byte| byte.is_ascii_digit()).count();
    let whole = digits(at);
    if whole == 0 {
        return false;
    }
    at += whole;
    let ends = |at: usize| at == bytes.len() || bytes.get(at) == Some(&b',');
    if ends(at) {
        return true;
    }
    // A fraction may follow, or the digits alone, backtracked, are followed by the end or a comma: they are not.
    if bytes.get(at) == Some(&b'.') {
        let fraction = digits(at + 1);
        if fraction > 0 && ends(at + 1 + fraction) {
            return true;
        }
    }
    false
}

fn is_trailing_word(word: &str) -> bool {
    matches!(word, "of" | "with" | "matching" | "in" | "to" | "where" | "for" | "from" | "by")
}

/// The title of an operation of the undo history without the `_id` values and filters it carries:
/// `Delete document ObjectId("65f1…a2c")` → `Delete document`. The title is cut before its first word that is a value
/// (a quoted text, a helper such as `ObjectId(…)`, an object, an array, a regular expression), and the small word left
/// before it goes too.
#[must_use]
pub fn title_without_values(title: &str) -> String {
    let words: Vec<&str> = title.split(' ').collect();
    let first_value = words.iter().position(|word| starts_with_value(word));
    let mut kept: Vec<&str> = match first_value {
        Some(at) => words.iter().take(at).copied().collect(),
        None => words,
    };
    while kept.len() > 1 && kept.last().is_some_and(|word| is_trailing_word(&word.to_lowercase())) {
        kept.pop();
    }
    let joined = kept.join(" ");
    match joined.strip_suffix(':').or_else(|| joined.strip_suffix(',')) {
        Some(stripped) => stripped.to_owned(),
        None => joined,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    mod mcp_read_data {
        use super::*;
        use crate::mcp::testing::{
            Driven, Replies, StateOptions, answer_of, drive, failed, failure_of, mcp_state, tool_step,
        };
        use datardo_shared::engine_request::MongoRequest;
        use datardo_shared::state::AppState;

        fn off_state() -> AppState {
            mcp_state(StateOptions {
                settings: Some(json!({ "datardo.mcp.readData": false })),
                ..StateOptions::default()
            })
        }

        const FILTER_REFUSED: &str = "A filter is refused because datardo.mcp.readData is off: counting what matches a filter tells the values of the documents. Call it without a filter for the total, or use open_query to show the user the matching documents.";

        fn conversion() -> Json {
            let mut reply = failed("Failed to parse number 'ada@example.com' in $convert", Some(241));
            reply["codeName"] = json!("ConversionFailure");
            reply
        }

        const MASKED: &str =
            "server error 241 (ConversionFailure); its text is left out because datardo.mcp.readData is off";

        fn validator() -> Json {
            json!({
                "$jsonSchema": {
                    "required": ["plan"],
                    "properties": {
                        "plan": { "bsonType": "string", "enum": ["free", "pro"], "description": "the plan" },
                        "email": { "bsonType": "string", "pattern": "^.+@example\\.com$", "minLength": { "$numberInt": "3" } },
                        "age": { "bsonType": ["int", "long"], "minimum": 18 },
                        "tags": { "bsonType": "array", "items": { "bsonType": "string", "enum": ["a"] }, "maxItems": 5 },
                    },
                },
            })
        }

        /// A collection `shop.orders`, or the view `shop.paid` on it, with an index and a validator full of values.
        fn shop(rest: impl Fn(&MongoRequest) -> Option<Json>) -> impl Fn(&MongoRequest) -> Option<Json> {
            move |request| {
                if request.method == "listCollections" {
                    let name = request.arguments.first().and_then(|first| first.get("name")).cloned();
                    return Some(if name == Some(json!("paid")) {
                        json!([{
                            "name": name,
                            "type": "view",
                            "options": { "viewOn": "orders", "pipeline": [{ "$match": { "status": "paid" } }] },
                        }])
                    } else {
                        json!([{ "name": name, "type": "collection", "options": { "validator": validator() } }])
                    });
                }
                if request.method == "listIndexes" {
                    return Some(json!([{
                        "v": 2,
                        "key": { "status": 1 },
                        "name": "active",
                        "partialFilterExpression": { "status": "active" },
                    }]));
                }
                rest(request)
            }
        }

        fn call(tool: &str, collection: &str, state: AppState, rest: impl Fn(&MongoRequest) -> Option<Json>) -> Driven {
            drive(
                tool_step,
                tool,
                json!({ "connection": "Local", "database": "shop", "collection": collection }),
                &Replies::mongo(shop(rest)),
                state,
            )
        }

        fn null(_: &MongoRequest) -> Option<Json> {
            Some(Json::Null)
        }

        fn nothing(_: &MongoRequest) -> Option<Json> {
            None
        }

        fn names(tools: &[ToolDefinition]) -> Vec<String> {
            tools.iter().map(|tool| tool.name.clone()).collect()
        }

        fn sorted(mut names: Vec<String>) -> Vec<String> {
            names.sort();
            names
        }

        #[test]
        fn leaves_the_eight_tools_out_of_tools_list_with_the_setting_off_and_refuses_a_call_of_any_as_unknown() {
            use crate::mcp::protocol::{MessageAnswer, ServerInfo, answer};
            use crate::mcp::{all_tools, server_instructions, tools_offered};
            use datardo_shared::json::to_json;
            let hidden = sorted(HIDDEN_WITHOUT_READ_DATA.iter().map(|name| (*name).to_owned()).collect());
            let expected = [
                "find_documents",
                "aggregate",
                "distinct_values",
                "explain_query",
                "watch_changes",
                "write_history",
                "datardo_write_details",
                "redis_read_value",
            ];
            assert_eq!(hidden, sorted(expected.iter().map(|name| (*name).to_owned()).collect()));
            let off = off_state().settings;
            let offered = names(&tools_offered(&off));
            let info = ServerInfo { version: "0".to_owned(), instructions: server_instructions() };
            for name in HIDDEN_WITHOUT_READ_DATA {
                assert!(!offered.iter().any(|each| each == name), "{name}");
                let message = json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": { "name": name, "arguments": {} },
                });
                let refused = answer(&message, &tools_offered(&off), &info);
                assert!(matches!(refused, MessageAnswer::Response { .. }));
                let refused = to_json(&refused);
                assert_eq!(refused["kind"], json!("response"));
                assert_eq!(
                    refused["response"]["error"],
                    json!({ "code": -32602, "message": format!("Unknown tool: {name}") })
                );
            }
            let reading = all_tools().into_iter().filter(|tool| tool.reads_data).map(|tool| tool.name).collect();
            assert_eq!(sorted(reading), hidden);
        }

        #[test]
        fn keeps_the_other_tools_offered_with_the_setting_off() {
            let offered = names(&crate::mcp::tools_offered(&off_state().settings));
            for name in [
                "describe_collection",
                "count_documents",
                "slow_queries",
                "index_advice",
                "server_status",
                "sharding_status",
                "redis_scan_keys",
                "redis_key_details",
                "redis_slow_log",
                "open_query",
                "datardo_writes",
            ] {
                assert!(offered.iter().any(|each| each == name), "{name}");
            }
        }

        #[test]
        fn offers_the_eight_tools_again_at_the_next_request_once_the_setting_is_on() {
            use crate::mcp::{built_tools, tools_offered, waiting_tools};
            let on = mcp_state(StateOptions::default()).settings;
            assert_eq!(tools_offered(&on).len(), built_tools().len());
            let waiting = waiting_tools();
            let hidden_built = HIDDEN_WITHOUT_READ_DATA.iter().filter(|name| !waiting.contains_key(*name)).count();
            assert_eq!(tools_offered(&off_state().settings).len(), built_tools().len() - hidden_built);
        }

        #[test]
        fn counts_42_tools_32_for_mongo_db_and_datardo_10_for_redis_and_offers_every_one_their_cards_being_built() {
            use crate::mcp::{all_tools, built_tools, server_instructions, tools_offered, waiting_tools};
            let all = all_tools();
            assert_eq!(all.len(), 42);
            let redis =
                all.iter().filter(|tool| tool.name.starts_with("redis_") && tool.name != "redis_oplog_status").count();
            assert_eq!(redis, 10);
            assert!(waiting_tools().is_empty());
            assert_eq!(built_tools().len(), 42);
            let offered = names(&tools_offered(&mcp_state(StateOptions::default()).settings));
            for name in ["open_explain", "open_watch", "describe_relations", "open_search"] {
                assert!(offered.iter().any(|each| each == name), "{name}");
                assert!(server_instructions().contains(name), "{name}");
            }
        }

        #[test]
        fn refuses_a_count_with_a_filter_that_is_not_empty_before_anything_is_sent_and_gives_the_total_without_one() {
            for filter in ["{ status: \"active\" }", "{ email: /^a/ }"] {
                let driven = drive(
                    tool_step,
                    "count_documents",
                    json!({ "connection": "Local", "database": "shop", "collection": "orders", "filter": filter }),
                    &Replies::default(),
                    off_state(),
                );
                assert_eq!(failure_of(&driven), FILTER_REFUSED);
                assert!(driven.sent.is_empty());
                assert!(driven.apps.is_empty());
            }
            for filter in [None, Some("{}")] {
                let mut args = json!({ "connection": "Local", "database": "shop", "collection": "orders" });
                if let Some(filter) = filter {
                    args["filter"] = json!(filter);
                }
                let text = answer_of(&drive(
                    tool_step,
                    "count_documents",
                    args,
                    &Replies::mongo(shop(|_| Some(json!(2)))),
                    off_state(),
                ));
                assert_eq!(text, "shop.orders has 2 documents.\nEstimate from the collection's metadata: 2 documents.");
            }
        }

        #[test]
        fn gives_a_validator_as_field_names_and_types_and_a_pipeline_as_its_shape_in_collection_options() {
            let options = answer_of(&call("collection_options", "orders", off_state(), null));
            assert!(options.contains(
                "Validator ($jsonSchema; field names and types only, datardo.mcp.readData is off): { $jsonSchema: { required: [\"plan\"], properties: { plan: { bsonType: \"string\", enum: ?, description: ? }, email: { bsonType: \"string\", pattern: ?, minLength: 3 }, age: { bsonType: [\"int\", \"long\"], minimum: ? }, tags: { bsonType: \"array\", items: { bsonType: \"string\", enum: ? }, maxItems: 5 } } } }"
            ));
            assert!(!options.contains("free"));
            let view = answer_of(&call("collection_options", "paid", off_state(), null));
            assert!(view.contains(
                "Pipeline (values replaced by ?, datardo.mcp.readData is off): [ { $match: { status: ? } } ]"
            ));
            assert!(!view.contains("\"paid\""));
        }

        #[test]
        fn gives_a_partial_filter_expression_and_a_view_pipeline_as_their_shapes_in_describe_collection_and_collection_stats()
         {
            let described = answer_of(&call("describe_collection", "orders", off_state(), |request| {
                match request.method.as_str() {
                    "estimatedDocumentCount" => Some(json!(1)),
                    "aggregate" => Some(json!([])),
                    _ => None,
                }
            }));
            assert!(described.contains("- active: { status: 1 } partial { status: ? }"));
            let stats = answer_of(&call("collection_stats", "orders", off_state(), |request| {
                (request.method == "aggregate")
                    .then(|| json!([{ "storageStats": { "count": 1, "size": 10, "storageSize": 10 } }]))
            }));
            assert!(stats.contains("partial { status: ? }"));
            assert_eq!(
                answer_of(&call("collection_stats", "paid", off_state(), nothing)),
                "shop.paid is a view on orders with the pipeline [ { $match: { status: ? } } ]: it stores no documents and has no indexes of its own; use collection_stats on orders."
            );
        }

        #[test]
        fn replaces_a_server_s_error_by_its_code_and_keeps_the_text_of_errors_that_are_not_the_server_s() {
            let count = |state: AppState, reply: Json| {
                failure_of(&drive(
                    tool_step,
                    "count_documents",
                    json!({ "connection": "Local", "database": "shop", "collection": "orders" }),
                    &Replies::mongo(shop(move |request| {
                        Some(if request.method == "countDocuments" { reply.clone() } else { json!(1) })
                    })),
                    state,
                ))
            };
            let message = conversion()["message"].as_str().unwrap().to_owned();
            assert_eq!(count(off_state(), conversion()), format!("The count failed: {MASKED}"));
            assert_eq!(count(mcp_state(StateOptions::default()), conversion()), format!("The count failed: {message}"));
            assert_eq!(
                count(off_state(), failed("connection 1 to 127.0.0.1:27017 closed", None)),
                "The count failed: connection 1 to 127.0.0.1:27017 closed"
            );
            assert_eq!(
                count(off_state(), failed("MongoDB did not answer in time.", None)),
                "The count failed: MongoDB did not answer in time."
            );
            let unparsed = drive(
                tool_step,
                "count_documents",
                json!({ "connection": "Local", "database": "shop", "collection": "orders", "filter": "{ a: " }),
                &Replies::default(),
                off_state(),
            );
            assert!(failure_of(&unparsed).starts_with("filter: "));
            let missing = drive(
                tool_step,
                "describe_collection",
                json!({ "connection": "Local", "database": "shop", "collection": "nope" }),
                &Replies::mongo(|request| (request.method == "listCollections").then(|| json!([]))),
                off_state(),
            );
            assert_eq!(failure_of(&missing), "shop.nope doesn't exist on Local: use list_collections.");
            let conversion: FailedReply = serde_json::from_value(conversion()).unwrap();
            assert_eq!(error_text(&conversion, false), MASKED);
            let redis: FailedReply =
                serde_json::from_value(json!({ "kind": "error", "message": "ERR wrong type" })).unwrap();
            assert_eq!(error_text(&redis, false), "ERR wrong type");
        }

        #[test]
        fn with_the_setting_on_gives_the_validators_pipelines_partial_filters_and_error_texts_in_full() {
            let state = || mcp_state(StateOptions::default());
            let options = answer_of(&call("collection_options", "orders", state(), null));
            assert!(options.contains("enum: [\"free\", \"pro\"], description: \"the plan\""));
            assert!(options.contains("pattern: \"^.+@example\\\\.com$\""));
            let view = answer_of(&call("collection_options", "paid", state(), null));
            assert!(view.contains("Pipeline: "));
            assert!(view.contains("status: \"paid\""));
            assert!(answer_of(&call("collection_stats", "paid", state(), nothing)).contains("status: \"paid\""));
            let stats = answer_of(&call("collection_stats", "orders", state(), |request| {
                (request.method == "aggregate")
                    .then(|| json!([{ "storageStats": { "count": 1, "size": 10, "storageSize": 10 } }]))
            }));
            assert!(stats.contains("status: \"active\""));
        }

        #[test]
        fn gives_the_worked_examples() {
            assert_eq!(
                validator_shape(&json!({
                    "$jsonSchema": { "required": ["plan"],
                                     "properties": { "plan": { "bsonType": "string", "enum": ["free", "pro"] } } },
                })),
                "{ $jsonSchema: { required: [\"plan\"], properties: { plan: { bsonType: \"string\", enum: ? } } } }"
            );
            assert_eq!(
                validator_shape(&json!({ "status": { "$in": ["a", "b"] }, "total": { "$gte": 0 } })),
                "{ status: { $in: ? }, total: { $gte: ? } }"
            );
            assert_eq!(pipeline_shape(&json!([{ "$match": { "status": "paid" } }])), "[ { $match: { status: ? } } ]");
            assert_eq!(shape_of(&json!({ "_id": 7 })), "{ _id: ? }");
        }

        #[test]
        fn writes_the_shapes_of_queries_and_commands_with_for_every_value() {
            assert_eq!(
                shape_of(&json!({ "status": "paid", "total": { "$gt": 100 } })),
                "{ status: ?, total: { $gt: ? } }"
            );
            assert_eq!(
                shape_of(&json!({ "$or": [{ "a": 1 }, { "b": { "$in": [1, 2] } }] })),
                "{ $or: [ { a: ? }, { b: { $in: ? } } ] }"
            );
            assert_eq!(shape_of(&json!({ "$set": { "email": "ada@example.com" } })), "{ $set: { email: ? } }");
            assert_eq!(command_shape(&["HSET", "user:1", "name", "Ada"]), "HSET ? ? ?");
        }

        /// The values of the four worked examples, none of which may reach the AI with the setting off.
        const WORKED_VALUES: [&str; 6] = ["$2b$10$N9qo8uLOickgx2ZMRZoMye", "$19.99", "4242", "users", "mario", "ada"];

        fn slow_update() -> Json {
            json!({ "$set": {
                "hash": "$2b$10$N9qo8uLOickgx2ZMRZoMye", "price": "$19.99", "copy": "$a.b", "all": "$$ROOT" } })
        }

        fn worked_projection() -> Json {
            json!({ "a": 1, "b": true, "c": { "$literal": 4242 }, "d": { "$cond": ["$x", 7, false] } })
        }

        fn without_worked_values(text: &str) {
            for value in WORKED_VALUES {
                assert!(!text.contains(value), "{value} in {text}");
            }
            assert!(!text.contains(", 7,"), "{text}");
        }

        #[test]
        fn gives_the_slow_update_and_the_projection_as_their_shapes_in_slow_queries() {
            let profile = |op: &str, millis: u32, command: Json| {
                json!({
                    "op": op, "ns": "shop.orders", "command": command, "millis": millis, "docsExamined": 10,
                    "keysExamined": 0, "nreturned": 1, "planSummary": "IXSCAN { _id: 1 }",
                    "ts": { "$date": { "$numberLong": "1763399000000" } },
                })
            };
            let profiles = json!([
                profile("update", 300, json!({ "q": { "_id": 7 }, "u": slow_update() })),
                profile(
                    "query",
                    200,
                    json!({ "find": "orders", "filter": { "name": "mario" }, "projection": worked_projection() })
                ),
            ]);
            let driven = drive(
                tool_step,
                "slow_queries",
                json!({ "connection": "Local", "database": "shop" }),
                &Replies::mongo(move |request| {
                    let profiler = request.arguments.first().is_some_and(|first| first.get("profile").is_some());
                    Some(if profiler {
                        json!({ "was": 2, "slowms": 100, "ok": 1 })
                    } else if request.method == "findOne" {
                        json!({ "_id": 1 })
                    } else {
                        profiles.clone()
                    })
                }),
                off_state(),
            );
            let text = answer_of(&driven);
            assert!(
                text.contains("update shop.orders: { _id: ? } · update { $set: { hash: ?, price: ?, copy: \"$a.b\", all: \"$$ROOT\" } }"),
                "{text}"
            );
            assert!(
                text.contains(
                    "find shop.orders: { name: ? } · project { a: 1, b: true, c: { $literal: ? }, d: { $cond: [\"$x\", ?, false] } }"
                ),
                "{text}"
            );
            without_worked_values(&text);
        }

        #[test]
        fn gives_a_command_the_server_cut_short_and_a_running_update_as_their_shapes_in_current_operations() {
            let op = |opid: u32, command: Json| {
                json!({ "opid": opid, "active": true, "op": "command", "ns": "shop.orders", "command": command,
                        "secs_running": 5, "microsecs_running": 5_000_000, "client": "127.0.0.1:5000" })
            };
            let ops = json!({ "inprog": [
                op(1, json!({ "$truncated": "{ insert: 'users', documents: [ { email: 'ada@example.com' } ] }" })),
                op(2, json!({ "update": "orders", "updates": [{ "q": { "_id": 7 }, "u": slow_update() }] })),
            ], "ok": 1 });
            let driven = drive(
                tool_step,
                "current_operations",
                json!({ "connection": "Local" }),
                &Replies::mongo(move |_| Some(ops.clone())),
                off_state(),
            );
            let text = answer_of(&driven);
            assert!(text.contains("{ $truncated: ? }"), "{text}");
            assert!(text.contains("hash: ?, price: ?, copy: \"$a.b\", all: \"$$ROOT\""), "{text}");
            without_worked_values(&text);
        }

        #[test]
        fn gives_the_worked_examples_as_the_shapes_index_advice_reads_from_the_monitor() {
            use crate::monitor::query_shape::query_shape;
            let parts = |value: Json| serde_json::from_value(value).unwrap_or_default();
            let update = query_shape("update", &parts(json!({ "filter": { "_id": 7 }, "update": slow_update() })));
            assert_eq!(update, "{ _id: ? } · update { $set: { hash: ?, price: ?, copy: \"$a.b\", all: \"$$ROOT\" } }");
            let find = query_shape("find", &parts(json!({ "projection": worked_projection() })));
            assert_eq!(find, "project { a: 1, b: true, c: { $literal: ? }, d: { $cond: [\"$x\", ?, false] } }");
        }

        fn saved_queries_reply() -> Json {
            json!({
                "connectionName": "Local",
                "folder": null,
                "mine": [{
                    "name": "By name",
                    "database": "shop",
                    "collection": "orders",
                    "at": 1_794_910_830_000.0,
                    "query": {
                        "kind": "find",
                        "filter": "{ name: \"mario\" }",
                        "sort": "{ name: 1, n: 4242 }",
                        "projection": "{ c: { $literal: 4242 }, h: \"$2b$10$N9qo8uLOickgx2ZMRZoMye\", p: \"$a.b\" }",
                        "collation": "{ locale: \"it\", strength: 1 }",
                        "hint": "by_name",
                    },
                }],
                "recent": [{
                    "database": "shop",
                    "collection": "orders",
                    "at": 1_794_910_840_000.0,
                    "query": { "kind": "find", "filter": "{ name: \"mario\" }", "hint": "{ name: 1 }" },
                }],
            })
        }

        fn saved_queries_text_with(state: AppState) -> String {
            let reply = saved_queries_reply();
            let replies = Replies {
                mongo: Some(Box::new(|_: &MongoRequest| Some(json!([{ "name": "orders", "type": "collection" }])))),
                app: Some(Box::new(move |_: &str, _: &Json| Some(reply.clone()))),
                ..Replies::default()
            };
            let args = json!({ "connection": "Local", "database": "shop", "collection": "orders" });
            answer_of(&drive(tool_step, "list_saved_queries", args, &replies, state))
        }

        #[test]
        fn gives_a_saved_query_s_filter_sort_and_projection_as_their_shapes_in_list_saved_queries() {
            let text = saved_queries_text_with(off_state());
            assert!(text.contains("  filter: { name: ? }"), "{text}");
            assert!(text.contains("  sort: { name: 1, n: ? }"), "{text}");
            assert!(text.contains("  projection: { c: { $literal: ? }, h: ?, p: \"$a.b\" }"), "{text}");
            without_worked_values(&text);
        }

        #[test]
        fn gives_a_saved_query_s_collation_as_its_shape_and_its_hint_by_name_as_a_question_mark() {
            let text = saved_queries_text_with(off_state());
            assert!(text.contains("  collation: { locale: ?, strength: 1 }"), "{text}");
            assert!(text.contains("  hint: ?\n"), "{text}");
            // A hint by the keys of an index is given as their shape.
            assert!(text.ends_with("  hint: { name: 1 }"), "{text}");
            assert!(!text.contains("\"it\"") && !text.contains("by_name"), "{text}");
            without_worked_values(&text);
        }

        #[test]
        fn gives_a_saved_query_s_collation_and_hint_as_they_were_saved_with_the_setting_on() {
            let text = saved_queries_text_with(mcp_state(StateOptions::default()));
            assert!(text.contains("  collation: { locale: \"it\", strength: 1 }\n  hint: by_name"), "{text}");
            assert!(text.contains("  filter: { name: \"mario\" }"), "{text}");
        }

        #[test]
        fn takes_the_values_out_of_a_title_of_the_undo_history() {
            assert_eq!(title_without_values("Delete document ObjectId(\"65f1…a2c\")"), "Delete document");
        }
    }
}
