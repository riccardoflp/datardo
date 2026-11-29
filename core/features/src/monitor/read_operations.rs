//! Ported from `src/features/monitor/read-operations.ts`
//! Feature: monitor.read-operations
//!
//! What `currentOp` reports, as rows of the Operations section: `db.adminCommand({ currentOp: 1, $all: false })`,
//! with `$all: true` when idle connections are asked for. Started with `{ connection, idle }`. The `currentOp` that
//! produced the list is left out; the active operations come first, then the longest running. It changes nothing.
//! Ported from Mongoster's `src/monitor.ts › loadOps`, `toOp`, `summarize`.

use super::parts::ejson::{JsonRecord, first_present, int, list_of, number_of, record_of, text_of};
use super::parts::failure::{PartRead, part_of};
use super::parts::requests::{admin_command, engine_read};
use super::parts::slow_query_records::{OPERATION_NOISE, command_line, users_text};
use super::types::{is_on, read_connection};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::json::{Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cmp::Ordering;

/// The opid of an operation: a number; through a mongos, the text it gives, such as `shard01:4721`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Opid {
    /// A number.
    Number(#[serde(serialize_with = "serialize_js_number")] f64),
    /// The text of a mongos.
    Text(String),
}

impl Opid {
    /// The opid as `String(opid)` writes it.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Number(number) => datardo_shared::text_units::js_number_text(*number),
            Self::Text(text) => text.clone(),
        }
    }
}

/// An operation in progress on the server (glossary, "server operation").
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerOperation {
    /// Its opid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opid: Option<Opid>,
    /// Its type.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its namespace.
    pub namespace: String,
    /// How long it has run, in microseconds; absent for an idle connection that says nothing.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub microseconds: Option<f64>,
    /// Whether it is active.
    pub active: bool,
    /// Its client's address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// The application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application: Option<String>,
    /// Its description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The users, as `name@database` joined by `, `.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub users: Option<String>,
    /// Its plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// Whether it waits for a lock.
    pub waiting_for_lock: bool,
    /// The command on one line, at most 300 characters then `…`; the operation's `msg` when it has no command.
    pub command: String,
    /// An operation without a client's address.
    pub system: bool,
    /// The whole `currentOp` document, for the inspector island.
    pub record: Json,
}

/// Feature: monitor.read-operations — `currentOp`, with `$all: true` when `args.idle` is on.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let command = json!({ "currentOp": int(1.0), "$all": is_on(args, "idle") });
    Ok(ReadStart::Request(engine_read(&read_connection(args), vec![admin_command(command, None)])))
}

fn opid_of(value: Option<&Json>) -> Option<Opid> {
    match value {
        Some(Json::String(text)) => Some(Opid::Text(text.clone())),
        _ => number_of(value).map(Opid::Number),
    }
}

fn microseconds_of(document: &JsonRecord) -> Option<f64> {
    number_of(document.get("microsecs_running"))
        .or_else(|| number_of(document.get("secs_running")).map(|seconds| seconds * 1_000_000.0))
}

fn owned(text: Option<&str>) -> Option<String> {
    text.map(str::to_owned)
}

/// One document of `inprog` as an operation.
#[must_use]
pub fn server_operation_of(document: &JsonRecord) -> ServerOperation {
    let command = first_present(Some(document), &["command", "query"]);
    let client = text_of(document.get("client")).or_else(|| text_of(document.get("client_s")));
    let line = command_line(command, &OPERATION_NOISE);
    ServerOperation {
        opid: opid_of(document.get("opid")),
        kind: text_of(document.get("op")).or_else(|| text_of(document.get("type"))).unwrap_or_default().to_owned(),
        namespace: text_of(document.get("ns")).unwrap_or_default().to_owned(),
        microseconds: microseconds_of(document),
        active: document.get("active") == Some(&Json::Bool(true)),
        client: owned(client),
        application: owned(text_of(document.get("appName"))),
        description: owned(text_of(document.get("desc"))),
        users: users_text(document.get("effectiveUsers")),
        plan: owned(text_of(document.get("planSummary"))),
        waiting_for_lock: document.get("waitingForLock") == Some(&Json::Bool(true)),
        command: if line.is_empty() || line == "{}" {
            text_of(document.get("msg")).unwrap_or_default().to_owned()
        } else {
            line
        },
        system: client.is_none(),
        record: Json::Object(document.clone()),
    }
}

/// Whether a document is the `currentOp` that listed the others.
fn is_own_current_op(document: &JsonRecord) -> bool {
    record_of(document.get("command")).is_some_and(|command| command.contains_key("currentOp"))
}

/// The active first, then the longest running first.
fn compare_operations(one: &ServerOperation, other: &ServerOperation) -> Ordering {
    if one.active != other.active {
        return if one.active { Ordering::Less } else { Ordering::Greater };
    }
    let difference = other.microseconds.unwrap_or(-1.0) - one.microseconds.unwrap_or(-1.0);
    difference.partial_cmp(&0.0).unwrap_or(Ordering::Equal)
}

/// The operations of a reply of `currentOp`, without its own, in the order of the section.
#[must_use]
pub fn operations_of(reply: &Json) -> Vec<ServerOperation> {
    let mut operations: Vec<ServerOperation> = list_of(record_of(reply).and_then(|record| record.get("inprog")))
        .iter()
        .filter_map(record_of)
        .filter(|document| !is_own_current_op(document))
        .map(server_operation_of)
        .collect();
    operations.sort_by(compare_operations);
    operations
}

/// The operations read, from the replies as JSON, or the failure the section shows in its error line.
#[must_use]
pub fn operations_read(replies: &[Json]) -> PartRead<Vec<ServerOperation>> {
    part_of(replies.first().unwrap_or(&Json::Null), operations_of)
}

/// Feature: monitor.read-operations — the operations, or the failure the section shows in its error line.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&operations_read(&replies)))
}

/// Feature: monitor.read-operations.
pub const READ_OPERATIONS: ReadFeature = ReadFeature { id: "monitor.read-operations", request, parse, after: None };

#[cfg(test)]
mod tests {
    mod monitor_read_operations {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::testing::{context_of, failed, int, local, recorded, requests_of};

        fn context() -> Context {
            context_of("monitor.read-operations")
        }

        fn local_id() -> String {
            local().saved.id.to_string()
        }

        fn operation(fields: &Json) -> JsonRecord {
            let mut document = json!({ "opid": int(1), "op": "query", "ns": "shop.orders", "active": true,
                "client": "10.0.0.5:51234" })
            .as_object()
            .cloned()
            .unwrap();
            for (key, value) in fields.as_object().unwrap() {
                document.insert(key.clone(), value.clone());
            }
            document
        }

        fn read_list(read: PartRead<Vec<ServerOperation>>) -> Vec<ServerOperation> {
            match read {
                PartRead::Read { value } => value,
                PartRead::Failed { .. } => panic!("Expected the operations."),
            }
        }

        #[test]
        fn sends_current_op_with_all_false_and_all_true_for_the_idle_connections() {
            let sent = requests_of(request(&context(), &json!({ "connection": local_id() })));
            assert_eq!(sent.len(), 1);
            assert_eq!((sent[0].database.as_str(), sent[0].method.as_str()), ("admin", "runCommand"));
            assert_eq!(sent[0].arguments, vec![json!({ "currentOp": int(1), "$all": false })]);
            let idle = requests_of(request(&context(), &json!({ "connection": local_id(), "idle": true })));
            assert_eq!(idle[0].arguments, vec![json!({ "currentOp": int(1), "$all": true })]);
        }

        #[test]
        fn leaves_out_the_reply_s_own_current_op_and_keeps_the_find_that_sleeps_first() {
            let read = read_list(operations_read(&[recorded("current-op")]));
            assert!(!read.iter().any(|each| each.command.contains("currentOp")));
            assert_match(
                &read[0],
                &json!({ "type": "query", "namespace": "shop.orders", "opid": 15364, "system": false }),
            );
            assert!(read[0].command.starts_with("{ find: \"orders\""));
            let system: Vec<Option<&str>> =
                read.iter().filter(|each| each.system).map(|each| each.description.as_deref()).collect();
            assert_eq!(system, vec![Some("Checkpointer"), Some("JournalFlusher")]);
        }

        #[test]
        fn lists_the_idle_connections_when_they_are_read() {
            let read = read_list(operations_read(&[recorded("current-op-idle")]));
            assert!(read.iter().any(|each| !each.active));
        }

        #[test]
        fn writes_the_command_without_the_fields_that_are_not_the_query() {
            let shown = server_operation_of(&operation(&json!({
                "command": { "find": "orders", "filter": { "status": "paid" }, "lsid": { "id": 1 }, "$db": "shop" },
            })));
            assert_eq!(shown.command, "{ find: \"orders\", filter: { status: \"paid\" } }");
        }

        #[test]
        fn turns_secs_running_3_into_3_000_000_microseconds() {
            let shown = server_operation_of(&operation(&json!({ "secs_running": int(3) })));
            assert_eq!(shown.microseconds, Some(3_000_000.0));
        }

        #[test]
        fn puts_two_active_operations_of_2_and_9_seconds_and_an_idle_one_of_60_seconds_as_9_2_idle() {
            let operations = operations_of(&json!({
                "inprog": [
                    operation(&json!({ "opid": int(1), "microsecs_running": int(2_000_000) })),
                    operation(&json!({ "opid": int(2), "active": false,
                        "microsecs_running": { "$numberLong": "60000000" } })),
                    operation(&json!({ "opid": int(3), "microsecs_running": int(9_000_000) })),
                ],
            }));
            let opids: Vec<Option<Opid>> = operations.into_iter().map(|each| each.opid).collect();
            assert_eq!(opids, vec![Some(Opid::Number(3.0)), Some(Opid::Number(1.0)), Some(Opid::Number(2.0))]);
        }

        #[test]
        fn writes_the_user_app_admin() {
            let shown =
                server_operation_of(&operation(&json!({ "effectiveUsers": [{ "user": "app", "db": "admin" }] })));
            assert_eq!(shown.users.as_deref(), Some("app@admin"));
        }

        #[test]
        fn cuts_a_command_of_more_than_300_characters_in_the_row_and_keeps_it_whole_in_the_inspector_island() {
            let note = "x".repeat(400);
            let shown = server_operation_of(&operation(&json!({
                "opid": int(9),
                "client": "10.0.0.5:1",
                "command": { "find": "orders", "filter": { "note": note } },
            })));
            assert_eq!(shown.command.chars().count(), 301);
            assert!(shown.command.ends_with('…'));
            assert!(shown.record.to_string().contains(&note));
        }

        #[test]
        fn keeps_the_opid_of_a_mongos_as_text_and_says_that_an_operation_without_a_client_is_a_system_one() {
            let mut without_client = operation(&json!({ "opid": "shard01:4721" }));
            without_client.remove("client");
            assert_match(&server_operation_of(&without_client), &json!({ "opid": "shard01:4721", "system": true }));
        }

        #[test]
        fn gives_the_failure_of_a_server_that_refuses_current_op() {
            let message = "not authorized on admin to execute command { currentOp: 1 }";
            assert_json(
                &operations_read(&[failed(message, Some(13))]),
                &json!({ "kind": "failed", "failure": { "message": message, "code": 13 } }),
            );
        }
    }
}
