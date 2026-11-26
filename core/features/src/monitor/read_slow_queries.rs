//! Ported from `src/features/monitor/read-slow-queries.ts`
//! Feature: monitor.read-slow-queries
//!
//! The slow operations of the profiler of a database, or of the "Slow query" lines of the server log, with the
//! profiler's level and the server's threshold. Started with `{ connection, source, database, since }`: `source` is
//! `profiler` or `log`, `database` is absent for **All databases** of the log, and `since` is the instant of **Since**
//! in milliseconds since 1970, absent for **All** ([`slow_queries_args`] makes it from the minutes). With `only:
//! "profiler"` it reads the profiler's level and threshold alone, as the Operations of the profiler need. It changes
//! nothing. Ported from Mongoster's `src/monitor.ts › loadProfile`.

use super::parts::ejson::{date, int, list_of, number_field, record_of, text_of};
use super::parts::failure::{PartRead, part_of};
use super::parts::requests::{
    CollectionCall, admin_command, collection_call, database_command, engine_read, split_namespace,
};
use super::parts::slow_query_records::{from_log_line, from_profile_document, is_noise};
use super::types::{SlowQuery, SlowQuerySource, number_arg, read_connection, text_arg};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, js_number, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How many operations of the profiler are kept: one more is asked, which only says that there are more.
pub const MOST_PROFILER_OPERATIONS: usize = 1000;

/// The threshold a server has when it reports none, in milliseconds.
pub const DEFAULT_SLOW_MS: f64 = 100.0;

/// The level and the threshold of the profiler of a database (glossary, "profiler").
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilerState {
    /// 0 off, 1 slow operations, 2 every operation: the database's own.
    #[serde(serialize_with = "serialize_js_number")]
    pub level: f64,
    /// The threshold, in milliseconds: the server's.
    #[serde(serialize_with = "serialize_js_number")]
    pub slow_ms: f64,
}

/// The slow operations read, the most recent first.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlowQueriesList {
    /// The operations.
    pub operations: Vec<SlowQuery>,
    /// Whether the profiler has more than the 1,000 kept.
    pub more: bool,
    /// Whether the server log has dropped older lines.
    pub older_lines_dropped: bool,
}

/// What the read gives: the profiler's state and the operations, each read or failed alone.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SlowQueriesRead {
    /// Where the operations were read.
    pub source: SlowQuerySource,
    /// The database, when one was chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// The profiler's state.
    pub profiler: PartRead<ProfilerState>,
    /// Absent when only the profiler's state was asked for (`only: "profiler"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operations: Option<PartRead<SlowQueriesList>>,
}

/// What the arguments of the read are made from: **Since** as minutes before `now` (0 for **All**).
#[derive(Clone, PartialEq, Debug)]
pub struct SlowQueriesInput<'a> {
    /// The connection.
    pub connection: &'a ConnectionId,
    /// Where to read.
    pub source: SlowQuerySource,
    /// The database, or `None` for **All databases** of the log.
    pub database: Option<&'a str>,
    /// The minutes of **Since**, 0 for **All**.
    pub since_minutes: f64,
    /// The time now, in milliseconds since 1970.
    pub now: f64,
}

/// The arguments of the read, with **Since** as minutes before `now` (0 for **All**).
#[must_use]
pub fn slow_queries_args(input: &SlowQueriesInput<'_>) -> Json {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::String(input.connection.to_string()));
    args.insert("source".to_owned(), to_json(&input.source));
    if let Some(database) = input.database {
        args.insert("database".to_owned(), Json::String(database.to_owned()));
    }
    if input.since_minutes > 0.0 {
        args.insert("since".to_owned(), js_number(input.now - input.since_minutes * 60_000.0));
    }
    Json::Object(args)
}

fn source_of(args: &Json) -> SlowQuerySource {
    if text_arg(args, "source") == Some("log") { SlowQuerySource::Log } else { SlowQuerySource::Profiler }
}

/// `db.getSiblingDB("shop").runCommand({ profile: -1 })`: the level and the threshold, changing nothing.
#[must_use]
pub fn profile_status_request(database: &str) -> MongoRequest {
    database_command(database, json!({ "profile": int(-1.0) }), None)
}

/// `db.adminCommand({ getLog: "global" })`: the server's recent log, 1,024 lines at most.
#[must_use]
pub fn get_log_request() -> MongoRequest {
    admin_command(json!({ "getLog": "global" }), None)
}

/// The number of operations of the profiler asked for: one more than are kept.
const ASKED: usize = MOST_PROFILER_OPERATIONS + 1;

/// Feature: monitor.read-slow-queries — the profiler's state, then its operations or the server log.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let database = text_arg(args, "database");
    let since = number_arg(args, "since");
    let status = profile_status_request(database.unwrap_or("admin"));
    let connection = read_connection(args);
    if text_arg(args, "only") == Some("profiler") {
        return Ok(ReadStart::Request(engine_read(&connection, vec![status])));
    }
    let Some(database) = database.filter(|_| source_of(args) != SlowQuerySource::Log) else {
        return Ok(ReadStart::Request(engine_read(&connection, vec![status, get_log_request()])));
    };
    let filter = since.map_or_else(|| json!({}), |since| json!({ "ts": { "$gte": date(since) } }));
    #[allow(clippy::cast_precision_loss, reason = "1,001 is exact")]
    let limit = int(ASKED as f64);
    let profile = collection_call(CollectionCall {
        database: database.to_owned(),
        collection: "system.profile".to_owned(),
        method: "find".to_owned(),
        arguments: vec![filter, json!({ "sort": { "ts": int(-1.0) }, "limit": limit })],
        limit: Some(ASKED as u64),
        time_limit_ms: None,
    });
    Ok(ReadStart::Request(engine_read(&connection, vec![status, profile])))
}

/// The level and the threshold of a reply of `{ profile: -1 }`; 100 ms when the server reports no threshold.
#[must_use]
pub fn profiler_state_of(reply: &Json) -> ProfilerState {
    ProfilerState {
        level: number_field(reply, "was").unwrap_or(0.0),
        slow_ms: number_field(reply, "slowms").unwrap_or(DEFAULT_SLOW_MS),
    }
}

/// The operations of documents of `system.profile`, without the noise, at most `most` of them.
#[must_use]
pub fn profiler_operations(reply: &Json, most: usize) -> SlowQueriesList {
    let documents = list_of(reply);
    let operations = documents.iter().take(most).map(from_profile_document).filter(|each| !is_noise(each)).collect();
    SlowQueriesList { operations, more: documents.len() > most, older_lines_dropped: false }
}

/// Whether an operation of the log is on the database asked for and recent enough.
fn is_in_scope(operation: &SlowQuery, database: Option<&str>, since: Option<f64>) -> bool {
    let on_database = database.is_none_or(|database| split_namespace(&operation.namespace).0 == database);
    on_database && since.is_none_or(|since| operation.time >= since)
}

/// The operations of a reply of `getLog`, without the noise, the most recent first.
#[must_use]
pub fn log_operations(reply: &Json) -> SlowQueriesList {
    let lines: Vec<&str> =
        list_of(record_of(reply).and_then(|record| record.get("log"))).iter().filter_map(text_of).collect();
    let mut operations: Vec<SlowQuery> =
        lines.iter().filter_map(|line| from_log_line(line)).filter(|operation| !is_noise(operation)).collect();
    #[allow(clippy::cast_precision_loss, reason = "a count of lines")]
    let written = number_field(reply, "totalLinesWritten").unwrap_or(lines.len() as f64);
    operations.sort_by(|one, other| other.time.partial_cmp(&one.time).unwrap_or(std::cmp::Ordering::Equal));
    #[allow(clippy::cast_precision_loss, reason = "a count of lines")]
    let older_lines_dropped = written > lines.len() as f64;
    SlowQueriesList { operations, more: false, older_lines_dropped }
}

/// The read, from the replies as JSON: the profiler's state and the operations, each read or failed.
#[must_use]
pub fn slow_queries_read(replies: &[Json], args: &Json) -> SlowQueriesRead {
    let database = text_arg(args, "database");
    let since = number_arg(args, "since");
    let source = source_of(args);
    let status = replies.first().unwrap_or(&Json::Null);
    let operations = replies.get(1).unwrap_or(&Json::Null);
    let profiler = part_of(status, profiler_state_of);
    if text_arg(args, "only") == Some("profiler") {
        return SlowQueriesRead { source, database: database.map(str::to_owned), profiler, operations: None };
    }
    let from_log = source == SlowQuerySource::Log || database.is_none();
    let read = if from_log {
        part_of(operations, |reply| {
            let mut list = log_operations(reply);
            list.operations.retain(|each| is_in_scope(each, database, since));
            list
        })
    } else {
        part_of(operations, |reply| profiler_operations(reply, MOST_PROFILER_OPERATIONS))
    };
    SlowQueriesRead { source, database: database.map(str::to_owned), profiler, operations: Some(read) }
}

/// Feature: monitor.read-slow-queries — the profiler's state and the operations, each read or failed.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&slow_queries_read(&replies, args)))
}

/// Feature: monitor.read-slow-queries.
pub const READ_SLOW_QUERIES: ReadFeature = ReadFeature { id: "monitor.read-slow-queries", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_read_slow_queries {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::testing::{NOW, context_of, date, failed, int, local, recorded, requests_of};

        fn context() -> Context {
            context_of("monitor.read-slow-queries")
        }

        const SLOW_LINE: &str = concat!(
            r#"{"t":{"$date":"2026-11-17T13:02:11.000Z"},"msg":"Slow query","attr":{"ns":"shop.orders","#,
            r#""command":{"find":"orders","filter":{"status":"paid"}},"planSummary":"COLLSCAN","durationMillis":1840}}"#
        );

        fn log_line(attr: &Json, msg: &str) -> String {
            json!({ "t": { "$date": "2026-11-17T13:30:00.000Z" }, "msg": msg, "attr": attr }).to_string()
        }

        fn list_of_read(read: SlowQueriesRead) -> SlowQueriesList {
            match read.operations {
                Some(PartRead::Read { value }) => value,
                other => panic!("Expected the operations, got {other:?}"),
            }
        }

        fn local_id() -> String {
            local().saved.id.to_string()
        }

        #[test]
        fn asks_the_profiler_of_the_last_hour_at_14_00_by_ts_descending_with_the_limit_1_001() {
            let id = local().saved.id;
            let args = slow_queries_args(&SlowQueriesInput {
                connection: &id,
                source: SlowQuerySource::Profiler,
                database: Some("shop"),
                since_minutes: 60.0,
                now: NOW,
            });
            let requests = requests_of(request(&context(), &args));
            assert_match(
                &requests[0],
                &json!({ "database": "shop", "method": "runCommand", "arguments": [{ "profile": int(-1) }] }),
            );
            assert_match(
                &requests[1],
                &json!({
                    "database": "shop", "collection": "system.profile", "method": "find",
                    "arguments": [
                        { "ts": { "$gte": { "$date": { "$numberLong": "1794920400000" } } } },
                        { "sort": { "ts": int(-1) }, "limit": int(1001) },
                    ],
                }),
            );
        }

        #[test]
        fn asks_everything_for_all_and_the_server_log_on_admin_when_no_database_is_chosen() {
            let id = local().saved.id;
            let all = slow_queries_args(&SlowQueriesInput {
                connection: &id,
                source: SlowQuerySource::Profiler,
                database: Some("shop"),
                since_minutes: 0.0,
                now: NOW,
            });
            assert_eq!(requests_of(request(&context(), &all))[1].arguments[0], json!({}));
            let log = requests_of(request(&context(), &json!({ "connection": local_id(), "source": "log" })));
            let written: Vec<Json> = log.iter().map(|each| json!([each.database, each.arguments[0]])).collect();
            assert_eq!(
                written,
                vec![json!(["admin", { "profile": int(-1) }]), json!(["admin", { "getLog": "global" }])]
            );
        }

        #[test]
        fn reads_the_profiler_s_state_alone_for_the_operations_of_the_profiler() {
            let only =
                json!({ "connection": local_id(), "database": "shop", "source": "profiler", "only": "profiler" });
            assert_eq!(requests_of(request(&context(), &only)).len(), 1);
            assert_json(
                &slow_queries_read(&[recorded("profile-status")], &only),
                &json!({
                    "source": "profiler", "database": "shop",
                    "profiler": { "kind": "read", "value": { "level": 1, "slowMs": 0 } },
                }),
            );
        }

        #[test]
        fn keeps_1_000_of_1_500_documents_and_says_that_there_are_more() {
            let documents: Vec<Json> = (0..1001)
                .map(|index| {
                    json!({ "op": "query", "ns": "shop.orders",
                        "command": { "find": "orders", "filter": { "n": int(index) } },
                        "millis": int(5), "ts": date("2026-11-17T13:30:00Z") })
                })
                .collect();
            let list = profiler_operations(&Json::Array(documents), MOST_PROFILER_OPERATIONS);
            assert_eq!(list.operations.len(), 1000);
            assert!(list.more);
        }

        #[test]
        fn reads_the_recorded_profiler_the_find_with_its_get_more_the_aggregates_count_documents_is_one_the_writes() {
            let args = json!({ "connection": local_id(), "source": "profiler", "database": "shop" });
            let list =
                list_of_read(slow_queries_read(&[recorded("profile-status"), recorded("system-profile")], &args));
            let kinds: Vec<String> = list
                .operations
                .iter()
                .map(|each| if each.get_more { format!("{} getMore", each.kind) } else { each.kind.clone() })
                .collect();
            for kind in ["find", "find getMore", "aggregate", "distinct", "update", "delete", "insert"] {
                assert!(kinds.iter().any(|each| each == kind), "{kind} in {kinds:?}");
            }
            let sorted = list.operations.iter().find(|each| each.shape.contains("sort")).unwrap();
            assert_match(
                sorted,
                &json!({ "application": "checkout", "shape": "{ status: ? } · sort { createdAt: -1 }" }),
            );
            assert!(list.operations.iter().all(|each| each.namespace == "shop.orders"));
        }

        #[test]
        fn reads_the_log_line_of_a_find_of_1_840_ms_with_the_plan_collscan_and_the_shape_status() {
            assert_match(
                &from_log_line(SLOW_LINE),
                &json!({
                    "source": "log", "time": 1_794_920_531_000_i64, "kind": "find", "namespace": "shop.orders",
                    "millis": 1840, "plan": "COLLSCAN", "shape": "{ status: ? }",
                }),
            );
        }

        #[test]
        fn gives_nothing_for_a_log_line_that_is_not_json_or_not_a_slow_query() {
            assert!(from_log_line("not json").is_none());
            assert!(from_log_line(&log_line(&json!({ "ns": "shop.orders" }), "Connection ended")).is_none());
        }

        #[test]
        fn leaves_out_the_batch_of_updates_on_shop_cmd_and_keeps_each_update_statement() {
            let batch = log_line(
                &json!({ "ns": "shop.$cmd", "command": { "update": "orders", "updates": [] }, "durationMillis": 3 }),
                "Slow query",
            );
            assert!(from_log_line(&batch).is_none());
            let statement = log_line(
                &json!({ "ns": "shop.orders", "type": "update",
                    "command": { "q": { "status": "new" }, "u": { "$set": { "seen": true } } }, "durationMillis": 3 }),
                "Slow query",
            );
            assert_match(
                &from_log_line(&statement),
                &json!({ "kind": "update", "shape": "{ status: ? } · update { $set: { seen: ? } }" }),
            );
        }

        #[test]
        fn reads_a_get_more_of_an_aggregate_as_the_aggregate_marked_as_a_get_more() {
            let document = json!({
                "op": "getmore", "ns": "shop.orders",
                "command": { "getMore": int(7), "collection": "orders" },
                "originatingCommand": { "aggregate": "orders", "pipeline": [{ "$match": { "status": "paid" } }] },
                "millis": int(12), "ts": date("2026-11-17T13:30:00Z"),
            });
            assert_match(
                &from_profile_document(&document),
                &json!({ "kind": "aggregate", "getMore": true, "shape": "[{ $match: { status: ? } }]" }),
            );
        }

        #[test]
        fn leaves_out_system_profile_local_oplog_rs_and_server_status() {
            let documents = json!([
                { "op": "query", "ns": "shop.system.profile", "command": { "find": "system.profile" },
                    "millis": int(1), "ts": date("2026-11-17T13:30:00Z") },
                { "op": "query", "ns": "local.oplog.rs", "command": { "find": "oplog.rs" }, "millis": int(1),
                    "ts": date("2026-11-17T13:30:00Z") },
                { "op": "command", "ns": "admin.$cmd", "command": { "serverStatus": int(1) }, "millis": int(1),
                    "ts": date("2026-11-17T13:30:00Z") },
            ]);
            assert!(profiler_operations(&documents, MOST_PROFILER_OPERATIONS).operations.is_empty());
        }

        #[test]
        fn keeps_the_operations_of_shop_from_the_server_log_of_the_database_shop_the_most_recent_first() {
            let lines = json!({
                "log": [
                    SLOW_LINE,
                    log_line(&json!({ "ns": "crm.users", "command": { "find": "users" }, "durationMillis": 400 }),
                        "Slow query"),
                    log_line(&json!({ "ns": "shop.orders", "command": { "find": "orders" }, "durationMillis": 200 }),
                        "Slow query"),
                ],
                "totalLinesWritten": int(3),
            });
            let args = json!({ "connection": local_id(), "source": "log", "database": "shop" });
            let list = list_of_read(slow_queries_read(&[recorded("profile-status"), lines], &args));
            let millis: Vec<f64> = list.operations.iter().map(|each| each.millis).collect();
            assert_eq!(millis, vec![200.0, 1840.0]);
        }

        #[test]
        fn reads_the_recorded_server_log_and_says_that_older_lines_were_dropped() {
            let list = log_operations(&recorded("get-log"));
            assert!(!list.operations.is_empty());
            assert!(list.older_lines_dropped);
            assert!(list.operations.iter().any(|each| each.kind == "update"));
        }

        #[test]
        fn gives_each_failure_apart() {
            let args = json!({ "connection": local_id(), "source": "log" });
            let read =
                slow_queries_read(&[recorded("profile-status"), failed("getLog not allowed", Some(8000))], &args);
            assert!(matches!(read.profiler, PartRead::Read { .. }));
            assert_json(
                &read.operations,
                &json!({ "kind": "failed", "failure": { "message": "getLog not allowed", "code": 8000 } }),
            );
        }
    }
}
