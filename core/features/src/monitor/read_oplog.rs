//! Ported from `src/features/monitor/read-oplog.ts`
//! Feature: monitor.read-oplog
//!
//! The most recent replicated operations, newest first, narrowed to a database or a collection and to a kind of
//! operation: `db.getSiblingDB("local").oplog.rs.find(<filter>).sort({ $natural: -1 }).limit(51).maxTimeMS(10000)`, one
//! entry more than **Last**, which only says that there are more. Started with `{ connection, text, operation, last }`.
//! Ported from Mongoster's `src/monitor.ts › loadOplog`; `src/replication.ts › oplogFilter`.

use super::oplog_summary::{OplogRow, oplog_row};
use super::parts::ejson::{int, list_of};
use super::parts::failure::{Failure, PartRead, failed_part, failure_of, read_value};
use super::parts::requests::{CollectionCall, collection_call, engine_read, escape_regular_expression};
use super::text;
use super::types::{number_arg, read_connection, text_arg};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How long the read may take on the server, in milliseconds.
pub const OPLOG_TIME_LIMIT_MS: u64 = 10_000;

/// The choices of **Last**.
pub const OPLOG_LIMITS: [u64; 3] = [50, 200, 1000];

/// The choices of **Operation**: all but no-ops (to start with), one kind, or everything.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum OplogOperation {
    AllButNoops,
    Insert,
    Update,
    Delete,
    Command,
    Noop,
    Everything,
}

/// The choices of **Operation** in the order of the list.
pub const OPLOG_OPERATIONS: [OplogOperation; 7] = [
    OplogOperation::AllButNoops,
    OplogOperation::Insert,
    OplogOperation::Update,
    OplogOperation::Delete,
    OplogOperation::Command,
    OplogOperation::Noop,
    OplogOperation::Everything,
];

impl OplogOperation {
    /// The choice as the arguments write it: `all-but-noops`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AllButNoops => "all-but-noops",
            Self::Insert => "insert",
            Self::Update => "update",
            Self::Delete => "delete",
            Self::Command => "command",
            Self::Noop => "noop",
            Self::Everything => "everything",
        }
    }

    /// The `op` of the entries of one kind.
    fn op(self) -> Option<&'static str> {
        match self {
            Self::Insert => Some("i"),
            Self::Update => Some("u"),
            Self::Delete => Some("d"),
            Self::Command => Some("c"),
            Self::Noop => Some("n"),
            Self::AllButNoops | Self::Everything => None,
        }
    }
}

/// What the read gives: the rows, newest first, and whether there are more.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OplogEntries {
    /// The rows, newest first.
    pub rows: Vec<OplogRow>,
    /// Whether there are more.
    pub more: bool,
}

fn operation_of(args: &Json) -> OplogOperation {
    let asked = text_arg(args, "operation");
    OPLOG_OPERATIONS.into_iter().find(|each| Some(each.as_str()) == asked).unwrap_or(OplogOperation::AllButNoops)
}

/// The filter of the text and of **Operation**; the second branch of `$or` finds the operations of transactions.
#[must_use]
pub fn oplog_filter(typed: &str, operation: OplogOperation) -> Json {
    let mut filter = JsonObject::new();
    if operation == OplogOperation::AllButNoops {
        filter.insert("op".to_owned(), json!({ "$ne": "n" }));
    } else if let Some(op) = operation.op() {
        filter.insert("op".to_owned(), json!(op));
    }
    let name = js_trim(typed);
    if name.is_empty() {
        return Json::Object(filter);
    }
    let matched = if name.contains('.') {
        json!(name)
    } else {
        json!({ "$regex": format!("^{}\\.", escape_regular_expression(name)) })
    };
    filter.insert("$or".to_owned(), json!([{ "ns": matched }, { "o.applyOps.ns": matched }]));
    Json::Object(filter)
}

/// The **Last** asked for: 50, 200 or 1,000.
#[must_use]
pub fn last_of(args: &Json) -> u64 {
    let asked = number_arg(args, "last");
    #[allow(clippy::cast_precision_loss, reason = "the limits are small whole numbers")]
    OPLOG_LIMITS.into_iter().find(|each| Some(*each as f64) == asked).unwrap_or(50)
}

/// Feature: monitor.read-oplog — the one `find`, with one entry more than **Last**.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let last = last_of(args);
    #[allow(clippy::cast_precision_loss, reason = "the limits are small whole numbers")]
    let limit = (last + 1) as f64;
    let find = collection_call(CollectionCall {
        database: "local".to_owned(),
        collection: "oplog.rs".to_owned(),
        method: "find".to_owned(),
        arguments: vec![
            oplog_filter(text_arg(args, "text").unwrap_or_default(), operation_of(args)),
            json!({ "sort": { "$natural": int(-1.0) }, "limit": int(limit) }),
        ],
        limit: Some(last + 1),
        time_limit_ms: Some(OPLOG_TIME_LIMIT_MS),
    });
    Ok(ReadStart::Request(engine_read(&read_connection(args), vec![find])))
}

/// Whether a failure is the time limit: `MaxTimeMSExpired` (code 50), or a message that says so.
fn is_time_limit(code: Option<f64>, message: &str) -> bool {
    let lowered = message.to_lowercase();
    code == Some(50.0)
        || lowered.contains("maxtimemsexpired")
        || lowered.contains("time limit")
        || lowered.contains("timed out")
}

/// The rows, or the error of the read, from the replies as JSON.
#[must_use]
pub fn oplog_read(replies: &[Json], args: &Json) -> PartRead<OplogEntries> {
    let reply = replies.first().unwrap_or(&Json::Null);
    if let Some(failure) = failure_of(reply) {
        let message = if is_time_limit(failure.code, &failure.message) {
            text::replication::oplog_too_slow(&failure.message)
        } else {
            failure.message.clone()
        };
        return failed_part(Failure { message, ..failure });
    }
    let last = usize::try_from(last_of(args)).unwrap_or(usize::MAX);
    let entries = list_of(reply);
    read_value(OplogEntries { rows: entries.iter().take(last).map(oplog_row).collect(), more: entries.len() > last })
}

/// Feature: monitor.read-oplog — the rows, or the error of the read.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&oplog_read(&replies, args)))
}

/// Feature: monitor.read-oplog.
pub const READ_OPLOG: ReadFeature = ReadFeature { id: "monitor.read-oplog", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_read_oplog {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::parts::failure::value_of_part;
        use crate::monitor::testing::{context_of, failed, local, recorded, requests_of, timestamp};

        fn entries(count: i64) -> Json {
            Json::from(
                (0..count)
                    .map(|index| {
                        json!({ "ts": timestamp(1_763_366_400, count - index), "op": "i", "ns": "shop.users",
                        "o": { "_id": index } })
                    })
                    .collect::<Vec<_>>(),
            )
        }

        /// Whether a pattern of the filters (`^` and a name escaped, then `\.`) finds a namespace.
        fn pattern_matches(pattern: &str, namespace: &str) -> bool {
            let Some(rest) = pattern.strip_prefix('^') else {
                return false;
            };
            let mut literal = String::new();
            let mut characters = rest.chars();
            while let Some(character) = characters.next() {
                if character == '\\' {
                    literal.extend(characters.next());
                } else {
                    literal.push(character);
                }
            }
            namespace.starts_with(&literal)
        }

        /// Whether a filter of the oplog finds an entry, for the parts the filter uses.
        fn finds(filter: &Json, namespace: &str, apply_ops: &[&str]) -> bool {
            let matches = |wanted: &Json, ns: &str| match wanted {
                Json::String(name) => name == ns,
                _ => pattern_matches(wanted["$regex"].as_str().unwrap(), ns),
            };
            filter["$or"].as_array().unwrap().iter().any(|branch| match branch.get("ns") {
                Some(wanted) => matches(wanted, namespace),
                None => apply_ops.iter().any(|ns| matches(&branch["o.applyOps.ns"], ns)),
            })
        }

        #[test]
        fn gives_the_filters_of_the_card_s_table() {
            assert_eq!(oplog_filter("", OplogOperation::AllButNoops), json!({ "op": { "$ne": "n" } }));
            assert_eq!(oplog_filter("", OplogOperation::Everything), json!({}));
            assert_eq!(oplog_filter("", OplogOperation::Update), json!({ "op": "u" }));
            assert_eq!(
                oplog_filter("shop", OplogOperation::AllButNoops),
                json!({ "op": { "$ne": "n" },
                    "$or": [{ "ns": { "$regex": "^shop\\." } }, { "o.applyOps.ns": { "$regex": "^shop\\." } }] })
            );
            assert_eq!(
                oplog_filter("shop.users", OplogOperation::Delete),
                json!({ "op": "d", "$or": [{ "ns": "shop.users" }, { "o.applyOps.ns": "shop.users" }] })
            );
            assert_eq!(
                oplog_filter("my.db", OplogOperation::Everything),
                json!({ "$or": [{ "ns": "my.db" }, { "o.applyOps.ns": "my.db" }] })
            );
        }

        #[test]
        fn sends_201_with_last_at_200_and_201_entries_give_200_rows_and_the_mark_that_there_are_more() {
            let sent = requests_of(request(
                &context_of("monitor.read-oplog"),
                &json!({ "connection": local().saved.id, "text": "", "operation": "everything", "last": 200 }),
            ));
            assert_match(
                &sent[0],
                &json!({ "database": "local", "collection": "oplog.rs", "limit": 201, "timeLimitMs": 10_000 }),
            );
            assert_eq!(
                sent[0].arguments[1],
                json!({ "sort": { "$natural": { "$numberInt": "-1" } }, "limit": { "$numberInt": "201" } })
            );
            let read = oplog_read(&[entries(201)], &json!({ "last": 200 }));
            let value = value_of_part(Some(&read)).unwrap();
            assert_eq!((value.rows.len(), value.more), (200, true));
            let fewer = oplog_read(&[entries(12)], &json!({ "last": 50 }));
            let value = value_of_part(Some(&fewer)).unwrap();
            assert_eq!((value.rows.len(), value.more), (12, false));
        }

        #[test]
        fn finds_an_insert_into_shop_users_inside_a_transaction_by_the_text_shop_users() {
            let filter = oplog_filter("shop.users", OplogOperation::AllButNoops);
            assert!(finds(&filter, "admin.$cmd", &["shop.users"]));
        }

        #[test]
        fn does_not_find_a_bc_with_the_text_a_b() {
            let filter = oplog_filter("a.b", OplogOperation::Everything);
            assert!(finds(&filter, "a.b", &[]));
            assert!(!finds(&filter, "a.bc", &[]));
        }

        #[test]
        fn escapes_the_characters_of_a_regular_expression_in_a_database_name() {
            assert_match(
                &oplog_filter("a+b", OplogOperation::Everything),
                &json!({ "$or": [{ "ns": { "$regex": "^a\\+b\\." } }, {}] }),
            );
        }

        #[test]
        fn says_that_few_entries_match_and_the_oplog_is_long_when_max_time_ms_stops_the_read() {
            let read = oplog_read(&[failed("operation exceeded time limit", Some(50))], &json!({ "last": 50 }));
            let PartRead::Failed { failure } = read else { panic!("not failed") };
            assert_eq!(
                failure.message,
                "Few entries match and the oplog is long: reading it took more than 10 s. operation exceeded time limit"
            );
            let other = oplog_read(&[failed("not authorized on local", Some(13))], &json!({ "last": 50 }));
            let PartRead::Failed { failure } = other else { panic!("not failed") };
            assert_eq!(failure.message, "not authorized on local");
        }

        #[test]
        fn reads_the_recorded_entries_of_shop_newest_first() {
            let read = oplog_read(&[recorded("oplog-recent")], &json!({ "last": 50 }));
            let value = value_of_part(Some(&read)).unwrap();
            assert!(value.rows.len() > 5);
            assert!(!value.more);
            let times: Vec<f64> = value.rows.iter().map(|row| row.time).collect();
            assert!(times.windows(2).all(|pair| pair[0] >= pair[1]));
        }
    }
}
