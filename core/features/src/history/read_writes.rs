//! Ported from `src/features/history/read-writes.ts`
//! Feature: history.read-writes
//!
//! Reads a document's writes from the oplog backwards from the newest oplog entry, in windows of time that grow, until
//! it has 100 writes, its 8 seconds are up or the oplog's first oplog entry is reached, so that a large oplog is never
//! read whole. Each *read* takes up where the one before stopped (**Load older**).
//!
//! One window is one Read: `request` sends the query of the window, `parse` gives the writes of the document it found.
//! What drives the windows (the app) starts a read with [`first_window`], sends each window, and asks
//! [`after_window`] whether the read goes on with the next window or stops, and where; an error of a window goes to
//! [`window_failed`]. Every value is kept as stored: the `_id` and the timestamps are canonical Extended JSON.

use super::document_writes::{document_writes, id_key, timestamp_of};
use super::oplog_window::{OplogEnds, Refusal, error_facts, is_not_authorized};
use super::own_writes::RecordedOperation;
use super::text::oplog_text;
use super::types::{DocumentWrite, object_of};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, js_number, serialize_js_number, to_json};
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The most writes of the document one read returns, give or take those of the oplog entry that completes them.
pub const MOST_WRITES: f64 = 100.0;

/// How long one read may take, in milliseconds.
pub const READ_TIME_MS: f64 = 8000.0;

/// The seconds of oplog the first window of the first read covers; each next window of a read is 4 times longer.
pub const FIRST_SPAN_SECONDS: f64 = 3600.0;

/// How much longer each next window of a read is.
pub const SPAN_GROWTH: f64 = 4.0;

/// The least time a query is given on the server, in milliseconds.
pub const LEAST_QUERY_MS: f64 = 500.0;

/// The oplog entries the server sends in one batch.
pub const BATCH_SIZE: u32 = 200;

/// A place in the oplog: an oplog timestamp.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct OplogTime {
    /// The seconds.
    #[serde(serialize_with = "serialize_js_number")]
    pub t: f64,
    /// The order within them.
    #[serde(serialize_with = "serialize_js_number")]
    pub i: f64,
}

/// The document a history is of: its collection on a connection, and its `_id` as canonical Extended JSON.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct HistoryDocument {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The `_id`, as canonical Extended JSON.
    pub id: Json,
}

/// One window of a read: what `request` sends and `parse` reads, as JSON.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowArgs {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The `_id` of the document, as canonical Extended JSON.
    pub id: Json,
    /// The seconds the window starts at (`$gte`).
    #[serde(serialize_with = "serialize_js_number")]
    pub from: f64,
    /// The timestamp the window ends before (`$lt`).
    pub to: OplogTime,
    /// The window's length in seconds.
    #[serde(serialize_with = "serialize_js_number")]
    pub span: f64,
    /// The seconds of the oplog's first oplog entry: no window starts before it.
    #[serde(serialize_with = "serialize_js_number")]
    pub oplog_start: f64,
    /// How many writes the read still wants.
    #[serde(serialize_with = "serialize_js_number")]
    pub needed: f64,
    /// When the read started, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub started_at: f64,
    /// Whether this is the first window of the read.
    #[serde(default)]
    pub first: bool,
}

/// What one window found: the writes of the document, the oldest oplog entry returned, and whether it was enough.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct WindowWrites {
    /// The writes, newest first.
    pub writes: Vec<DocumentWrite>,
    /// The oldest oplog entry returned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oldest: Option<OplogTime>,
    /// Whether it was enough.
    pub enough: bool,
}

/// Where a read stopped.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadStop {
    /// The oplog was read back to this timestamp: everything from it on was read.
    pub read_back_to: OplogTime,
    /// The oplog's first oplog entry was reached: there is nothing older to load.
    pub complete: bool,
    /// A query ran out of time.
    pub timed_out: bool,
}

/// What follows a window: the next window of the read, or the end of the read.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ReadStep {
    /// The next window.
    Next {
        /// Its arguments.
        args: WindowArgs,
    },
    /// The end of the read.
    Stop {
        /// Where it stopped.
        stop: ReadStop,
    },
}

/// What follows a window that failed, when it is not an error shown as it is.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WindowFailed {
    /// The end of the read.
    Step(ReadStep),
    /// The card's refusal.
    Refused(Refusal),
}

fn timestamp(time: OplogTime) -> Json {
    json!({ "$timestamp": { "t": js_number(time.t), "i": js_number(time.i) } })
}

/// The first window of a read: from one second after the newest oplog entry, or from where the read before stopped,
/// 3,600 seconds back; `None` when there is nothing to read (an empty oplog, or the read before reached its start).
#[must_use]
pub fn first_window(
    document: &HistoryDocument,
    oplog: &OplogEnds,
    read_back_to: Option<OplogTime>,
    started_at: f64,
) -> Option<WindowArgs> {
    let (Some(first), Some(last)) = (oplog.first, oplog.last) else {
        return None;
    };
    if let Some(back) = read_back_to
        && (back.t < first.t || (back.t == first.t && back.i <= first.i))
    {
        return None;
    }
    let to = read_back_to.unwrap_or(OplogTime { t: last.t + 1.0, i: 0.0 });
    let from = first.t.max(to.t - FIRST_SPAN_SECONDS);
    Some(WindowArgs {
        connection: document.connection.clone(),
        database: document.database.clone(),
        collection: document.collection.clone(),
        id: document.id.clone(),
        from,
        to,
        span: FIRST_SPAN_SECONDS,
        oplog_start: first.t,
        needed: MOST_WRITES,
        started_at,
        first: true,
    })
}

/// The window as given to a feature: `None` when it is not one.
#[must_use]
pub fn window_of(args: &Json) -> Option<WindowArgs> {
    let fields = object_of(Some(args));
    let to = object_of(fields.get("to"));
    let text = |key: &str| fields.get(key).and_then(Json::as_str).map(str::to_owned);
    let number = |key: &str| fields.get(key).and_then(Json::as_f64);
    Some(WindowArgs {
        connection: text("connection")?,
        database: text("database")?,
        collection: text("collection")?,
        id: fields.get("id")?.clone(),
        from: number("from")?,
        to: OplogTime { t: to.get("t").and_then(Json::as_f64)?, i: to.get("i").and_then(Json::as_f64)? },
        span: number("span")?,
        oplog_start: number("oplogStart")?,
        needed: number("needed")?,
        started_at: number("startedAt")?,
        first: fields.get("first") == Some(&Json::Bool(true)),
    })
}

/// The three conditions of the oplog entries of a document: its writes, those inside `applyOps`, its collection's.
#[must_use]
pub fn writes_filter(database: &str, collection: &str, id: &Json) -> Json {
    let namespace = format!("{database}.{collection}");
    let of_document =
        json!({ "op": { "$in": ["i", "u", "d"] }, "ns": namespace, "$or": [{ "o._id": id }, { "o2._id": id }] });
    json!({
        "$or": [
            of_document,
            { "op": "c", "o.applyOps": { "$elemMatch": of_document } },
            {
                "op": "c",
                "ns": format!("{database}.$cmd"),
                "$or": [
                    { "o.drop": collection },
                    { "o.renameCollection": namespace },
                    { "o.to": namespace },
                    { "o.dropDatabase": { "$exists": true } },
                ],
            },
        ],
    })
}

/// How long the query of a window may take: what is left of the read's 8 seconds, at least 500 milliseconds.
#[must_use]
pub fn query_time_ms(window: &WindowArgs, now: f64) -> f64 {
    LEAST_QUERY_MS.max(READ_TIME_MS - (now - window.started_at))
}

/// The query of one window, newest first.
#[must_use]
pub fn window_request(window: &WindowArgs, now: f64) -> MongoRequest {
    let filter = writes_filter(&window.database, &window.collection, &window.id);
    let limit_ms = query_time_ms(window, now);
    let mut query = JsonObject::new();
    query.insert(
        "ts".to_owned(),
        json!({ "$gte": timestamp(OplogTime { t: window.from, i: 0.0 }), "$lt": timestamp(window.to) }),
    );
    for (key, value) in object_of(Some(&filter)) {
        query.insert(key.clone(), value.clone());
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "whole milliseconds and counts")]
    let (time_limit, limit) = (limit_ms as u64, window.needed.max(1.0) as u64);
    MongoRequest {
        database: "local".to_owned(),
        collection: Some("oplog.rs".to_owned()),
        method: "find".to_owned(),
        arguments: vec![
            Json::Object(query),
            json!({
                "sort": { "$natural": { "$numberInt": "-1" } },
                "maxTimeMS": { "$numberInt": js_number_text(limit_ms) },
                "batchSize": { "$numberInt": BATCH_SIZE.to_string() },
            }),
        ],
        limit: Some(limit),
        time_limit_ms: Some(time_limit),
        session: None,
    }
}

/// Feature: history.read-writes — the query of one window.
///
/// # Errors
///
/// The arguments are not a window of the oplog.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let Some(window) = window_of(args) else {
        return Err(Failure::new("history.read-writes needs a window of the oplog."));
    };
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(window.connection.as_str()),
            request: EngineRequest::Mongodb(window_request(&window, context.now)),
        }],
        failed_requests: None,
    }))
}

/// Feature: history.read-writes — the writes of the document in the oplog entries of one window, newest first, up to
/// the oplog entry that completes the writes the read still wants; from the replies as JSON.
#[must_use]
pub fn window_writes(replies: &[Json], args: &Json) -> WindowWrites {
    let Some(window) = window_of(args) else {
        return WindowWrites { writes: Vec::new(), oldest: None, enough: false };
    };
    let entries: &[Json] = replies.first().and_then(Json::as_array).map_or(&[], Vec::as_slice);
    let namespace = format!("{}.{}", window.database, window.collection);
    let key = id_key(&window.id);
    let mut writes = Vec::new();
    let mut oldest = None;
    for entry in entries {
        writes.extend(document_writes(entry, &namespace, &key));
        let (t, i) = timestamp_of(object_of(Some(entry)).get("ts"));
        oldest = Some(OplogTime { t, i });
        if count(writes.len()) >= window.needed {
            break;
        }
    }
    let enough = count(writes.len()) >= window.needed || count(entries.len()) >= window.needed.max(1.0);
    WindowWrites { writes, oldest, enough }
}

#[allow(clippy::cast_precision_loss, reason = "counts of writes are far below 2^53")]
fn count(length: usize) -> f64 {
    length as f64
}

/// Feature: history.read-writes — `parse` of one window.
///
/// # Errors
///
/// None: every reply is read.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&window_writes(&replies, args)))
}

/// What follows a window that answered, at the time `now`.
#[must_use]
pub fn after_window(window: &WindowArgs, found: &WindowWrites, now: f64) -> ReadStep {
    if found.enough
        && let Some(oldest) = found.oldest
    {
        return ReadStep::Stop { stop: ReadStop { read_back_to: oldest, complete: false, timed_out: false } };
    }
    let start = OplogTime { t: window.from, i: 0.0 };
    if window.from <= window.oplog_start {
        return ReadStep::Stop { stop: ReadStop { read_back_to: start, complete: true, timed_out: false } };
    }
    if now - window.started_at >= READ_TIME_MS {
        return ReadStep::Stop { stop: ReadStop { read_back_to: start, complete: false, timed_out: false } };
    }
    let span = window.span * SPAN_GROWTH;
    ReadStep::Next {
        args: WindowArgs {
            to: start,
            from: window.oplog_start.max(window.from - span),
            span,
            needed: window.needed - count(found.writes.len()),
            first: false,
            ..window.clone()
        },
    }
}

/// Whether an error says a query ran out of time: error 50, `MaxTimeMSExpired`.
#[must_use]
pub fn is_time_limit(error: &Json) -> bool {
    let facts = error_facts(error);
    // `/MaxTimeMSExpired|time limit/iu`: no other character folds to the letters of these words.
    let text = facts.text.to_ascii_lowercase();
    facts.code == Some(50.0) || text.contains("maxtimemsexpired") || text.contains("time limit")
}

/// What follows a window that failed: the card's refusal when the oplog cannot be read or the first window ran out of
/// time, the end of the read when a later one did, and `None` for any other error, which is shown as it is.
#[must_use]
pub fn window_failed(window: &WindowArgs, error: &Json) -> Option<WindowFailed> {
    if is_not_authorized(error) {
        return Some(WindowFailed::Refused(Refusal::new(
            "history.read-writes/not-authorized",
            oplog_text::NOT_AUTHORIZED,
        )));
    }
    if !is_time_limit(error) {
        return None;
    }
    if window.first {
        return Some(WindowFailed::Refused(Refusal::new(
            "history.read-writes/too-slow",
            oplog_text::too_slow(READ_TIME_MS / 1000.0),
        )));
    }
    Some(WindowFailed::Step(ReadStep::Stop {
        stop: ReadStop { read_back_to: window.to, complete: false, timed_out: true },
    }))
}

/// What one read of the page gives.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum HistoryRead {
    /// What the read found.
    Read {
        /// The oplog's ends.
        oplog: OplogEnds,
        /// The writes of the document this read found, newest first.
        writes: Vec<DocumentWrite>,
        /// Where it stopped.
        stop: ReadStop,
        /// How long it took.
        #[serde(serialize_with = "serialize_js_number")]
        duration_ms: f64,
        /// The document as it is now; `null` when it no longer exists.
        current: Option<JsonObject>,
        /// The operations of the undo history that wrote the document around the writes found.
        recorded: Vec<RecordedOperation>,
    },
    /// A refusal.
    Refused {
        /// Its code.
        code: String,
        /// Its message.
        message: String,
    },
    /// An error.
    Error {
        /// Its message.
        message: String,
    },
}

/// The action of the app that reads the history of a document whole (`src/main/history-reads.ts`).
pub const READ_HISTORY_ACTION: &str = "history.read";

/// Feature: history.read-writes — as the page starts it, with the document (`{ connection, database, collection, id,
/// readBackTo? }`): the app action that makes one read, window after window, as the rules say; it answers with the
/// oplog's ends, the writes, where the read stopped, the document as it is now and Datardo's own writes. Started with
/// a window, the query of that window.
///
/// # Errors
///
/// None that [`request`] does not give.
pub fn page_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    if window_of(args).is_none() {
        return Ok(ReadStart::Request(ReadRequest::App { action: READ_HISTORY_ACTION.to_owned(), args: args.clone() }));
    }
    request(context, args)
}

/// Feature: history.read-writes — what the app read, or the writes of one window.
///
/// # Errors
///
/// None: every reply is read.
pub fn page_parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    if window_of(args).is_none() {
        return Ok(replies.first().map_or(Json::Null, Reply::to_json));
    }
    parse(replies, args)
}

/// The feature, as the runner starts it.
#[must_use]
pub fn feature() -> ReadFeature {
    ReadFeature { id: "history.read-writes", request: page_request, parse: page_parse, after: None }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    mod history_read_writes {
        use super::super::*;
        use crate::connection::testing::{assert_match, context_of, started};
        use crate::history::oplog_window::OplogPoint;
        use crate::history::testing::{local, mongo_state, recorded_entries, recorded_id};
        use datardo_shared::target::Target;

        fn ends() -> OplogEnds {
            OplogEnds {
                first: Some(OplogPoint { t: 1000.0, i: 1.0, time: 1_000_000.0 }),
                last: Some(OplogPoint { t: 100_000.0, i: 3.0, time: 100_000_000.0 }),
            }
        }

        fn document() -> HistoryDocument {
            HistoryDocument {
                connection: local().saved.id.as_str().to_owned(),
                database: "history-record".to_owned(),
                collection: "orders".to_owned(),
                id: recorded_id(),
            }
        }

        fn first(started_at: f64) -> WindowArgs {
            first_window(&document(), &ends(), None, started_at).unwrap_or_else(|| unreachable!("a window"))
        }

        fn no_writes() -> WindowWrites {
            WindowWrites { writes: Vec::new(), oldest: None, enough: false }
        }

        fn context() -> Context {
            context_of("history.read-writes", mongo_state("replica-set"), Target::App)
        }

        #[test]
        fn starts_from_one_second_after_the_newest_oplog_entry_an_hour_back() {
            assert_match(
                &first(5.0),
                &json!({ "from": 100_001 - 3600, "to": { "t": 100_001, "i": 0 }, "span": 3600, "needed": 100, "first": true }),
            );
            assert_eq!(first_window(&document(), &OplogEnds::default(), None, 5.0), None);
            assert_eq!(first_window(&document(), &ends(), Some(OplogTime { t: 1000.0, i: 1.0 }), 5.0), None);
        }

        #[test]
        fn asks_the_oplog_newest_first_for_the_writes_of_the_document_inside_apply_ops_too_and_of_its_collection() {
            let read = started(request(&context(), &to_json(&first(0.0))));
            assert_match(
                &read["requests"][0]["request"],
                &json!({ "database": "local", "collection": "oplog.rs", "method": "find", "limit": 100 }),
            );
            let filter = writes_filter("shop", "orders", &recorded_id());
            assert_eq!(filter["$or"].as_array().map(Vec::len), Some(3));
        }

        #[test]
        fn finds_the_7_writes_of_the_recorded_document_and_stops_where_enough_were_found() {
            let args = first(0.0);
            let entries = [Json::Array(recorded_entries())];
            assert_eq!(window_writes(&entries, &to_json(&args)).writes.len(), 7);
            let few_args = WindowArgs { needed: 3.0, ..args };
            let few = window_writes(&entries, &to_json(&few_args));
            assert_eq!(few.writes.len(), 3);
            assert!(few.enough);
            assert_match(
                &after_window(&few_args, &few, 10.0),
                &json!({ "kind": "stop", "stop": { "complete": false } }),
            );
        }

        #[test]
        fn reads_4_times_further_back_when_a_window_finds_too_little_until_the_first_oplog_entry() {
            let args = first(0.0);
            let next = after_window(&args, &no_writes(), 10.0);
            assert_match(
                &next,
                &json!({ "kind": "next", "args": { "span": 14_400, "to": { "t": args.from, "i": 0 }, "first": false } }),
            );
            let at_start = WindowArgs { from: 1000.0, ..args.clone() };
            assert_match(&after_window(&at_start, &no_writes(), 10.0), &json!({ "stop": { "complete": true } }));
            assert_match(
                &after_window(&args, &no_writes(), 8000.0),
                &json!({ "stop": { "complete": false, "timedOut": false } }),
            );
        }

        #[test]
        fn refuses_when_the_oplog_cannot_be_read_or_the_first_window_runs_out_of_time() {
            let args = first(0.0);
            assert_match(
                &window_failed(&args, &json!({ "code": 13, "message": "not authorized" })),
                &json!({ "code": "history.read-writes/not-authorized" }),
            );
            assert_match(
                &window_failed(&args, &json!({ "code": 50, "message": "MaxTimeMSExpired" })),
                &json!({
                    "code": "history.read-writes/too-slow",
                    "message": "Reading the oplog took more than 8 s without reaching any entry: the server may be too busy, try again.",
                }),
            );
            let later = WindowArgs { first: false, ..args.clone() };
            assert_match(
                &window_failed(&later, &json!({ "code": 50, "message": "x" })),
                &json!({ "kind": "stop", "stop": { "timedOut": true } }),
            );
            assert_eq!(window_failed(&args, &json!({ "code": 2, "message": "other" })), None);
        }

        #[test]
        fn is_read_by_the_main_process_when_the_page_starts_it_with_the_document_window_by_window_otherwise() {
            let context = context();
            let whole = to_json(&document());
            assert_eq!(
                started(page_request(&context, &whole)),
                json!({ "kind": "app", "action": "history.read", "args": whole })
            );
            assert_eq!(
                page_parse(&[Reply::App(json!({ "kind": "error", "message": "x" }))], &whole).ok(),
                Some(json!({ "kind": "error", "message": "x" }))
            );
            assert_eq!(page_parse(&[], &whole).ok(), Some(Json::Null));
            let args = to_json(&first(0.0));
            assert_eq!(started(page_request(&context, &args))["kind"], "engine");
            let parsed = page_parse(&[Reply::Mongo(Json::Array(recorded_entries()))], &args).ok();
            assert_eq!(parsed.and_then(|parsed| parsed["writes"].as_array().map(Vec::len)), Some(7));
        }
    }
}
