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

        #[test]
        fn takes_the_values_out_of_a_title_of_the_undo_history() {
            assert_eq!(title_without_values("Delete document ObjectId(\"65f1…a2c\")"), "Delete document");
        }
    }
}
