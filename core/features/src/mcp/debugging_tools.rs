//! Ported from `src/features/mcp/debugging-tools.ts`
//! Feature: mcp.debugging-tools
//!
//! Follow what an application writes: the changes to MongoDB as they happen (`watch_changes`), the recent writes the
//! oplog keeps (`write_history`), and the writes made from Datardo itself, to documents and to keys, with what was
//! there before (`datardo_writes`, `datardo_write_details`). None writes: the change stream is closed before the
//! answer, the oplog is only read, and the undo history is only read, never undone.
//!
//! A change stream is read through the engine method `watch` (`WatchReply` of `tool/watch.ts`), which the MongoDB engine
//! must carry out: `runCommand` cannot follow a cursor, whose `getMore` must run in the session that opened it.

use super::arguments::{
    database_and_collection, int_arg, list_arg, required_arg, string_arg, time_arg, tool_connection, tool_target,
};
use super::output_limits::{ITEMS_ROOM, counted, fitted_items};
use super::read_data::mcp_settings;
use super::tool::changes::CHANGE_EVENTS;
use super::tool::changes::{
    OPLOG_OPERATIONS, WritesWhere, iso_text, oplog_auth_sentence, oplog_row_text, span_text, time_of,
    transaction_heading, writes_filter,
};
use super::tool::deployment::{DeploymentKind, code_of, deployment_of, not_authorized};
use super::tool::mongo::{MongoPlace, list_of, mongo_call, record_of, text_in, utc_text};
use super::tool::program::{ToolResult, ToolSession, problem, reply_at, reply_or_problem};
use super::tool::query::mongosh_object;
use super::tool::schemas::{
    ToolDeclaration, ToolGroupOf, boolean_prop, connection_prop, end_of, filter_prop, group_of, integer_prop,
    names_list_prop, step_in, string_prop,
};
use super::tool::system_collections::is_system_collection;
use super::tool::undo_writes::{UndoEntry, UndoWriteReply, entry_text, history_notes, kept_text};
use super::tool::watch::{scope_text, watch_changes};
use super::types::{MCP_ACTIONS, PropertySchema, ToolArguments, ToolCall, ToolEnd, ToolGroup, ToolStep, failed_reply};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Context, Failure};
use datardo_shared::js::{date_parse, js_entries, js_number_text};
use datardo_shared::json::{Json, JsonObject, js_number};
use serde_json::json;
use std::cmp::Ordering;

/// What `write_history` was asked.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct HistoryArgs {
    /// Only this database.
    pub database: Option<String>,
    /// Only this collection.
    pub collection: Option<String>,
    /// The `_id` as it was given.
    pub id_text: Option<String>,
    /// The `_id`.
    pub id: Option<Json>,
    /// Only these operations: `insert`, `update`, `delete`, `command`.
    pub operations: Vec<String>,
    /// From this time, in milliseconds.
    pub since: Option<f64>,
    /// Up to this time, in milliseconds.
    pub until: Option<f64>,
    /// How many operations.
    pub limit: f64,
}

fn operation_names() -> Vec<&'static str> {
    OPLOG_OPERATIONS.iter().map(|(name, _)| *name).collect()
}

fn history_args(session: &ToolSession<'_>) -> ToolResult<HistoryArgs> {
    let (args, now) = (session.args, session.context.now);
    let since = string_arg(args, "since")?.map(|text| time_arg(&text, "since", now)).transpose()?;
    let until = string_arg(args, "until")?.map(|text| time_arg(&text, "until", now)).transpose()?;
    if let (Some(since), Some(until)) = (since, until)
        && since > until
    {
        return Err(problem("since is after until."));
    }
    let id_text = string_arg(args, "id")?;
    let id = match &id_text {
        None => None,
        Some(text) => {
            let mut wrapped = ToolArguments::new();
            wrapped.insert("v".to_owned(), Json::String(format!("{{ v: {text} }}")));
            let id = mongosh_object(&wrapped, "v", now)?.and_then(|object| object.get("v").cloned());
            if id.is_none() {
                return Err(problem(
                    "id must be a value in mongosh syntax: ObjectId(\"…\"), \"abc\", 42, UUID(\"…\").",
                ));
            }
            id
        }
    };
    let place = database_and_collection(args)?;
    Ok(HistoryArgs {
        database: place.database,
        collection: place.collection,
        id_text,
        id,
        operations: list_arg(args, "operations", &operation_names())?,
        since,
        until,
        limit: int_arg(args, "limit", [50.0, 1.0, 500.0])?,
    })
}

/// A namespace of a `system.*` collection, in any database.
const SYSTEM_NAMESPACE: &str = "^[^.]*\\.system\\.";

/// The filter of `write_history`, with its times, without the writes to the `system.*` collections.
#[must_use]
pub fn history_filter(asked: &HistoryArgs) -> Json {
    let names: Vec<&str> = if asked.operations.is_empty() {
        operation_names()
    } else {
        asked.operations.iter().map(String::as_str).collect()
    };
    let codes: Vec<&str> = names
        .iter()
        .map(|each| OPLOG_OPERATIONS.iter().find(|(name, _)| name == each).map_or(*each, |(_, code)| *code))
        .collect();
    let place =
        WritesWhere { database: asked.database.clone(), collection: asked.collection.clone(), id: asked.id.clone() };
    let mut filter = record_of(Some(&writes_filter(&codes, &place)));
    let mut ts = JsonObject::new();
    if let Some(since) = asked.since {
        ts.insert("$gte".to_owned(), json!({ "$timestamp": { "t": js_number((since / 1000.0).floor()), "i": 0 } }));
    }
    if let Some(until) = asked.until {
        ts.insert(
            "$lt".to_owned(),
            json!({ "$timestamp": { "t": js_number((until / 1000.0).floor() + 1.0), "i": 0 } }),
        );
    }
    // The writes to the system.* collections (users with their credentials, views…) are never read.
    filter.insert(
        "ns".to_owned(),
        json!({ "$not": { "$regularExpression": { "pattern": SYSTEM_NAMESPACE, "options": "" } } }),
    );
    if !ts.is_empty() {
        filter.insert("ts".to_owned(), Json::Object(ts));
    }
    Json::Object(filter)
}

/// Whether an operation of the oplog writes to a `system.*` collection: its namespace (`admin.system.users`), or the
/// collection a command names (`{ drop: "system.profile" }`).
#[must_use]
pub fn is_system_write(entry: &JsonObject) -> bool {
    let ns = text_in(entry.get("ns")).unwrap_or_default();
    let collection = ns.find('.').map_or(ns, |dot| ns.get(dot + 1..).unwrap_or_default());
    let o = record_of(entry.get("o"));
    let target = js_entries(&o).first().map(|(_, value)| (*value).clone());
    is_system_collection(collection)
        || (entry.get("op").and_then(Json::as_str) == Some("c")
            && target.as_ref().and_then(Json::as_str).is_some_and(is_system_collection))
}

/// The rows of the entries: each operation, those of a transaction under the heading of their entry; the writes to a
/// `system.*` collection are left out, and a transaction with nothing else left goes with them.
///
/// # Errors
/// When `Date` cannot hold the time of an entry.
pub fn oplog_rows(entries: &[JsonObject]) -> Result<Vec<String>, Failure> {
    let mut rows = vec![];
    for entry in entries.iter().filter(|each| !is_system_write(each)) {
        let all: Vec<JsonObject> =
            list_of(record_of(entry.get("o")).get("applyOps")).iter().map(|each| record_of(Some(each))).collect();
        if entry.get("op").and_then(Json::as_str) == Some("c") && !all.is_empty() {
            let mut lines = vec![];
            for each in all.iter().filter(|each| !is_system_write(each)) {
                let mut inner = each.clone();
                for key in ["ts", "wall"] {
                    match entry.get(key) {
                        Some(value) => {
                            inner.insert(key.to_owned(), value.clone());
                        }
                        None => {
                            inner.remove(key);
                        }
                    }
                }
                lines.push(oplog_row_text(&inner, true)?);
            }
            if !lines.is_empty() {
                rows.push(format!(
                    "{} {}:\n{}",
                    time_of(entry.get("wall"), entry.get("ts"))?,
                    transaction_heading(entry),
                    lines.join("\n")
                ));
            }
        } else {
            rows.push(oplog_row_text(entry, false)?);
        }
    }
    Ok(rows)
}

fn window_lines(first: &Json, last: &Json, asked: &HistoryArgs) -> Result<Vec<String>, Failure> {
    let one = record_of(list_of(Some(first)).first());
    let other = record_of(list_of(Some(last)).first());
    if !one.contains_key("ts") || !other.contains_key("ts") {
        return Ok(vec!["The oplog is empty.".to_owned()]);
    }
    let from = time_of(one.get("wall"), one.get("ts"))?;
    let to = time_of(other.get("wall"), other.get("ts"))?;
    let older = asked.since.is_some_and(|since| since < date_parse(&from));
    let mut lines = vec![format!("Oplog window: {from} → {to} ({}).", span_text(date_parse(&from), date_parse(&to)))];
    if older {
        lines.push(format!(
            "since is older than the oplog's first entry: the writes before {from} are no longer there."
        ));
    }
    Ok(lines)
}

fn ends(natural: i64) -> Json {
    json!({ "projection": { "ts": 1, "wall": 1 }, "sort": { "$natural": natural } })
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn write_history(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let asked = history_args(session)?;
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let deployment = deployment_of(session, &connection)?;
    let name = &connection.saved.name;
    match deployment.kind {
        DeploymentKind::Mongos => {
            return Err(problem(format!(
                "{name} is a sharded cluster (mongos): the oplog is on each shard. Use a connection to a shard's replica set, or watch_changes."
            )));
        }
        DeploymentKind::Standalone => {
            return Err(problem(format!(
                "The oplog exists only on replica sets: {name} is a standalone server. (A single-node replica set is enough, e.g. mongod --replSet rs0 and rs.initiate().)"
            )));
        }
        DeploymentKind::ReplicaSet => {}
    }
    let oplog = MongoPlace::collection(&connection.saved.id, "local", "oplog.rs");
    let replies = session.send(vec![
        mongo_call(
            &oplog,
            "find",
            vec![history_filter(&asked), json!({ "sort": { "$natural": -1 } })],
            Some(asked.limit as u64 + 1),
        ),
        mongo_call(&oplog, "find", vec![json!({}), ends(1)], Some(1)),
        mongo_call(&oplog, "find", vec![json!({}), ends(-1)], Some(1)),
    ])?;
    let (found, first, last) = (reply_at(&replies, 0), reply_at(&replies, 1), reply_at(&replies, 2));
    if [found, first, last].into_iter().any(not_authorized) {
        return Err(problem(oplog_auth_sentence(name)));
    }
    let timed_out = code_of(found) == Some(50.0)
        || failed_reply(found).is_some_and(|failure| {
            let lower = failure.message.to_lowercase();
            lower.contains("time limit") || lower.contains("maxtimemsexpired")
        });
    if timed_out {
        return Err(problem(
            "Reading the oplog took more than 30 s without finding a match: narrow it with since/until, collection or id.",
        ));
    }
    let entries: Vec<JsonObject> = list_of(Some(reply_or_problem(found, "Reading the oplog failed: ")?))
        .iter()
        .map(|each| record_of(Some(each)))
        .collect();
    let limit = asked.limit as usize;
    let rows = oplog_rows(entries.get(..limit.min(entries.len())).unwrap_or_default())?;
    let fitted = fitted_items(&rows, ITEMS_ROOM);
    let more = entries.len() > limit || fitted.left > 0;
    let mut conditions = vec![];
    if let Some(id) = &asked.id_text {
        conditions.push(format!("_id {id}"));
    }
    if !asked.operations.is_empty() {
        conditions.push(asked.operations.join("/"));
    }
    if let Some(since) = asked.since {
        conditions.push(format!("since {}", iso_text(since)?));
    }
    if let Some(until) = asked.until {
        conditions.push(format!("until {}", iso_text(until)?));
    }
    let scope = scope_text(name, asked.database.as_deref(), asked.collection.as_deref());
    let head = format!(
        "Writes to {scope}{}, newest first: {}{}.",
        if conditions.is_empty() { String::new() } else { format!(" ({})", conditions.join(", ")) },
        counted(fitted.shown.len() as f64, "operation", None),
        if more { " (there are older ones: lower until, or raise limit)" } else { "" }
    );
    let mut lines = vec![head];
    if !fitted.shown.is_empty() {
        lines.push(String::new());
        lines.push(fitted.shown.join("\n"));
    }
    lines.push(String::new());
    let none = Json::Array(vec![]);
    let first = if failed_reply(first).is_some() { &none } else { first };
    let last = if failed_reply(last).is_some() { &none } else { last };
    lines.extend(window_lines(first, last, &asked)?);
    Ok(lines.join("\n"))
}

/// The undo history as `mcp.undo-history` gives it to the tools.
struct History {
    entries: Vec<UndoEntry>,
}

fn history_of(session: &mut ToolSession<'_>) -> ToolResult<History> {
    let reply = session.app(MCP_ACTIONS.undo_history, json!({}))?.unwrap_or(Json::Null);
    let reply = record_of(Some(reply_or_problem(&reply, "The undo history cannot be read: ")?));
    let entries = list_of(reply.get("entries"))
        .iter()
        .map(|each| serde_json::from_value::<UndoEntry>(each.clone()).map_err(Failure::from))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(History { entries })
}

fn newest_first(one: &UndoEntry, other: &UndoEntry) -> Ordering {
    (other.at - one.at).partial_cmp(&0.0).unwrap_or(Ordering::Equal)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn datardo_writes(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let (args, context) = (session.args, session.context);
    let saved = &context.state.connections.saved;
    let connection: Option<&ConnectionView> =
        if string_arg(args, "connection")?.is_none() { None } else { Some(tool_target(args, saved)?) };
    let place = database_and_collection(args)?;
    let (database, collection) = (place.database.as_deref(), place.collection.as_deref());
    if collection.is_some() && connection.is_some_and(|each| each.saved.engine == EngineName::Redis) {
        return Err(problem("collection is for MongoDB connections."));
    }
    let limit = int_arg(args, "limit", [20.0, 1.0, 200.0])?;
    let mut matching = history_of(session)?.entries;
    matching.sort_by(newest_first);
    matching.retain(|entry| {
        connection.is_none_or(|connection| entry.connection == connection.saved.id.as_str())
            && database.is_none_or(|database| {
                entry.database.as_deref() == Some(database)
                    || entry.redis_database.is_some_and(|index| {
                        let index = js_number_text(index);
                        database == index || database == format!("db{index}")
                    })
            })
            && collection.is_none_or(|collection| entry.collection.as_deref() == Some(collection))
    });
    let mut place = vec![];
    if let Some(connection) = connection {
        place.push(format!("through {}", connection.saved.name));
    }
    if let Some(database) = database {
        place.push(format!(
            "on {database}{}",
            collection.map_or_else(String::new, |collection| format!(".{collection}"))
        ));
    }
    let place = place.join(" ");
    let place = if place.is_empty() { String::new() } else { format!(" {place}") };
    let read_data = mcp_settings(&context.state.settings).read_data;
    let head = if matching.is_empty() {
        format!("No writes{place} in the undo history.")
    } else {
        format!(
            "{}{place} in the undo history{} (newest first):",
            counted(matching.len() as f64, "write", None),
            if matching.len() as f64 > limit {
                format!(", the newest {}", js_number_text(limit))
            } else {
                String::new()
            }
        )
    };
    let mut lines = vec![head];
    for entry in matching.iter().take(limit as usize) {
        lines.push(format!("- {}", entry_text(entry, read_data)?));
    }
    lines.push(String::new());
    let all: Vec<&ConnectionView> = saved.iter().collect();
    let notes = match connection {
        None => history_notes(&context.state.settings, &all)?,
        Some(connection) => history_notes(&context.state.settings, &[connection])?,
    };
    lines.extend(notes);
    Ok(lines.join("\n"))
}

fn datardo_write_details(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let id = required_arg(session.args, "id")?;
    let limit = int_arg(session.args, "limit", [20.0, 1.0, 100.0])?;
    let Some(entry) = history_of(session)?.entries.into_iter().find(|each| each.id == id) else {
        return Err(problem(format!(
            "No write {id} in the undo history: use datardo_writes (it may have been removed by the history's limits)."
        )));
    };
    if let Some(undone) = entry.undone_at {
        return Err(problem(format!(
            "The write {id} was undone on {}: its documents are no longer kept.",
            utc_text(undone)?
        )));
    }
    let reply =
        session.app(MCP_ACTIONS.undo_write, json!({ "id": id, "limit": js_number(limit) }))?.unwrap_or(Json::Null);
    let kept = record_of(Some(reply_or_problem(&reply, &format!("The documents of {id} can't be read: "))?));
    let kept: UndoWriteReply = serde_json::from_value(Json::Object(kept)).map_err(Failure::from)?;
    kept_text(&entry, &kept).map_err(Into::into)
}

fn scope_props() -> Vec<(&'static str, PropertySchema)> {
    vec![
        ("connection", connection_prop()),
        ("database", string_prop("Only this database.")),
        ("collection", string_prop("Only this collection (needs database).")),
    ]
}

fn with(
    mut properties: Vec<(&'static str, PropertySchema)>,
    more: Vec<(&'static str, PropertySchema)>,
) -> Vec<(&'static str, PropertySchema)> {
    properties.extend(more);
    properties
}

fn declarations() -> Vec<ToolDeclaration> {
    vec![
        ToolDeclaration {
            name: "watch_changes",
            title: "Watch changes".to_owned(),
            description: "Opens a change stream on a collection, a database or the whole deployment, waits up to waitSeconds or until maxEvents changes, and returns them (time, operation, namespace, _id, fields set/unset, the document after and, when the collection records pre-images, before) with a resume token. Passing that token back as resumeAfter continues exactly where the previous call stopped. Needs a replica set or a sharded cluster.".to_owned(),
            properties: with(scope_props(), vec![
                ("waitSeconds", integer_prop(0.0, 25.0, 10.0, "How long to wait for changes.")),
                ("maxEvents", integer_prop(1.0, 200.0, 50.0, "Return as soon as this many changes arrived.")),
                ("resumeAfter", string_prop("The resume token of a previous call (its _data string).")),
                ("operationTypes", names_list_prop(&CHANGE_EVENTS, "Only these operations; empty for all.")),
                (
                    "filter",
                    PropertySchema {
                        description: Some("A $match on the change event in mongosh syntax.".to_owned()),
                        ..filter_prop()
                    },
                ),
                (
                    "since",
                    string_prop(
                        "Also return the changes from this time on (ISO date, or \"5m\", \"1h\" ago). Not with resumeAfter.",
                    ),
                ),
                (
                    "fullDocument",
                    boolean_prop(true, Some("Include the whole document after an update (and before, with pre-images).")),
                ),
            ]),
            required: vec!["connection"],
            reads_data: true,
            run: watch_changes,
        },
        ToolDeclaration {
            name: "write_history",
            title: "Write history".to_owned(),
            description: "The recent writes from the oplog (local.oplog.rs) of a replica set, newest first: time, operation, namespace, _id, the inserted document, an update's fields set and unset with their values, commands; the operations of a transaction under one heading; the oplog window at the end.".to_owned(),
            properties: with(scope_props(), vec![
                ("id", string_prop("Only writes to the document with this _id, in mongosh syntax.")),
                ("operations", names_list_prop(&operation_names(), "Only these operations; empty for all.")),
                ("since", string_prop("Only writes from this time on: ISO date, or \"15m\", \"2h\", \"1d\" ago.")),
                ("until", string_prop("Only writes up to this time: ISO date, or \"15m\", \"2h\", \"1d\" ago.")),
                ("limit", integer_prop(1.0, 500.0, 50.0, "Operations returned.")),
            ]),
            required: vec!["connection"],
            reads_data: true,
            run: write_history,
        },
        ToolDeclaration {
            name: "datardo_writes",
            title: "Datardo's writes".to_owned(),
            description: "The writes the user made from Datardo (its undo history), newest first: id, time (UTC), connection, database.collection or the Redis database, title, counts, undone or undo of. Writes of other clients aren't here. Pass an id to datardo_write_details for what was there before.".to_owned(),
            properties: with(scope_props(), vec![("limit", integer_prop(1.0, 200.0, 20.0, "Writes returned."))]),
            required: vec![],
            reads_data: false,
            run: datardo_writes,
        },
        ToolDeclaration {
            name: "datardo_write_details",
            title: "Before one of Datardo's writes".to_owned(),
            description: "What one write of the undo history kept, as it was before: documents updated and deleted in full, inserted by _id; keys by name, type, size and expiry. Take the id from datardo_writes.".to_owned(),
            properties: vec![
                ("id", string_prop("The write's id, from datardo_writes.")),
                ("limit", integer_prop(1.0, 100.0, 20.0, "Documents or keys returned.")),
            ],
            required: vec!["id"],
            reads_data: true,
            run: datardo_write_details,
        },
    ]
}

/// The step of a call of a tool of this group.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn step(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step_in(&declarations(), context, call)
}

/// The tools of this group.
#[must_use]
pub fn group() -> ToolGroupOf {
    group_of(ToolGroup::DebuggingTools, &declarations(), step)
}

/// Feature: mcp.debugging-tools — what the tool of a call sends next, given the replies so far, or its end.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn request(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step(context, call)
}

/// Feature: mcp.debugging-tools — the text of the answer once every round's replies are in; `None` before.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn parse(context: &Context, call: &ToolCall) -> Result<Option<ToolEnd>, Failure> {
    Ok(end_of(&request(context, call)?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    mod mcp_debugging_tools {
        use super::super::*;
        use crate::mcp::testing::{
            Driven, Replies, StateOptions, answer_of, cache, date, drive, failed, failure_of, hello, local, mcp_state,
            name_of, ported_step, prod, timestamp,
        };
        use crate::mcp::tool::undo_writes::{KeptKey, kept_key_line};
        use datardo_shared::engine_request::{EngineRequest, MongoRequest};
        use datardo_shared::state::AppState;

        /// 1 January 2026, 00:00 UTC.
        const AT: i64 = 1_767_225_600_000;

        fn deployment(kind: &str, request: &MongoRequest) -> Option<Json> {
            match name_of(request).as_str() {
                "runCommand:hello" => Some(hello(kind)),
                "runCommand:buildInfo" => Some(json!({ "version": "8.0.4", "ok": 1 })),
                _ => None,
            }
        }

        fn with_deployment<'a>(kind: &'a str, rest: impl Fn(&MongoRequest) -> Option<Json> + 'a) -> Replies<'a> {
            Replies::mongo(move |request| {
                deployment(kind, request)
                    .or_else(|| rest(request))
                    .or_else(|| Some(failed(&format!("unexpected {}", name_of(request)), None)))
            })
        }

        fn run(tool: &str, args: Json, replies: &Replies<'_>) -> Driven {
            drive(ported_step, tool, args, replies, mcp_state(StateOptions::default()))
        }

        fn run_in(tool: &str, args: Json, replies: &Replies<'_>, state: AppState) -> Driven {
            drive(ported_step, tool, args, replies, state)
        }

        fn object(value: Json) -> JsonObject {
            value.as_object().cloned().unwrap()
        }

        #[test]
        fn lists_the_writes_of_the_oplog_a_transaction_under_one_heading_and_the_window() {
            let entries = json!([
                {
                    "op": "c",
                    "ns": "admin.$cmd",
                    "ts": timestamp(1_767_225_900, 1),
                    "wall": date(AT + 300_000),
                    "lsid": { "id": { "$binary": { "base64": "AAAAAAAAAAAAAAAAAAAAAA==", "subType": "04" } } },
                    "txnNumber": { "$numberLong": "1" },
                    "o": { "applyOps": [{ "op": "u", "ns": "shop.orders", "o": { "$set": { "status": "paid" } }, "o2": { "_id": "w1" } }] },
                },
                {
                    "op": "u",
                    "ns": "shop.orders",
                    "ts": timestamp(1_767_225_700, 1),
                    "wall": date(AT + 100_000),
                    "o": { "diff": { "u": { "total": 12 } } },
                    "o2": { "_id": "w1" },
                },
                { "op": "i", "ns": "shop.orders", "ts": timestamp(1_767_225_600, 1), "wall": date(AT), "o": { "_id": "w1", "total": 10 } },
            ]);
            let driven = run(
                "write_history",
                json!({ "connection": "Local", "database": "shop", "collection": "orders", "id": "\"w1\"", "since": "2025-12-31T00:00:00Z" }),
                &with_deployment("primary", |request| {
                    if request.method != "find" {
                        return None;
                    }
                    let options = request.arguments.get(1).unwrap();
                    if options.get("projection").is_none() {
                        return Some(entries.clone());
                    }
                    Some(if options["sort"]["$natural"] == json!(1) {
                        json!([{ "ts": timestamp(1_767_214_080, 1), "wall": date(AT - 11_520_000) }])
                    } else {
                        json!([{ "ts": timestamp(1_767_225_600, 1), "wall": date(AT) }])
                    })
                }),
            );
            let text = answer_of(&driven);
            assert_eq!(
                text.split('\n').next().unwrap(),
                "Writes to shop.orders (_id \"w1\", since 2025-12-31T00:00:00.000Z), newest first: 3 operations."
            );
            assert!(text.contains("transaction, lsid UUID(\"00000000-0000-0000-0000-000000000000\"), txnNumber"));
            assert!(text.contains("Oplog window: 2025-12-31T20:48:00.000Z → 2026-01-01T00:00:00.000Z (3.2 h)."));
            assert!(driven.sent.iter().all(|each| matches!(
                &each.request,
                EngineRequest::Mongodb(request) if ["runCommand", "find"].contains(&request.method.as_str())
            )));
        }

        #[test]
        fn never_shows_a_write_to_a_system_collection_nor_counts_it() {
            assert!(is_system_write(&object(
                json!({ "op": "i", "ns": "admin.system.users", "o": { "_id": "shop.ada", "user": "ada" } })
            )));
            assert!(is_system_write(&object(
                json!({ "op": "c", "ns": "shop.$cmd", "o": { "drop": "system.profile" } })
            )));
            assert!(!is_system_write(&object(json!({ "op": "c", "ns": "shop.$cmd", "o": { "create": "orders" } }))));
            assert!(!is_system_write(&object(json!({ "op": "i", "ns": "shop.orders", "o": { "_id": 1 } }))));
            let filter =
                serde_json::to_string(&history_filter(&HistoryArgs { limit: 20.0, ..HistoryArgs::default() })).unwrap();
            assert!(
                filter
                    .contains(r#""ns":{"$not":{"$regularExpression":{"pattern":"^[^.]*\\.system\\.","options":""}}}"#)
            );
            let entries = json!([
                {
                    "op": "i",
                    "ns": "admin.system.users",
                    "ts": timestamp(1_767_225_900, 1),
                    "wall": date(AT + 300_000),
                    "o": { "_id": "shop.ada", "user": "ada", "credentials": { "SCRAM-SHA-256": { "storedKey": "secret-key" } } },
                },
                {
                    "op": "c",
                    "ns": "admin.$cmd",
                    "ts": timestamp(1_767_225_800, 1),
                    "wall": date(AT + 200_000),
                    "o": { "applyOps": [{ "op": "i", "ns": "admin.system.users", "o": { "_id": "shop.bob", "user": "bob" } }] },
                },
                { "op": "i", "ns": "shop.orders", "ts": timestamp(1_767_225_600, 1), "wall": date(AT), "o": { "_id": "w1", "total": 10 } },
            ]);
            let text = answer_of(&run(
                "write_history",
                json!({ "connection": "Local" }),
                &with_deployment("primary", |request| {
                    if request.method != "find" {
                        return None;
                    }
                    Some(if request.arguments.get(1).unwrap().get("projection").is_none() {
                        entries.clone()
                    } else {
                        json!([{ "ts": timestamp(1_767_225_600, 1), "wall": date(AT) }])
                    })
                }),
            ));
            assert!(text.split('\n').next().unwrap().ends_with("newest first: 1 operation."));
            for hidden in ["system.users", "ada", "bob", "secret-key", "transaction"] {
                assert!(!text.contains(hidden));
            }
        }

        #[test]
        fn refuses_the_oplog_of_a_mongos_a_standalone_server_without_the_role_and_times_out() {
            let history = |kind: &str, find: Json| {
                failure_of(&run(
                    "write_history",
                    json!({ "connection": "Local" }),
                    &with_deployment(kind, |request| (request.method == "find").then(|| find.clone())),
                ))
            };
            assert!(
                history("mongos", json!([]))
                    .starts_with("Local is a sharded cluster (mongos): the oplog is on each shard. ")
            );
            assert!(
                history("standalone", json!([]))
                    .starts_with("The oplog exists only on replica sets: Local is a standalone server. ")
            );
            assert!(
                history("primary", failed("not authorized on local", Some(13)))
                    .starts_with("Not authorized to read the oplog of Local: ")
            );
            assert!(
                history("primary", failed("operation exceeded time limit", Some(50)))
                    .starts_with("Reading the oplog took more than 30 s without finding a match: ")
            );
            assert_eq!(
                failure_of(&run(
                    "write_history",
                    json!({ "connection": "Local", "since": "1h", "until": "2h" }),
                    &Replies::default()
                )),
                "since is after until."
            );
        }

        fn entries() -> Json {
            json!([
                {
                    "id": "u1",
                    "at": AT,
                    "connection": local().saved.id.as_str(),
                    "connectionName": "Local",
                    "database": "shop",
                    "collection": "orders",
                    "title": "Update documents",
                    "updated": 3,
                },
                {
                    "id": "u2",
                    "at": AT + 1000,
                    "connection": cache().saved.id.as_str(),
                    "connectionName": "Cache local",
                    "redisDatabase": 0,
                    "title": "Delete keys",
                    "keys": 2,
                    "undoneAt": AT + 5000,
                },
                {
                    "id": "u3",
                    "at": AT + 2000,
                    "connection": local().saved.id.as_str(),
                    "connectionName": "Local",
                    "database": "shop",
                    "collection": "orders",
                    "title": "Delete document ObjectId(\"65f1…a2c\")",
                    "deleted": 1,
                    "undoOf": "u0",
                },
            ])
        }

        fn history() -> Replies<'static> {
            Replies::app(|_, _| Some(json!({ "total": 3, "entries": entries() })))
        }

        #[test]
        fn lists_datardo_s_writes_newest_first_with_the_limits_of_the_history() {
            let state = mcp_state(StateOptions {
                connections: Some(vec![local(), cache(), prod()]),
                ..StateOptions::default()
            });
            let text = answer_of(&run_in("datardo_writes", json!({}), &history(), state));
            assert!(
                text.contains("- id u1 · 2026-01-01T00:00:00Z · Local › shop.orders · Update documents · 3 updated")
            );
            assert!(text.contains(
                "- id u2 · 2026-01-01T00:00:01Z · Cache local › db0 · Delete keys · 2 keys · undone 2026-01-01T00:00:05Z"
            ));
            assert!(text.contains("undo of u0"));
            assert!(text.find("id u3").unwrap() < text.find("id u1").unwrap());
            assert!(text.contains(
                "The history keeps up to 200 writes from the last 7 days, of up to 10,000 documents each: older or larger writes aren't listed."
            ));
            assert!(text.contains("Writes aren't recorded for: Prod (read-only)."));
        }

        #[test]
        fn says_the_history_is_off_refuses_collection_on_redis_and_hides_the_values_of_titles_without_read_data() {
            let with = |settings: Json| mcp_state(StateOptions { settings: Some(settings), ..StateOptions::default() });
            let off = answer_of(&run_in(
                "datardo_writes",
                json!({}),
                &history(),
                with(json!({ "datardo.undo.enabled": false })),
            ));
            assert!(
                off.contains("The undo history is off (setting datardo.undo.enabled): new writes aren't recorded.")
            );
            assert_eq!(
                failure_of(&run(
                    "datardo_writes",
                    json!({ "connection": "Cache local", "database": "shop", "collection": "orders" }),
                    &history()
                )),
                "collection is for MongoDB connections."
            );
            let hidden = answer_of(&run_in(
                "datardo_writes",
                json!({}),
                &history(),
                with(json!({ "datardo.mcp.readData": false })),
            ));
            assert!(hidden.contains("· Delete document · 1 deleted"));
            assert!(!hidden.contains("65f1"));
        }

        #[test]
        fn refuses_an_unknown_write_and_an_undone_one_and_lists_the_keys_without_their_values() {
            assert_eq!(
                failure_of(&run("datardo_write_details", json!({ "id": "nope" }), &history())),
                "No write nope in the undo history: use datardo_writes (it may have been removed by the history's limits)."
            );
            assert_eq!(
                failure_of(&run("datardo_write_details", json!({ "id": "u2" }), &history())),
                "The write u2 was undone on 2026-01-01T00:00:05Z: its documents are no longer kept."
            );
            let kept = |value: Json| -> KeptKey { serde_json::from_value(value).unwrap() };
            assert_eq!(
                kept_key_line(&kept(
                    json!({ "key": "orders:42", "existed": true, "type": "hash", "bytes": 1229, "ttlMs": 3_540_000 })
                )),
                "- orders:42 · hash · 1.2 KB · expires in 59 m"
            );
            assert!(
                kept_key_line(&kept(json!({ "key": "orders:43", "existed": true, "type": "string", "bytes": 10 })))
                    .contains("persistent")
            );
            assert_eq!(kept_key_line(&kept(json!({ "key": "cart:7", "existed": false }))), "- cart:7 · did not exist");
            let keys = json!([{
                "id": "k1",
                "at": AT,
                "connection": cache().saved.id.as_str(),
                "connectionName": "Cache local",
                "redisDatabase": 0,
                "title": "Set key",
                "keys": 1,
            }]);
            let driven = run(
                "datardo_write_details",
                json!({ "id": "k1" }),
                &Replies::app(|action, _| {
                    Some(if action == "mcp.undo-history" {
                        json!({ "total": 1, "entries": keys.clone() })
                    } else {
                        json!({
                            "total": 1,
                            "keys": [{ "key": "orders:42", "existed": true, "type": "hash", "bytes": 1229, "value": "secret-value" }],
                        })
                    })
                }),
            );
            let text = answer_of(&driven);
            assert!(text.contains("- orders:42 · hash · 1.2 KB · persistent"));
            assert!(!text.contains("secret-value"));
            assert_eq!(
                driven.apps.iter().map(|each| each.action.as_str()).collect::<Vec<_>>(),
                ["mcp.undo-history", "mcp.undo-write"]
            );
        }
    }
}
