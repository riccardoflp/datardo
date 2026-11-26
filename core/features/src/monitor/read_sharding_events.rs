//! Ported from `src/features/monitor/read-sharding-events.ts`
//! Feature: monitor.read-sharding-events
//!
//! The last migrations, splits, merges and balancer rounds, newest first:
//! `db.getSiblingDB("config").changelog.find(<filter>).sort({ time: -1 }).limit(100).maxTimeMS(15000)` and, when no
//! namespace is asked for, the same of `config.actionlog` (the balancer's rounds, which are not about one
//! collection), merged by time. Started with `{ connection, text, show }`, `show` being `balancer` (to start with) or
//! `every`. Ported from Mongoster's `src/sharding.ts › shardingEvents`, `shardingEvent`.

use super::oplog_summary::{LONGEST_SUMMARY, clipped, shell_text};
use super::parts::ejson::{JsonRecord, date_of, first_present, int, is_record, list_of, number_of, record_of, text_of};
use super::parts::failure::{Failure, PartRead, failure_of, short_message};
use super::parts::requests::{
    CLUSTER_TIME_LIMIT_MS, CollectionCall, collection_call, engine_read, escape_regular_expression,
};
use super::parts::units::{count_text, counted};
use super::text::sharding::events as words;
use super::types::{read_connection, text_arg};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::json::{Json, serialize_js_number, to_json};
use datardo_shared::text_units::{js_number_text, js_trim};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::LazyLock;

/// How many events are read from each collection, and kept.
pub const EVENTS_AT_MOST: usize = 100;

/// The events of **Migrations, splits, balancer**.
pub const BALANCER_EVENTS: &str =
    "^(moveChunk|moveRange|split|multi-split|merge|autoMerge|balancer|rangeDeletion|cleanUpOrphaned)";

/// The choices of **Show**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventScope {
    /// Migrations, splits, balancer.
    Balancer,
    /// Every event.
    Every,
}

/// An event of the cluster.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ShardingEvent {
    /// Its `_id` in mongosh syntax.
    pub key: String,
    /// In milliseconds since 1970; 0 when the entry has none.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// What happened.
    pub what: String,
    /// The namespace.
    pub namespace: String,
    /// The shard, or the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shard: Option<String>,
    /// What it did.
    pub summary: String,
    /// Whether it failed.
    pub failure: bool,
    /// Whether it comes from `config.actionlog`.
    pub action: bool,
    /// The whole entry.
    pub entry: Json,
}

/// The empty object TypeScript's `recordOf` reads where a value is not one.
static EMPTY: LazyLock<JsonRecord> = LazyLock::new(JsonRecord::new);

fn record(value: Option<&Json>) -> &JsonRecord {
    record_of(value).unwrap_or(&EMPTY)
}

fn scope_of(args: &Json) -> EventScope {
    if text_arg(args, "show") == Some("every") { EventScope::Every } else { EventScope::Balancer }
}

/// The filter of **Show** and of the text: the namespace itself with a dot, else every collection of the database.
#[must_use]
pub fn events_filter(typed: &str, scope: EventScope) -> Json {
    let name = js_trim(typed);
    let mut filter = JsonRecord::new();
    if scope == EventScope::Balancer {
        filter.insert("what".to_owned(), json!({ "$regex": BALANCER_EVENTS }));
    }
    if !name.is_empty() {
        let ns = if name.contains('.') {
            Json::String(name.to_owned())
        } else {
            json!({ "$regex": format!("^{}\\.", escape_regular_expression(name)) })
        };
        filter.insert("ns".to_owned(), ns);
    }
    Json::Object(filter)
}

fn events_call(collection: &str, filter: Json) -> MongoRequest {
    collection_call(CollectionCall {
        database: "config".to_owned(),
        collection: collection.to_owned(),
        method: "find".to_owned(),
        arguments: vec![filter, json!({ "sort": { "time": int(-1.0) }, "limit": int(100.0) })],
        limit: Some(100),
        time_limit_ms: Some(CLUSTER_TIME_LIMIT_MS),
    })
}

/// Feature: monitor.read-sharding-events — `config.changelog`, and `config.actionlog` when no namespace is asked.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let typed = text_arg(args, "text").unwrap_or_default();
    let mut requests = vec![events_call("changelog", events_filter(typed, scope_of(args)))];
    if js_trim(typed).is_empty() {
        requests.push(events_call("actionlog", json!({})));
    }
    Ok(ReadStart::Request(engine_read(&read_connection(args), requests)))
}

fn range(min: Option<&Json>, max: Option<&Json>) -> String {
    match min {
        None => String::new(),
        Some(min) => format!("{} → {}", shell_text(min), shell_text(max.unwrap_or(&Json::Null))),
    }
}

fn move_parts(details: &JsonRecord) -> Vec<String> {
    let from = text_of(details.get("from"));
    let to = text_of(details.get("to"));
    let cloned = number_of(record(details.get("counts")).get("cloned"));
    let note = text_of(details.get("note"));
    vec![
        range(details.get("min"), details.get("max")),
        if from.is_none() && to.is_none() {
            String::new()
        } else {
            format!("{} → {}", from.unwrap_or("?"), to.unwrap_or("?"))
        },
        cloned.map(|cloned| words::documents_copied(&count_text(cloned))).unwrap_or_default(),
        note.filter(|note| *note != "success").map(str::to_owned).unwrap_or_default(),
    ]
}

fn round_parts(details: &JsonRecord) -> Vec<String> {
    let moved = number_of(details.get("chunksMoved"));
    let candidates = number_of(details.get("candidateChunks"));
    let time = number_of(details.get("executionTimeMillis"));
    vec![
        moved.map(|moved| counted(moved, words::CHUNK_MOVED, words::CHUNKS_MOVED)).unwrap_or_default(),
        candidates.map(|count| counted(count, words::CANDIDATE, words::CANDIDATES)).unwrap_or_default(),
        time.map(|time| words::milliseconds(&count_text(time))).unwrap_or_default(),
    ]
}

fn detail_parts(what: &str, details: &JsonRecord) -> Vec<String> {
    if what.starts_with("moveChunk") || what.starts_with("moveRange") {
        return move_parts(details);
    }
    match what {
        "split" => {
            let point = record(details.get("left")).get("max");
            let before = record(details.get("before"));
            vec![
                point.map(|point| words::at(&shell_text(point))).unwrap_or_default(),
                range(before.get("min"), before.get("max")),
            ]
        }
        "multi-split" => {
            let chunk = record(details.get("chunk"));
            let number = number_of(details.get("number")).map_or_else(|| "?".to_owned(), js_number_text);
            let total = number_of(details.get("of")).map_or_else(|| "?".to_owned(), js_number_text);
            vec![words::of(&number, &total), range(chunk.get("min"), chunk.get("max"))]
        }
        "balancer.round" => round_parts(details),
        _ if details.is_empty() => Vec::new(),
        _ => vec![shell_text(&Json::Object(details.clone()))],
    }
}

fn error_message_of(details: &JsonRecord) -> Option<String> {
    let message = first_present(Some(details), &["errmsg", "errMsg", "error"])?;
    match message {
        Json::Bool(false) => None,
        Json::String(text) if text.is_empty() => None,
        Json::String(text) => Some(text.clone()),
        other => Some(shell_text(other)),
    }
}

/// Whether an event is a failure: an `.error`, an error message, a migration not noted `success`, an error flag.
fn is_failure(what: &str, details: &JsonRecord, message: Option<&str>) -> bool {
    let note = text_of(details.get("note"));
    what.ends_with(".error")
        || message.is_some()
        || ((what == "moveChunk.from" || what == "moveChunk.to") && note.is_some_and(|note| note != "success"))
        || details.get("errorOccured") == Some(&Json::Bool(true))
        || details.get("errorOccurred") == Some(&Json::Bool(true))
}

/// An event, from an entry of `config.changelog` or of `config.actionlog` (`action`).
#[must_use]
pub fn sharding_event(entry: &Json, action: bool) -> ShardingEvent {
    let fields = record(Some(entry));
    let details = record(fields.get("details"));
    let what = text_of(fields.get("what")).unwrap_or_default();
    let message = error_message_of(details);
    let mut parts = detail_parts(what, details);
    parts.push(message.clone().unwrap_or_default());
    let summary = parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
    let shard = text_of(fields.get("shard")).or_else(|| text_of(fields.get("server")));
    ShardingEvent {
        key: shell_text(fields.get("_id").unwrap_or(&Json::Null)),
        time: date_of(fields.get("time")).unwrap_or(0.0),
        what: what.to_owned(),
        namespace: text_of(fields.get("ns")).unwrap_or_default().to_owned(),
        shard: shard.filter(|shard| !shard.is_empty()).map(str::to_owned),
        summary: clipped(&summary, LONGEST_SUMMARY),
        failure: is_failure(what, details, message.as_deref()),
        action,
        entry: entry.clone(),
    }
}

/// The 100 most recent events, newest first, or the error of the read, from the replies as JSON.
#[must_use]
pub fn sharding_events(replies: &[Json]) -> PartRead<Vec<ShardingEvent>> {
    let names = ["config.changelog", "config.actionlog"];
    for (index, reply) in replies.iter().enumerate() {
        if let Some(failure) = failure_of(reply) {
            let name = names.get(index).unwrap_or(&names[0]);
            let message = words::failed(name, &short_message(&failure.message));
            return PartRead::Failed { failure: Failure { message, ..failure } };
        }
    }
    let changes = replies.first();
    let actions = replies.get(1);
    let mut events: Vec<ShardingEvent> = list_of(changes)
        .iter()
        .filter(|entry| is_record(*entry))
        .map(|entry| sharding_event(entry, false))
        .chain(list_of(actions).iter().filter(|entry| is_record(*entry)).map(|entry| sharding_event(entry, true)))
        .collect();
    events.sort_by(|one, other| other.time.partial_cmp(&one.time).unwrap_or(std::cmp::Ordering::Equal));
    events.truncate(EVENTS_AT_MOST);
    PartRead::Read { value: events }
}

/// Feature: monitor.read-sharding-events — the 100 most recent events, newest first, or the error of the read.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&sharding_events(&replies)))
}

/// Feature: monitor.read-sharding-events.
pub const READ_SHARDING_EVENTS: ReadFeature =
    ReadFeature { id: "monitor.read-sharding-events", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_read_sharding_events {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::parts::ejson::js_date_parse;
        use crate::monitor::sharding_replies::{actionlog, changelog};
        use crate::monitor::testing::{cluster, context_on, date, failed, int, monitor_state, requests_of};

        fn context() -> Context {
            context_on("monitor.read-sharding-events", &cluster(), monitor_state())
        }

        fn balancer_what() -> Json {
            json!({ "what": { "$regex":
                "^(moveChunk|moveRange|split|multi-split|merge|autoMerge|balancer|rangeDeletion|cleanUpOrphaned)" } })
        }

        fn many(count: usize, start: usize) -> Json {
            let base = js_date_parse("2026-11-17T10:00:00Z").unwrap();
            Json::Array(
                (0..count)
                    .map(|index| {
                        let at = base + ((start + index) as f64) * 1000.0;
                        json!({ "_id": format!("e{}", start + index), "time": { "$date": { "$numberLong":
                            js_number_text(at) } }, "what": "split", "ns": "shop.orders", "details": {} })
                    })
                    .collect(),
            )
        }

        #[test]
        fn reads_both_collections_with_the_limit_100_and_keeps_at_most_100_events_newest_first() {
            let sent =
                requests_of(request(&context(), &json!({ "connection": "c-cluster", "text": "", "show": "balancer" })));
            let collections: Vec<_> = sent.iter().map(|each| each.collection.as_deref()).collect();
            assert_eq!(collections, [Some("changelog"), Some("actionlog")]);
            assert_match(&sent[0], &json!({ "database": "config", "limit": 100, "timeLimitMs": 15_000 }));
            assert_eq!(
                sent[0].arguments,
                vec![
                    balancer_what(),
                    json!({ "sort": { "time": { "$numberInt": "-1" } }, "limit": { "$numberInt": "100" } })
                ]
            );
            assert_eq!(sent[1].arguments[0], json!({}));
            let PartRead::Read { value: events } = sharding_events(&[many(100, 0), many(100, 100)]) else {
                panic!("Expected the events.");
            };
            assert_eq!(events.len(), 100);
            assert_eq!(events[0].key, "\"e199\"");
            let times: Vec<f64> = events.iter().map(|event| event.time).collect();
            let mut sorted = times.clone();
            sorted.sort_by(|a, b| b.partial_cmp(a).unwrap());
            assert_eq!(times, sorted);
        }

        #[test]
        fn filters_by_ns_shop_orders_with_that_text_and_does_not_read_config_actionlog() {
            let sent = requests_of(request(
                &context(),
                &json!({ "connection": "c-cluster", "text": "shop.orders", "show": "balancer" }),
            ));
            assert_eq!(sent.len(), 1);
            let mut expected = balancer_what();
            expected["ns"] = json!("shop.orders");
            assert_eq!(sent[0].arguments[0], expected);
            assert_eq!(events_filter("shop", EventScope::Every), json!({ "ns": { "$regex": "^shop\\." } }));
            assert_eq!(events_filter("", EventScope::Every), json!({}));
        }

        #[test]
        fn summarizes_a_move_chunk_commit_as_a_0_a_100_shard01_shard02_12_400_documents_copied() {
            let event = sharding_event(&changelog()[0], false);
            assert_match(
                &event,
                &json!({ "what": "moveChunk.commit", "namespace": "shop.orders", "shard": "shard01",
                    "summary": "{ a: 0 } → { a: 100 } · shard01 → shard02 · 12,400 documents copied",
                    "failure": false }),
            );
        }

        #[test]
        fn makes_a_move_chunk_from_with_the_note_aborted_a_failure_with_aborted_in_its_summary() {
            let event = sharding_event(&changelog()[1], false);
            assert!(event.failure);
            assert_eq!(event.summary, "{ a: 100 } → { a: 200 } · shard01 → shard02 · aborted");
        }

        #[test]
        fn summarizes_a_balancer_round_as_1_chunk_moved_5_candidates_340_ms() {
            let event = sharding_event(&actionlog()[0], true);
            assert_match(
                &event,
                &json!({ "summary": "1 chunk moved · 5 candidates · 340 ms", "failure": false, "action": true }),
            );
            assert_eq!(event.shard.as_deref(), Some("cfg1"));
        }

        #[test]
        fn summarizes_a_split_a_multi_split_another_event_and_an_error_message() {
            assert_eq!(sharding_event(&changelog()[2], false).summary, "at { a: 50 } · { a: 0 } → { a: 100 }");
            let multi = sharding_event(
                &json!({ "what": "multi-split", "time": date("2026-11-17T13:00:00Z"),
                    "details": { "number": int(2), "of": int(5), "chunk": { "min": { "a": int(0) }, "max": { "a": int(10) } } } }),
                false,
            );
            assert_eq!(multi.summary, "2 of 5 · { a: 0 } → { a: 10 }");
            let other = sharding_event(&json!({ "what": "dropCollection", "details": { "note": "x" } }), false);
            assert_eq!(other.summary, "{ note: \"x\" }");
            let error = sharding_event(&json!({ "what": "moveChunk.error", "details": { "errmsg": "boom" } }), false);
            assert_match(&error, &json!({ "summary": "boom", "failure": true }));
            let round =
                sharding_event(&json!({ "what": "balancer.round", "details": { "errorOccurred": true } }), false);
            assert!(round.failure);
        }

        #[test]
        fn shows_config_changelog_the_server_s_message_when_the_read_fails() {
            let read = sharding_events(&[
                failed("not authorized on config to execute command { find: \"changelog\" }", Some(13)),
                json!([]),
            ]);
            assert_eq!(
                to_json(&read),
                json!({ "kind": "failed", "failure": { "message": "config.changelog: not authorized on config",
                    "code": 13 } })
            );
        }
    }
}
