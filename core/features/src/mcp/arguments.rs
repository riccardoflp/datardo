//! Ported from `src/features/mcp/arguments.ts`
//! Feature: mcp.arguments
//!
//! How every tool reads its arguments: the connection by id or by name, for its engine, connected as opening it would;
//! the database and the collection, which must exist and must not be a `system.*` collection or the oplog; a filter
//! and a projection without an operator that runs JavaScript on the server (`tool::query`); a Redis database and a
//! key; strings, whole numbers, switches, times, resume tokens, lists and names of a fixed set, each with the sentence
//! the model sees when it is wrong. A wrong argument is the tool's `Stop::Problem`.

use super::tool::mongo::{MongoPlace, list_of, mongo_call, record_of};
use super::tool::program::{ToolResult, ToolSession, problem, reply_at};
use super::tool::redis::key_bytes;
use super::tool::system_collections::{
    is_oplog_collection, is_system_collection, oplog_sentence, system_collection_sentence,
};
use super::types::{MCP_ACTIONS, ToolArguments};
use crate::query::mongosh::ejson::json_object;
use crate::query::parse::parsed_value;
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::engine_request::EngineName;
use datardo_shared::js::date_parse;
use datardo_shared::js::json_text;
use datardo_shared::js::{is_integer, string_to_number};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::connection_state;
use datardo_shared::text_units::{is_js_space, js_number_text, js_trim};
use serde_json::json;

/// Feature: mcp.arguments — the connection `connection` names: by id first, else by name in any case. A name used
/// twice is refused with the ids to choose from; an unknown one with the names there are.
///
/// # Errors
/// `Stop::Problem` for a name used twice, an unknown one, or an argument that is not a string.
pub fn tool_target<'a>(args: &ToolArguments, connections: &'a [ConnectionView]) -> ToolResult<&'a ConnectionView> {
    let key = string_arg(args, "connection")?.unwrap_or_default();
    if let Some(by_id) = connections.iter().find(|each| each.saved.id.as_str() == key) {
        return Ok(by_id);
    }
    let lower = key.to_lowercase();
    let by_name: Vec<&ConnectionView> =
        connections.iter().filter(|each| each.saved.name.to_lowercase() == lower).collect();
    if let [only] = by_name.as_slice() {
        return Ok(only);
    }
    if by_name.len() > 1 {
        let ids: Vec<&str> = by_name.iter().map(|each| each.saved.id.as_str()).collect();
        return Err(problem(format!("More than one connection is named \"{key}\": use the id ({}).", ids.join(", "))));
    }
    let names: Vec<&str> = connections.iter().map(|each| each.saved.name.as_str()).collect();
    let names = names.join(", ");
    Err(problem(format!("No connection \"{key}\". Connections: {}.", if names.is_empty() { "none" } else { &names })))
}

/// The sentence for a tool of one engine given a connection of the other.
#[must_use]
pub fn other_engine_sentence(connection: &ConnectionView) -> String {
    let name = &connection.saved.name;
    if connection.saved.engine == EngineName::Redis {
        format!("{name} is a Redis connection: use the redis_ tools (redis_scan_keys, redis_key_details).")
    } else {
        format!(
            "{name} is a MongoDB connection: use list_databases, list_collections and the other tools without redis_."
        )
    }
}

/// The connection of a tool for one engine, connected: one of the other engine is refused before anything is sent;
/// one that is not connected is connected as opening it in the window would, without a dialog, and refused when only
/// the user can connect it.
///
/// # Errors
/// `Stop::Problem` for a connection unknown, of the other engine or that only the user can connect;
/// `Stop::Waiting` while connecting.
pub fn tool_connection(session: &mut ToolSession<'_>, engine: EngineName) -> ToolResult<ConnectionView> {
    let context = session.context;
    let connection = tool_target(session.args, &context.state.connections.saved)?;
    if connection.saved.engine != engine {
        return Err(problem(other_engine_sentence(connection)));
    }
    connect_if_needed(session, connection)?;
    Ok(connection.clone())
}

/// Connects the connection when it is not connected; refused when only the user can connect it.
///
/// # Errors
/// `Stop::Problem` when only the user can connect it; `Stop::Waiting` while connecting.
pub fn connect_if_needed(session: &mut ToolSession<'_>, connection: &ConnectionView) -> ToolResult<()> {
    if connection_state(&session.context.state.connections, &connection.saved.id) == ConnectionStateName::Connected {
        return Ok(());
    }
    let reply = session.app(MCP_ACTIONS.connect, json!({ "connection": connection.saved.id.as_str() }))?;
    if reply.as_ref().and_then(Json::as_str) != Some("connected") {
        return Err(problem(format!(
            "{} is not connected and needs the user to connect it in Datardo.",
            connection.saved.name
        )));
    }
    Ok(())
}

/// A required string argument (the protocol has refused it when absent): trimmed.
///
/// # Errors
/// `Stop::Problem` when it is missing, empty or not a string.
pub fn required_arg(args: &ToolArguments, key: &str) -> ToolResult<String> {
    string_arg(args, key)?.ok_or_else(|| problem(format!("Missing argument: {key}.")))
}

/// A MongoDB collection named by `database` and `collection`, checked to exist with `listCollections`.
#[derive(Clone, PartialEq, Debug)]
pub struct CollectionArgs {
    /// The connection.
    pub connection: ConnectionView,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// Its entry of `listCollections`: its type (`collection`, `view`, `timeseries`) and its options.
    pub entry: JsonObject,
}

/// A `system.*` collection named by the assistant is refused in every database, by every tool that takes a collection,
/// whatever `datardo.mcp.readData` says, before anything is sent: `admin.system.users is a system collection: …`; and
/// so is the oplog of `local`, which holds the writes to them: `local.oplog.rs is the oplog: …`.
///
/// # Errors
/// `Stop::Problem` for a `system.*` collection or the oplog.
pub fn refuse_system_collection(database: &str, collection: &str) -> ToolResult<()> {
    if is_system_collection(collection) {
        return Err(problem(system_collection_sentence(database, collection)));
    }
    if database == "local" && is_oplog_collection(collection) {
        return Err(problem(oplog_sentence(database, collection)));
    }
    Ok(())
}

/// The collection of a MongoDB tool, which must exist: `<database>.<collection> doesn't exist on <connection>: …`; a
/// `system.*` collection is refused before the connection is even connected.
///
/// # Errors
/// `Stop::Problem` for a wrong argument or a collection that does not exist; `Stop::Waiting` while reading.
pub fn collection_args(session: &mut ToolSession<'_>) -> ToolResult<CollectionArgs> {
    let database = required_arg(session.args, "database")?;
    let collection = required_arg(session.args, "collection")?;
    refuse_system_collection(&database, &collection)?;
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let place = MongoPlace::database(&connection.saved.id, &database);
    let replies = session.send(vec![mongo_call(
        &place,
        "listCollections",
        vec![json!({ "name": collection }), json!({})],
        None,
    )])?;
    let Some(entry) = list_of(Some(reply_at(&replies, 0))).first() else {
        return Err(problem(format!(
            "{database}.{collection} doesn't exist on {}: use list_collections.",
            connection.saved.name
        )));
    };
    let entry = record_of(Some(entry));
    Ok(CollectionArgs { connection, database, collection, entry })
}

/// The database and the collection a tool may be given, each optional.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct DatabaseAndCollection {
    /// The database.
    pub database: Option<String>,
    /// The collection, only with its database.
    pub collection: Option<String>,
}

/// `collection` without `database` is refused, and so is a `system.*` collection.
///
/// # Errors
/// `Stop::Problem` for a collection without its database, a `system.*` one, or an argument that is not a string.
pub fn database_and_collection(args: &ToolArguments) -> ToolResult<DatabaseAndCollection> {
    let database = string_arg(args, "database")?;
    let collection = string_arg(args, "collection")?;
    if collection.is_some() && database.is_none() {
        return Err(problem("collection needs database."));
    }
    if let (Some(database), Some(collection)) = (&database, &collection) {
        refuse_system_collection(database, collection)?;
    }
    Ok(DatabaseAndCollection { database, collection })
}

/// The database of a Redis connection's string (`redis://cache/2` → 2), else 0: `/^rediss?:\/\/[^/]*\/(\d+)/u`.
#[must_use]
pub fn connection_database(connection: &ConnectionView) -> f64 {
    let address = connection.address.as_deref().unwrap_or_default();
    let Some(rest) = address.strip_prefix("rediss://").or_else(|| address.strip_prefix("redis://")) else {
        return 0.0;
    };
    let Some((_, path)) = rest.split_once('/') else {
        return 0.0;
    };
    let digits: String = path.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() { 0.0 } else { string_to_number(&digits) }
}

/// The largest whole number a JavaScript number holds exactly (`Number.MAX_SAFE_INTEGER`).
pub const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// The Redis database `database` names, a whole number; left out, the connection string's, else 0.
///
/// # Errors
/// `Stop::Problem` for a number that is not whole or not within 0 and [`MAX_SAFE_INTEGER`].
pub fn redis_database_arg(args: &ToolArguments, connection: &ConnectionView) -> ToolResult<f64> {
    int_arg(args, "database", [connection_database(connection), 0.0, MAX_SAFE_INTEGER])
}

/// The key `key` names, `\x` and two hexadecimal digits for each byte that is not UTF-8, `\\` for a backslash.
///
/// # Errors
/// `Stop::Problem` when it is missing or not a string.
pub fn key_arg(args: &ToolArguments) -> ToolResult<Vec<u8>> {
    Ok(key_bytes(&required_arg(args, "key")?))
}

/// A value of the arguments that is absent: missing or `null`.
fn absent(value: Option<&Json>) -> bool {
    value.is_none_or(Json::is_null)
}

/// An absent value, or the empty string.
fn absent_or_empty(value: Option<&Json>) -> bool {
    absent(value) || value.and_then(Json::as_str) == Some("")
}

/// A string argument, trimmed; `None` when absent or empty; anything else is refused.
///
/// # Errors
/// `Stop::Problem` for a value that is not a string.
pub fn string_arg(args: &ToolArguments, key: &str) -> ToolResult<Option<String>> {
    let value = args.get(key);
    if absent(value) {
        return Ok(None);
    }
    let Some(Json::String(value)) = value else {
        return Err(problem(format!("{key} must be a string.")));
    };
    let trimmed = js_trim(value);
    Ok(if trimmed.is_empty() { None } else { Some(trimmed.to_owned()) })
}

/// The default of a whole number, and its bounds: `[20, 1, 100]`.
pub type IntBounds = [f64; 3];

/// Whether a text is `/^\s*-?\d+\s*$/u`: digits, a minus before them, white space around.
fn is_digits(text: &str) -> bool {
    let inner = text.trim_matches(is_js_space);
    let digits = inner.strip_prefix('-').unwrap_or(inner);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// A whole number, as a number or digits, between the bounds; the default when absent. A JavaScript number.
///
/// # Errors
/// `Stop::Problem` for a value that is not a whole number, or one out of the bounds.
pub fn int_arg(args: &ToolArguments, key: &str, [otherwise, lowest, highest]: IntBounds) -> ToolResult<f64> {
    let value = args.get(key);
    if absent_or_empty(value) {
        return Ok(otherwise);
    }
    let number = match value {
        Some(Json::String(text)) if is_digits(text) => Some(string_to_number(text)),
        Some(Json::Number(number)) => number.as_f64(),
        _ => None,
    };
    let Some(number) = number.filter(|number| is_integer(*number)) else {
        return Err(problem(format!("{key} must be a whole number.")));
    };
    if number < lowest || number > highest {
        return Err(problem(format!(
            "{key} must be between {} and {}.",
            js_number_text(lowest),
            js_number_text(highest)
        )));
    }
    Ok(number)
}

/// A switch: `true` or `false`; the default when absent.
///
/// # Errors
/// `Stop::Problem` for a value that is not a boolean.
pub fn bool_arg(args: &ToolArguments, key: &str, otherwise: bool) -> ToolResult<bool> {
    let value = args.get(key);
    if absent(value) {
        return Ok(otherwise);
    }
    match value {
        Some(Json::Bool(flag)) => Ok(*flag),
        _ => Err(problem(format!("{key} must be true or false."))),
    }
}

/// The milliseconds of a unit of a time ago; a letter the regular expression matches in any case (with `iu`, `ſ` is
/// an `s`) but that `units` does not name counts for 0, as in TypeScript.
fn unit_of(letter: char) -> Option<f64> {
    match letter {
        's' | 'S' => Some(1000.0),
        'm' | 'M' => Some(60_000.0),
        'h' | 'H' => Some(3_600_000.0),
        'd' | 'D' => Some(86_400_000.0),
        'w' | 'W' => Some(604_800_000.0),
        'ſ' => Some(0.0),
        _ => None,
    }
}

/// `/^(\d+(?:\.\d+)?)\s*([smhdw])$/iu`: the number and the milliseconds of its unit.
fn time_ago(text: &str) -> Option<(f64, f64)> {
    let mut characters = text.chars();
    let unit = unit_of(characters.next_back()?)?;
    let number = characters.as_str().trim_end_matches(is_js_space);
    let (whole, fraction) = number.split_once('.').unwrap_or((number, "0"));
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    (digits(whole) && digits(fraction)).then(|| (string_to_number(number), unit))
}

/// Whether a text starts `/^\d{4}-\d{2}-\d{2}/u`.
fn starts_with_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 10
        && bytes
            .iter()
            .take(10)
            .enumerate()
            .all(|(index, byte)| if index == 4 || index == 7 { *byte == b'-' } else { byte.is_ascii_digit() })
}

/// A time, `since` or `until`: an ISO date, or a time ago (`90s`, `15m`, `2h`, `1d`, `1w`) before `now`.
///
/// # Errors
/// `Stop::Problem` for a text that is neither.
pub fn time_arg(value: &str, key: &str, now: f64) -> ToolResult<f64> {
    let trimmed = js_trim(value);
    if let Some((number, unit)) = time_ago(trimmed) {
        return Ok(now - number * unit);
    }
    let at = if starts_with_date(trimmed) { date_parse(trimmed) } else { f64::NAN };
    if at.is_nan() {
        return Err(problem(format!(
            "{key} must be an ISO date (e.g. 2024-05-01T10:00:00Z) or a time ago like \"15m\", \"2h\", \"1d\"."
        )));
    }
    Ok(at)
}

const TOKEN_SENTENCE: &str =
    "resumeAfter must be the resume token returned by watch_changes: its _data string (hex), or { _data: \"…\" }.";

/// A resume token: `{ _data: "…" }`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ResumeToken {
    /// Its hexadecimal `_data`.
    pub data: String,
}

impl ResumeToken {
    /// The token as the server takes it: `{ _data: "…" }`.
    #[must_use]
    pub fn json(&self) -> Json {
        json!({ "_data": self.data })
    }
}

/// A resume token: its hex `_data`, `{ _data: "…" }` as text, or that object; `None` when absent.
///
/// # Errors
/// `Stop::Problem` for anything else.
pub fn resume_token(value: Option<&Json>) -> ToolResult<Option<ResumeToken>> {
    if absent_or_empty(value) {
        return Ok(None);
    }
    match token_data(value) {
        Some(Json::String(data)) if !data.is_empty() && data.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            Ok(Some(ResumeToken { data }))
        }
        _ => Err(problem(TOKEN_SENTENCE)),
    }
}

fn token_data(value: Option<&Json>) -> Option<Json> {
    let Some(Json::String(value)) = value else {
        return record_of(value).get("_data").cloned();
    };
    let text = js_trim(value);
    if !text.starts_with('{') {
        return Some(Json::String(text.to_owned()));
    }
    let zeros = || "0".repeat(24);
    match parsed_value(text, 0.0, &zeros) {
        Ok(parsed) => json_object(Some(&parsed)).and_then(|object| object.get("_data")).cloned(),
        Err(_) => None,
    }
}

/// A list of names: an array or a comma-separated string, each one of `allowed`; empty when absent.
///
/// # Errors
/// `Stop::Problem` naming the names that are not allowed.
pub fn list_arg(args: &ToolArguments, key: &str, allowed: &[&str]) -> ToolResult<Vec<String>> {
    let value = args.get(key);
    if absent_or_empty(value) {
        return Ok(vec![]);
    }
    let Some(value) = value else {
        return Ok(vec![]);
    };
    let items: Vec<String> = match value {
        Json::Array(listed) => listed
            .iter()
            .map(|each| match each {
                Json::String(text) => text.clone(),
                other => json_text(other),
            })
            .collect(),
        Json::String(text) => text.split(',').map(str::to_owned).collect(),
        other => vec![json_text(other)],
    };
    let names: Vec<String> =
        items.iter().map(|each| js_trim(each).to_owned()).filter(|each| !each.is_empty()).collect();
    let wrong: Vec<&str> = names.iter().map(String::as_str).filter(|each| !allowed.contains(each)).collect();
    if !wrong.is_empty() {
        return Err(problem(format!("{key}: unknown {}. Use {}.", wrong.join(", "), allowed.join(", "))));
    }
    Ok(names)
}

/// One of a fixed set of names (`type`, `section`, `source`); `None` when absent.
///
/// # Errors
/// `Stop::Problem` for a name not in the set, or a value that is not a string.
pub fn one_of_arg<'a>(args: &ToolArguments, key: &str, names: &[&'a str]) -> ToolResult<Option<&'a str>> {
    let Some(value) = string_arg(args, key)? else {
        return Ok(None);
    };
    match names.iter().find(|name| **name == value) {
        Some(name) => Ok(Some(*name)),
        None => Err(problem(format!("{key} must be one of {}.", names.join(", ")))),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_arguments {
        use super::super::*;
        use crate::connection::testing::mongo_connection;
        use crate::mcp::testing::{
            AppAsked, NOW, Replies, StateOptions, answer_of, cache, drive, failure_of, local, mcp_state, tool_step,
        };
        use crate::mcp::tool::program::Stop;
        use std::fmt::Debug;

        fn problem_of<T: Debug>(result: ToolResult<T>) -> String {
            match result {
                Err(Stop::Problem(message)) => message,
                other => panic!("Expected a refusal, got {other:?}"),
            }
        }

        fn args(value: Json) -> ToolArguments {
            value.as_object().cloned().unwrap()
        }

        #[test]
        fn finds_a_connection_by_id_before_its_name_and_by_name_in_any_case() {
            let named = mongo_connection(&json!({ "id": "c-other", "name": "c-local" }));
            let connections = [named, local()];
            assert_eq!(tool_target(&args(json!({ "connection": "c-local" })), &connections).unwrap(), &local());
            assert_eq!(tool_target(&args(json!({ "connection": "LOCAL" })), &connections).unwrap(), &local());
        }

        #[test]
        fn refuses_a_name_used_twice_with_the_ids_to_choose_from() {
            let twin = mongo_connection(&json!({ "id": "c-twin", "name": "Local" }));
            assert_eq!(
                problem_of(tool_target(&args(json!({ "connection": "Local" })), &[local(), twin])),
                "More than one connection is named \"Local\": use the id (c-local, c-twin)."
            );
        }

        #[test]
        fn refuses_an_unknown_name_with_the_names_there_are_or_none() {
            let test = mongo_connection(&json!({ "name": "test" }));
            assert_eq!(
                problem_of(tool_target(&args(json!({ "connection": "nope" })), &[test])),
                "No connection \"nope\". Connections: test."
            );
            assert_eq!(
                problem_of(tool_target(&args(json!({ "connection": "nope" })), &[])),
                "No connection \"nope\". Connections: none."
            );
        }

        #[test]
        fn reads_a_time_ago_or_an_iso_date_and_refuses_anything_else() {
            assert_eq!(time_arg("15m", "since", NOW).unwrap(), NOW - 15.0 * 60_000.0);
            assert_eq!(time_arg("2024-05-01T10:00:00Z", "since", NOW).unwrap(), date_parse("2024-05-01T10:00:00Z"));
            assert_eq!(
                problem_of(time_arg("yesterday", "since", NOW)),
                "since must be an ISO date (e.g. 2024-05-01T10:00:00Z) or a time ago like \"15m\", \"2h\", \"1d\"."
            );
        }

        #[test]
        fn reads_a_resume_token_in_each_of_its_forms() {
            let token = |value: Json| resume_token(Some(&value)).unwrap().map(|token| token.json());
            assert_eq!(token(json!("{ _data: \"82AB\" }")), Some(json!({ "_data": "82AB" })));
            assert_eq!(token(json!("82AB")), Some(json!({ "_data": "82AB" })));
            assert_eq!(token(json!({ "_data": "82AB" })), Some(json!({ "_data": "82AB" })));
            assert_eq!(resume_token(None).unwrap(), None);
            assert_eq!(
                problem_of(resume_token(Some(&json!("not a token")))),
                "resumeAfter must be the resume token returned by watch_changes: its _data string (hex), or { _data: \"…\" }."
            );
        }

        #[test]
        fn reads_whole_numbers_given_as_numbers_or_digits_within_their_range() {
            assert_eq!(int_arg(&args(json!({ "limit": "5" })), "limit", [20.0, 1.0, 100.0]).unwrap(), 5.0);
            assert_eq!(int_arg(&args(json!({})), "limit", [20.0, 1.0, 100.0]).unwrap(), 20.0);
            assert_eq!(
                problem_of(int_arg(&args(json!({ "limit": 500 })), "limit", [20.0, 1.0, 100.0])),
                "limit must be between 1 and 100."
            );
            assert_eq!(
                problem_of(int_arg(&args(json!({ "limit": 1.5 })), "limit", [20.0, 1.0, 100.0])),
                "limit must be a whole number."
            );
        }

        #[test]
        fn reads_strings_switches_lists_and_names_of_a_fixed_set() {
            assert_eq!(string_arg(&args(json!({ "name": "  x " })), "name").unwrap(), Some("x".to_owned()));
            assert_eq!(string_arg(&args(json!({ "name": "" })), "name").unwrap(), None);
            assert_eq!(problem_of(string_arg(&args(json!({ "name": 3 })), "name")), "name must be a string.");
            assert_eq!(
                problem_of(bool_arg(&args(json!({ "exact": "yes" })), "exact", false)),
                "exact must be true or false."
            );
            assert_eq!(
                list_arg(&args(json!({ "operations": "insert, update" })), "operations", &["insert", "update"])
                    .unwrap(),
                vec!["insert", "update"]
            );
            assert_eq!(
                problem_of(list_arg(&args(json!({ "operations": ["drop"] })), "operations", &["insert", "update"])),
                "operations: unknown drop. Use insert, update."
            );
            assert_eq!(
                problem_of(one_of_arg(&args(json!({ "source": "disk" })), "source", &["auto", "log"])),
                "source must be one of auto, log."
            );
        }

        #[test]
        fn refuses_a_tool_of_the_other_engine_before_anything_is_sent() {
            let mongo = drive(
                tool_step,
                "find_documents",
                json!({ "connection": "Cache local", "database": "shop", "collection": "orders" }),
                &Replies::default(),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(
                failure_of(&mongo),
                "Cache local is a Redis connection: use the redis_ tools (redis_scan_keys, redis_key_details)."
            );
            assert!(mongo.sent.is_empty());
            let redis = drive(
                tool_step,
                "redis_scan_keys",
                json!({ "connection": "Local" }),
                &Replies::default(),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(
                failure_of(&redis),
                "Local is a MongoDB connection: use list_databases, list_collections and the other tools without redis_."
            );
            assert!(redis.sent.is_empty());
        }

        #[test]
        fn refuses_a_redis_database_the_server_does_not_have() {
            let driven = drive(
                tool_step,
                "redis_key_details",
                json!({ "connection": "Cache local", "database": 16, "key": "orders:42" }),
                &Replies::redis(|_, _| Some(json!({ "kind": "error", "message": "ERR DB index is out of range" }))),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(failure_of(&driven), format!("{} has no database 16.", cache().saved.name));
        }

        #[test]
        fn refuses_a_system_collection_in_every_tool_that_takes_a_collection_on_and_off_and_sends_nothing() {
            let tools = [
                "describe_collection",
                "find_documents",
                "aggregate",
                "count_documents",
                "distinct_values",
                "describe_relations",
                "collection_options",
                "explain_query",
                "index_advice",
                "collection_stats",
                "watch_changes",
                "write_history",
                "redis_oplog_status",
                "open_query",
                "open_aggregation",
                "open_search",
                "open_watch",
                "open_explain",
            ];
            for read_data in [true, false] {
                for tool in tools {
                    for (database, collection) in
                        [("admin", "system.users"), ("shop", "system.profile"), ("shop", "system.views")]
                    {
                        let settings = Some(json!({ "datardo.mcp.readData": read_data }));
                        let state = mcp_state(StateOptions { settings, ..StateOptions::default() });
                        let args = json!({
                            "connection": "Local",
                            "database": database,
                            "collection": collection,
                            "pipeline": "[ { $match: {} } ]",
                            "field": "name",
                            "query": "ada",
                            "text": "ada",
                        });
                        let driven = drive(tool_step, tool, args, &Replies::default(), state);
                        assert_eq!(
                            failure_of(&driven),
                            format!(
                                "{database}.{collection} is a system collection: Datardo's MCP server doesn't read the system.* collections (users, profiler, views…)."
                            ),
                            "{tool} {collection}"
                        );
                        assert!(driven.sent.is_empty(), "{tool}");
                        assert!(driven.apps.is_empty(), "{tool}");
                    }
                }
            }
        }

        #[test]
        fn refuses_the_oplog_in_every_tool_that_takes_a_collection_on_and_off_and_sends_nothing() {
            let tools = [
                "describe_collection",
                "find_documents",
                "aggregate",
                "count_documents",
                "distinct_values",
                "describe_relations",
                "collection_options",
                "explain_query",
                "index_advice",
                "collection_stats",
                "watch_changes",
                "write_history",
                "redis_oplog_status",
                "open_query",
                "open_aggregation",
                "open_search",
                "open_watch",
                "open_explain",
            ];
            for read_data in [true, false] {
                for tool in tools {
                    for collection in ["oplog.rs", "oplog.$main"] {
                        let settings = Some(json!({ "datardo.mcp.readData": read_data }));
                        let state = mcp_state(StateOptions { settings, ..StateOptions::default() });
                        let args = json!({
                            "connection": "Local",
                            "database": "local",
                            "collection": collection,
                            "pipeline": "[ { $match: {} } ]",
                            "field": "name",
                            "text": "ada",
                        });
                        let driven = drive(tool_step, tool, args, &Replies::default(), state);
                        assert_eq!(
                            failure_of(&driven),
                            format!(
                                "local.{collection} is the oplog: Datardo's MCP server doesn't read it as a collection (write_history and watch_changes give the writes)."
                            ),
                            "{tool} {collection}"
                        );
                        assert!(driven.sent.is_empty(), "{tool}");
                        assert!(driven.apps.is_empty(), "{tool}");
                    }
                }
            }
        }

        #[test]
        fn takes_a_collection_named_oplog_rs_in_another_database_than_local() {
            let driven = drive(
                tool_step,
                "find_documents",
                json!({ "connection": "Local", "database": "shop", "collection": "oplog.rs" }),
                &Replies::mongo(|_| Some(json!([]))),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(failure_of(&driven), "shop.oplog.rs doesn't exist on Local: use list_collections.");
        }

        #[test]
        fn refuses_a_filter_or_a_projection_that_runs_javascript_on_the_server_at_any_depth_and_sends_nothing() {
            let tools =
                ["find_documents", "count_documents", "distinct_values", "explain_query", "open_query", "open_explain"];
            let queries = [
                (json!({ "filter": "{ $where: \"sleep(100) || true\" }" }), "$where"),
                (json!({ "filter": "{ $expr: { $function: { body: \"…\", args: [], lang: \"js\" } } }" }), "$function"),
                (json!({ "filter": "{ $and: [ { a: 1 }, { $or: [ { $where: \"true\" } ] } ] }" }), "$where"),
                (json!({ "projection": "{ v: { $function: { body: \"…\", args: [], lang: \"js\" } } }" }), "$function"),
                (json!({ "projection": "{ v: { $accumulator: {} } }" }), "$accumulator"),
            ];
            for read_data in [true, false] {
                for tool in tools {
                    for (query, operator) in &queries {
                        let settings = Some(json!({ "datardo.mcp.readData": read_data }));
                        let state = mcp_state(StateOptions { settings, ..StateOptions::default() });
                        let mut args = json!({
                            "connection": "Local",
                            "database": "shop",
                            "collection": "orders",
                            "field": "name",
                        });
                        args.as_object_mut().unwrap().extend(query.as_object().cloned().unwrap());
                        let driven = drive(tool_step, tool, args, &Replies::default(), state);
                        assert_eq!(
                            failure_of(&driven),
                            format!(
                                "{operator} runs JavaScript on the server: Datardo's MCP server only runs plain reads."
                            ),
                            "{tool} {query}"
                        );
                        assert!(driven.sent.is_empty(), "{tool}");
                        assert!(driven.apps.is_empty(), "{tool}");
                    }
                }
            }
        }

        #[test]
        fn refuses_a_filter_of_watch_changes_that_runs_javascript_on_the_server() {
            let driven = drive(
                tool_step,
                "watch_changes",
                json!({ "connection": "Local", "filter": "{ $expr: { $function: { body: \"…\", args: [] } } }" }),
                &Replies::default(),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(
                failure_of(&driven),
                "$function runs JavaScript on the server: Datardo's MCP server only runs plain reads."
            );
            assert!(driven.sent.is_empty());
        }

        #[test]
        fn refuses_a_collection_that_does_not_exist_and_a_collection_without_its_database() {
            let missing = drive(
                tool_step,
                "find_documents",
                json!({ "connection": "Local", "database": "shop", "collection": "nope" }),
                &Replies::mongo(|_| Some(json!([]))),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(failure_of(&missing), "shop.nope doesn't exist on Local: use list_collections.");
            let no_database = drive(
                tool_step,
                "watch_changes",
                json!({ "connection": "Local", "collection": "orders" }),
                &Replies::default(),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(failure_of(&no_database), "collection needs database.");
        }

        #[test]
        fn connects_a_connection_that_is_not_connected_and_refuses_one_only_the_user_can_connect_without_a_dialog() {
            let state = || mcp_state(StateOptions { connected: Some(false), ..StateOptions::default() });
            let replies = Replies {
                app: Some(Box::new(|action: &str, _: &Json| {
                    Some(if action == "mcp.connect" { json!("connected") } else { Json::Null })
                })),
                mongo: Some(Box::new(|_| {
                    Some(json!({ "databases": [{ "name": "shop", "sizeOnDisk": 1024 }], "ok": 1 }))
                })),
                redis: None,
            };
            let connects = drive(tool_step, "list_databases", json!({ "connection": "Local" }), &replies, state());
            assert_eq!(
                connects.apps,
                vec![AppAsked { action: "mcp.connect".to_owned(), args: json!({ "connection": "c-local" }) }]
            );
            assert!(answer_of(&connects).contains("shop"));
            let refused = drive(
                tool_step,
                "list_databases",
                json!({ "connection": "Local" }),
                &Replies::app(|_, _| Some(json!("needs-the-user"))),
                state(),
            );
            assert_eq!(failure_of(&refused), "Local is not connected and needs the user to connect it in Datardo.");
        }
    }
}
