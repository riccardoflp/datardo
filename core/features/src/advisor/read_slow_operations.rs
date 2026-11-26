//! Ported from `src/features/advisor/read-slow-operations.ts`
//! Feature: advisor.read-slow-operations
//!
//! The slow operations the server still remembers on the collections of a scope: from the profiler of each database
//! that has one, from the server log for the others. Started with `{ connection, databases, profiled, collections }`
//! from `advisor.read-indexes` (`collections` as namespaces), and `log: false` to read the profilers' state alone, as
//! `advisor.turn-on-profiler` does. An error of one profiler or of the log is kept in the result and does not fail the
//! read. It changes nothing. Ported from Mongoster's `src/advisor.ts › slowOps`; the reading of a profiler document and
//! of a log line is the Monitor page's (`monitor.read-slow-queries`).

use super::types::{text_arg, texts_arg};
use crate::monitor::parts::ejson::{int, list_of, record_of, text_of};
use crate::monitor::parts::failure::failure_of;
use crate::monitor::parts::requests::{CollectionCall, collection_call, engine_read, split_namespace};
use crate::monitor::parts::slow_query_records::{from_log_line, from_profile_document, is_noise};
use crate::monitor::read_slow_queries::{get_log_request, profile_status_request, profiler_state_of};
use crate::monitor::types::SlowQuery;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::math_min;
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

/// How many of the most recent operations of a profiler are read.
pub const MOST_PROFILER_OPERATIONS: u64 = 5000;

/// What the profiler of one database gave.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ProfilerSource {
    /// The database.
    pub database: String,
    /// Its level, when `{ profile: -1 }` answered.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub level: Option<f64>,
    /// The operations it gave on the collections of the scope.
    pub operations: u64,
    /// The server's message, when its state or its operations could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What the server log gave: its operations on the scope, or the server's message.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum LogSource {
    /// The log was read.
    Read {
        /// Its operations on the scope.
        operations: u64,
    },
    /// The log could not be read.
    Failed {
        /// The server's message.
        message: String,
    },
    /// The log was not asked for.
    NotRead,
}

/// The slow operations of a scope and where they came from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ScopeSlowOperations {
    /// The operations, those of the profilers first.
    pub operations: Vec<SlowQuery>,
    /// What each profiler gave.
    pub profilers: Vec<ProfilerSource>,
    /// What the server log gave.
    pub log: LogSource,
    /// The threshold, in milliseconds: the first one returned.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub threshold: Option<f64>,
    /// The time of the oldest operation returned, in milliseconds since 1970.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub oldest: Option<f64>,
}

/// The profiled databases among the databases, in their order.
fn profiled_of(args: &Json) -> Vec<&str> {
    let profiled: HashSet<&str> = texts_arg(args, "profiled").into_iter().collect();
    texts_arg(args, "databases").into_iter().filter(|database| profiled.contains(database)).collect()
}

fn reads_log(args: &Json) -> bool {
    record_of(args).and_then(|record| record.get("log")) != Some(&Json::Bool(false))
}

/// `db.getSiblingDB("shop").system.profile.find({}).sort({ ts: -1 }).limit(5000)`.
fn profiler_request(database: &str) -> MongoRequest {
    #[allow(clippy::cast_precision_loss, reason = "5,000 is exact")]
    let most = MOST_PROFILER_OPERATIONS as f64;
    collection_call(CollectionCall {
        database: database.to_owned(),
        collection: "system.profile".to_owned(),
        method: "find".to_owned(),
        arguments: vec![json!({}), json!({ "sort": { "ts": int(-1.0) }, "limit": int(most) })],
        limit: Some(MOST_PROFILER_OPERATIONS),
        time_limit_ms: None,
    })
}

/// Feature: advisor.read-slow-operations — the state of each profiler, the profiled ones' operations, the log.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = ConnectionId::from(text_arg(args, "connection").unwrap_or(""));
    let mut requests: Vec<MongoRequest> =
        texts_arg(args, "databases").into_iter().map(profile_status_request).collect();
    requests.extend(profiled_of(args).into_iter().map(profiler_request));
    if reads_log(args) {
        requests.push(get_log_request());
    }
    Ok(ReadStart::Request(engine_read(&connection, requests)))
}

/// The operations of a profiler's reply on the collections of the scope, without the noise.
fn profiler_operations_of(reply: &Json, in_scope: &HashSet<&str>) -> Vec<SlowQuery> {
    list_of(reply)
        .iter()
        .map(from_profile_document)
        .filter(|each| !is_noise(each) && in_scope.contains(each.namespace.as_str()))
        .collect()
}

/// The operations of a reply of `getLog` on the scope, but not on a database whose profiler gave some (rule 3).
fn log_operations_of(reply: &Json, in_scope: &HashSet<&str>, profiled: &HashSet<&str>) -> Vec<SlowQuery> {
    list_of(record_of(reply).and_then(|record| record.get("log")))
        .iter()
        .filter_map(|line| from_log_line(text_of(line).unwrap_or_default()))
        .filter(|operation| {
            !is_noise(operation)
                && in_scope.contains(operation.namespace.as_str())
                && !profiled.contains(split_namespace(&operation.namespace).0.as_str())
        })
        .collect()
}

struct ProfilersRead {
    sources: Vec<ProfilerSource>,
    operations: Vec<SlowQuery>,
    threshold: Option<f64>,
}

fn profilers_of(replies: &[Json], args: &Json, in_scope: &HashSet<&str>) -> ProfilersRead {
    let databases = texts_arg(args, "databases");
    let profiled = profiled_of(args);
    let mut threshold: Option<f64> = None;
    let mut operations: Vec<SlowQuery> = Vec::new();
    let sources = databases
        .iter()
        .enumerate()
        .map(|(index, database)| {
            let status = replies.get(index).unwrap_or(&Json::Null);
            let status_failure = failure_of(status);
            let state = if status_failure.is_none() { Some(profiler_state_of(status)) } else { None };
            if threshold.is_none() {
                threshold = state.map(|state| state.slow_ms);
            }
            let documents: Vec<&Json> = match profiled.iter().position(|each| each == database) {
                Some(at) => vec![replies.get(databases.len() + at).unwrap_or(&Json::Null)],
                None => Vec::new(),
            };
            let failure = status_failure.or_else(|| documents.iter().find_map(|reply| failure_of(reply)));
            let found: Vec<SlowQuery> =
                documents.iter().flat_map(|reply| profiler_operations_of(reply, in_scope)).collect();
            let count = found.len() as u64;
            operations.extend(found);
            ProfilerSource {
                database: (*database).to_owned(),
                level: state.map(|state| state.level),
                operations: count,
                error: failure.map(|failure| failure.message),
            }
        })
        .collect();
    ProfilersRead { sources, operations, threshold }
}

/// The operations, per profiler what it gave, and the log's part, from the replies as JSON.
#[must_use]
pub fn scope_slow_operations(replies: &[Json], args: &Json) -> ScopeSlowOperations {
    let collections = texts_arg(args, "collections");
    let in_scope: HashSet<&str> = collections.into_iter().collect();
    let profilers = profilers_of(replies, args, &in_scope);
    let from_profiler: HashSet<&str> =
        profilers.sources.iter().filter(|each| each.operations > 0).map(|each| each.database.as_str()).collect();
    let log_reply =
        if reads_log(args) { replies.get(texts_arg(args, "databases").len() + profiled_of(args).len()) } else { None };
    let log_failure = log_reply.and_then(failure_of);
    let from_log = match (log_reply, &log_failure) {
        (Some(reply), None) => log_operations_of(reply, &in_scope, &from_profiler),
        _ => Vec::new(),
    };
    let log = match (log_reply, log_failure) {
        (None, _) => LogSource::NotRead,
        (Some(_), None) => LogSource::Read { operations: from_log.len() as u64 },
        (Some(_), Some(failure)) => LogSource::Failed { message: failure.message },
    };
    let mut operations = profilers.operations;
    operations.extend(from_log);
    let oldest = if operations.is_empty() {
        None
    } else {
        Some(operations.iter().fold(f64::INFINITY, |oldest, each| math_min(oldest, each.time)))
    };
    ScopeSlowOperations { operations, profilers: profilers.sources, log, threshold: profilers.threshold, oldest }
}

/// Feature: advisor.read-slow-operations — the operations, per profiler what it gave, and the log's part.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&scope_slow_operations(&replies, args)))
}

/// Feature: advisor.read-slow-operations.
pub const READ_SLOW_OPERATIONS: ReadFeature =
    ReadFeature { id: "advisor.read-slow-operations", request, parse, after: None };

#[cfg(test)]
mod tests {
    mod advisor_read_slow_operations {
        use super::super::*;
        use crate::advisor::testing::{OperationGiven, profile_document, recorded};
        use crate::connection::testing::assert_json;
        use crate::monitor::testing::{context_of, failed, local, requests_of};
        use datardo_shared::js::{date_utc, json_text};

        fn connection() -> String {
            local().saved.id.to_string()
        }

        fn int(value: i64) -> Json {
            crate::monitor::testing::int(value)
        }

        /// A "Slow query" line of the server log on a namespace.
        fn log_line(namespace: &str, iso: Option<&str>, command: Option<Json>) -> String {
            json_text(&json!({
                "t": { "$date": iso.unwrap_or("2026-11-17T12:00:00.000Z") },
                "s": "I",
                "c": "COMMAND",
                "id": 51_803,
                "ctx": "conn12",
                "msg": "Slow query",
                "attr": {
                    "type": "command",
                    "ns": namespace,
                    "command": command.unwrap_or_else(|| json!({ "find": "x", "filter": { "a": 1 } })),
                    "planSummary": "COLLSCAN",
                    "durationMillis": 250,
                    "docsExamined": 900,
                    "nreturned": 1,
                },
            }))
        }

        fn log(lines: &[String]) -> Json {
            json!({ "totalLinesWritten": int(lines.len() as i64), "log": lines, "ok": int(1) })
        }

        fn status(level: i64, slowms: i64) -> Json {
            json!({ "was": int(level), "slowms": int(slowms), "sampleRate": int(1), "ok": int(1) })
        }

        fn shop_and_crm() -> Json {
            json!({
                "connection": connection(),
                "databases": ["crm", "shop"],
                "profiled": ["shop"],
                "collections": ["crm.users", "shop.orders", "shop.customers"],
            })
        }

        fn sources(read: &ScopeSlowOperations) -> Vec<(Json, &str)> {
            read.operations.iter().map(|each| (to_json(&each.source), each.namespace.as_str())).collect()
        }

        #[test]
        fn with_shop_profiled_and_crm_not_the_5_000_most_recent_documents_of_shop_are_read_and_not_crm_system_profile()
        {
            let sent = requests_of(request(&context_of("advisor.read-slow-operations"), &shop_and_crm()));
            let shown: Vec<Json> =
                sent.iter().map(|each| json!([each.database, each.collection, each.method, each.arguments])).collect();
            assert_eq!(
                shown,
                vec![
                    json!(["crm", null, "runCommand", [{ "profile": int(-1) }]]),
                    json!(["shop", null, "runCommand", [{ "profile": int(-1) }]]),
                    json!(["shop", "system.profile", "find", [{}, { "sort": { "ts": int(-1) }, "limit": int(5000) }]]),
                    json!(["admin", null, "runCommand", [{ "getLog": "global" }]]),
                ]
            );
            assert_eq!(sent[2].limit, Some(5000));
        }

        #[test]
        fn a_log_line_on_shop_orders_is_left_out_when_the_profiler_of_shop_gave_operations_and_kept_when_it_gave_none()
        {
            let lines = log(&[log_line("shop.orders", None, None), log_line("crm.users", None, None)]);
            let document =
                profile_document(&OperationGiven { filter: Some(json!({ "b": int(1) })), ..OperationGiven::default() });
            let gave = scope_slow_operations(
                &[status(0, 100), status(1, 100), json!([document]), lines.clone()],
                &shop_and_crm(),
            );
            assert_eq!(sources(&gave), vec![(json!("profiler"), "shop.orders"), (json!("log"), "crm.users")]);
            assert_eq!(gave.log, LogSource::Read { operations: 1 });
            let none = scope_slow_operations(&[status(0, 100), status(1, 100), json!([]), lines], &shop_and_crm());
            assert_eq!(sources(&none), vec![(json!("log"), "shop.orders"), (json!("log"), "crm.users")]);
        }

        #[test]
        fn for_the_scope_shop_orders_an_operation_on_shop_customers_is_not_returned() {
            let args = json!({ "connection": connection(), "databases": ["shop"], "profiled": ["shop"],
                "collections": ["shop.orders"] });
            let documents = json!([
                profile_document(&OperationGiven {
                    namespace: Some("shop.customers".to_owned()),
                    ..OperationGiven::default()
                }),
                profile_document(&OperationGiven {
                    namespace: Some("shop.orders".to_owned()),
                    ..OperationGiven::default()
                }),
            ]);
            let read = scope_slow_operations(&[status(1, 100), documents, log(&[])], &args);
            let namespaces: Vec<&str> = read.operations.iter().map(|each| each.namespace.as_str()).collect();
            assert_eq!(namespaces, vec!["shop.orders"]);
        }

        #[test]
        fn a_server_status_an_operation_on_shop_system_profile_and_one_on_local_oplog_rs_are_not_returned() {
            let mut args = shop_and_crm();
            args["collections"] =
                json!(["crm.users", "shop.orders", "shop.customers", "shop.system.profile", "local.oplog.rs"]);
            let lines = log(&[
                log_line("admin.$cmd", None, Some(json!({ "serverStatus": 1 }))),
                log_line("shop.system.profile", None, None),
                log_line("local.oplog.rs", None, None),
            ]);
            assert!(
                scope_slow_operations(&[status(0, 100), status(0, 100), json!([]), lines], &args).operations.is_empty()
            );
        }

        #[test]
        fn with_the_profiler_of_shop_at_level_0_and_an_empty_system_profile_shop_says_level_0_and_0_operations() {
            let read = scope_slow_operations(&[status(0, 100), status(0, 100), json!([]), log(&[])], &shop_and_crm());
            assert_json(
                &read.profilers,
                &json!([
                    { "database": "crm", "level": 0, "operations": 0 },
                    { "database": "shop", "level": 0, "operations": 0 },
                ]),
            );
        }

        #[test]
        fn when_get_log_is_refused_the_profiler_operations_are_returned_with_the_error_of_the_log_beside_them() {
            let refused = failed("not authorized on admin to execute command { getLog: \"global\" }", Some(13));
            let document = profile_document(&OperationGiven::default());
            let read =
                scope_slow_operations(&[status(0, 100), status(1, 100), json!([document]), refused], &shop_and_crm());
            assert_eq!(read.operations.len(), 1);
            assert_eq!(
                read.log,
                LogSource::Failed {
                    message: "not authorized on admin to execute command { getLog: \"global\" }".to_owned()
                }
            );
        }

        #[test]
        fn an_error_of_one_profiler_is_kept_beside_its_database_and_does_not_fail_the_read() {
            let read = scope_slow_operations(
                &[
                    status(0, 100),
                    failed("profile refused", Some(13)),
                    failed("find refused", Some(13)),
                    log(&[log_line("crm.users", None, None)]),
                ],
                &shop_and_crm(),
            );
            assert_json(
                &read.profilers[1],
                &json!({ "database": "shop", "operations": 0, "error": "profile refused" }),
            );
            assert_eq!(read.operations.len(), 1);
        }

        #[test]
        fn the_oldest_of_operations_of_09_00_11_30_and_12_00_is_09_00_the_threshold_is_the_first_one_returned() {
            let at = |hours: i64, minutes: f64| date_utc(2026, 10, 17, hours) + minutes * 60_000.0;
            let documents = json!([
                profile_document(&OperationGiven { time: Some(at(12, 0.0)), ..OperationGiven::default() }),
                profile_document(&OperationGiven { time: Some(at(11, 30.0)), ..OperationGiven::default() }),
                profile_document(&OperationGiven { time: Some(at(9, 0.0)), ..OperationGiven::default() }),
            ]);
            let read = scope_slow_operations(&[status(0, 250), status(1, 100), documents, log(&[])], &shop_and_crm());
            assert_eq!(read.oldest, Some(at(9, 0.0)));
            assert_eq!(read.threshold, Some(250.0));
        }

        #[test]
        fn with_log_false_only_the_state_of_each_profiler_is_asked() {
            let args = json!({ "connection": connection(), "databases": ["shop"], "profiled": [], "collections": [],
                "log": false });
            assert_eq!(requests_of(request(&context_of("advisor.read-slow-operations"), &args)).len(), 1);
            assert_json(
                &scope_slow_operations(&[status(0, 250)], &args),
                &json!({
                    "operations": [],
                    "profilers": [{ "database": "shop", "level": 0, "operations": 0 }],
                    "log": { "kind": "not-read" },
                    "threshold": 250,
                }),
            );
        }

        #[test]
        fn the_replies_recorded_from_mongodb_8_2_give_the_finds_and_the_aggregate_on_shop_orders_from_the_profiler() {
            let args = json!({ "connection": connection(), "databases": ["shop"], "profiled": ["shop"],
                "collections": ["shop.orders"] });
            let read = scope_slow_operations(
                &[recorded("profile-status"), recorded("system-profile"), recorded("get-log")],
                &args,
            );
            assert_json(
                &read.profilers,
                &json!([{ "database": "shop", "level": 2, "operations": read.operations.len() }]),
            );
            assert_eq!(read.threshold, Some(100.0));
            assert_eq!(read.log, LogSource::Read { operations: 0 });
            let kinds: HashSet<&str> = read.operations.iter().map(|each| each.kind.as_str()).collect();
            assert_eq!(kinds, HashSet::from(["find", "aggregate", "count", "listIndexes"]));
            let kept = scope_slow_operations(&[recorded("profile-status"), json!([]), recorded("get-log")], &args);
            assert!(matches!(kept.log, LogSource::Read { operations } if operations > 0));
            assert!(kept.operations.iter().all(|each| each.namespace == "shop.orders"));
        }
    }
}
