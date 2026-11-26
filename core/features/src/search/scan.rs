//! Ported from `src/features/search/scan.ts`
//! Feature: search.scan
//!
//! Reads each collection of the search from its first document and keeps the documents in which the text is found.
//! The request is `db.orders.find({})` in batches of 500, with `.limit(1000)`, `.limit(10000)` or `.limit(100000)`
//! when **Read** is not **every document**; nothing is filtered, sorted or projected by the server, and there is no time
//! limit (the search has **Stop**, Q36). The documents keep their BSON types.
//!
//! A collection is read batch by batch, on the worker of the search, through pure functions:
//!
//! - [`start_scan`] — the collection as it starts to be read;
//! - [`scanned`] — the scan after a batch: each document goes through `search.match`, the first 50 results are kept
//!   to be listed, the `_id`s of the first 1,000 for `search.open-in-collection`, all are counted;
//! - [`is_report_due`] — whether the batch is news for the page: a result more, or 250 documents more read by a
//!   collection without results; the worker sends the news at most every 200 ms ([`PROGRESS_INTERVAL_MS`]);
//! - [`scan_ended`] and [`scan_failed`] — how it ended: *read*, *first 1,000 read*, or the server's message, keeping
//!   what was found before.
//!
//! Three collections are read at the same time (`model/run › next_to_read`). Stopping the search, or starting
//! another, closes every open cursor at once; a reply for a search that is no longer the current one is dropped
//! (`model/run › run_after`). [`parse`] does the same for a whole reply at once, for a read that is not streamed.

use super::match_::{Looking, matches_looking};
use super::text::{Wanted, wanted};
use super::types::{CollectionScan, CollectionState, READ_LIMITS, ReadLimit, SearchCollection, SearchMode};
use crate::query::mongosh::ejson::{JsonObject, json_object};
use crate::tree::types::{failure_of, number_of};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use serde_json::json;

/// The documents of one batch.
pub const BATCH_SIZE: u32 = 500;

/// The results of a collection that are listed; the others are counted.
pub const SHOWN_PER_COLLECTION: usize = 50;

/// The `_id`s kept per collection for **Open in collection**.
pub const IDS_KEPT: usize = 1000;

/// The collections read at the same time.
pub const COLLECTIONS_AT_ONCE: usize = 3;

/// The news of a search reaches the page at most this often, in milliseconds.
pub const PROGRESS_INTERVAL_MS: u64 = 200;

/// A collection without results reports the documents it read every this many documents.
pub const READ_REPORT_EVERY: f64 = 250.0;

/// What the text looks for, and whether field names are looked at too.
#[derive(Clone, Debug)]
pub struct ScanLooking {
    /// What the text looks for, compiled; `None` when the text is an error, which finds nothing.
    pub looking: Option<Looking>,
    /// **Field names**.
    pub field_names: bool,
}

impl ScanLooking {
    /// What a [`Wanted`] looks for, with **Field names** or not.
    #[must_use]
    pub fn new(wanted: &Wanted, field_names: bool) -> Self {
        Self { looking: Looking::of(wanted), field_names }
    }
}

/// What the read of one collection is started with.
#[derive(Clone, PartialEq, Debug)]
pub struct ScanArgs {
    /// The connection.
    pub connection: String,
    /// The collection.
    pub collection: SearchCollection,
    /// **Read**.
    pub read: ReadLimit,
    /// The text typed.
    pub text: String,
    /// The mode.
    pub mode: SearchMode,
    /// **Match case**.
    pub match_case: bool,
    /// **Field names**.
    pub field_names: bool,
}

fn read_limit_of(value: Option<&Json>) -> ReadLimit {
    let number = value.and_then(Json::as_f64);
    READ_LIMITS.iter().copied().find(|limit| Some(f64::from(*limit)) == number).unwrap_or(0)
}

fn text_field(fields: &JsonObject, name: &str) -> String {
    fields.get(name).and_then(Json::as_str).unwrap_or_default().to_owned()
}

fn collection_of(fields: &JsonObject) -> SearchCollection {
    SearchCollection {
        database: text_field(fields, "database"),
        collection: text_field(fields, "collection"),
        view: fields.get("view") == Some(&Json::Bool(true)),
        estimate: fields.get("estimate").and_then(number_of),
    }
}

/// The arguments of the read, as [`scan_args`] writes them.
#[must_use]
pub fn scan_args_of(args: &Json) -> ScanArgs {
    let empty = JsonObject::new();
    let fields = args.as_object().filter(|_| crate::tree::types::is_object(args)).unwrap_or(&empty);
    ScanArgs {
        connection: text_field(fields, "connection"),
        collection: collection_of(fields),
        read: read_limit_of(fields.get("read")),
        text: text_field(fields, "text"),
        mode: if fields.get("mode").and_then(Json::as_str) == Some("regex") {
            SearchMode::Regex
        } else {
            SearchMode::Contains
        },
        match_case: fields.get("matchCase") == Some(&Json::Bool(true)),
        field_names: fields.get("fieldNames") == Some(&Json::Bool(true)),
    }
}

/// The arguments of the read of one collection: those of [`ScanArgs`] with the fields of its collection.
#[must_use]
pub fn scan_args(args: &ScanArgs) -> Json {
    let mut fields = JsonObject::new();
    fields.insert("connection".to_owned(), Json::String(args.connection.clone()));
    fields.insert("read".to_owned(), Json::from(args.read));
    fields.insert("text".to_owned(), Json::String(args.text.clone()));
    fields.insert("mode".to_owned(), Json::String(args.mode.as_str().to_owned()));
    fields.insert("matchCase".to_owned(), Json::Bool(args.match_case));
    fields.insert("fieldNames".to_owned(), Json::Bool(args.field_names));
    if let Json::Object(collection) = to_json(&args.collection) {
        fields.extend(collection);
    }
    Json::Object(fields)
}

/// Feature: search.scan — `db.orders.find({})` in batches of 500, with the limit of **Read**, without a time limit.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    let asked = scan_args_of(args);
    let options = if asked.read > 0 {
        json!({ "batchSize": { "$numberInt": BATCH_SIZE.to_string() }, "limit": { "$numberInt": asked.read.to_string() } })
    } else {
        json!({ "batchSize": { "$numberInt": BATCH_SIZE.to_string() } })
    };
    ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(asked.connection.as_str()),
            request: EngineRequest::Mongodb(MongoRequest {
                database: asked.collection.database,
                collection: Some(asked.collection.collection),
                method: "find".to_owned(),
                arguments: vec![json!({}), options],
                limit: (asked.read > 0).then_some(u64::from(asked.read)),
                time_limit_ms: None,
                session: None,
            }),
        }],
        failed_requests: None,
    }
}

/// The collection as it starts to be read.
#[must_use]
pub fn start_scan(collection: &SearchCollection) -> CollectionScan {
    CollectionScan {
        collection: collection.clone(),
        state: CollectionState::Reading,
        read: 0.0,
        found: 0.0,
        results: Vec::new(),
        ids: Vec::new(),
    }
}

/// The scan after a batch of documents.
#[must_use]
pub fn scanned(scan: &CollectionScan, documents: &[JsonObject], looking: &ScanLooking) -> CollectionScan {
    let mut results = scan.results.clone();
    let mut ids = scan.ids.clone();
    let mut found = scan.found;
    for document in documents {
        let result = looking.looking.as_ref().and_then(|wanted| matches_looking(document, wanted, looking.field_names));
        if let Some(result) = result {
            found += 1.0;
            if ids.len() < IDS_KEPT {
                ids.push(result.id.clone());
            }
            if results.len() < SHOWN_PER_COLLECTION {
                results.push(result);
            }
        }
    }
    #[allow(clippy::cast_precision_loss, reason = "a batch is far below 2^53 documents")]
    let read = scan.read + documents.len() as f64;
    CollectionScan { read, found, results, ids, ..scan.clone() }
}

/// Whether a batch is news for the page: a result more, or 250 documents more read without results.
#[must_use]
pub fn is_report_due(before: &CollectionScan, after: &CollectionScan) -> bool {
    if after.found > before.found {
        return true;
    }
    (after.read / READ_REPORT_EVERY).floor() > (before.read / READ_REPORT_EVERY).floor()
}

/// The scan read to its end: *first 1,000 read* when it gave as many documents as **Read** allows.
#[must_use]
pub fn scan_ended(scan: &CollectionScan, read: ReadLimit) -> CollectionScan {
    let state = if read > 0 && scan.read >= f64::from(read) {
        CollectionState::FirstRead { limit: f64::from(read) }
    } else {
        CollectionState::Read
    };
    CollectionScan { state, ..scan.clone() }
}

/// The scan whose read failed: the server's message, with what was found before.
#[must_use]
pub fn scan_failed(scan: &CollectionScan, message: &str) -> CollectionScan {
    CollectionScan { state: CollectionState::Error { message: message.to_owned() }, ..scan.clone() }
}

/// Feature: search.scan — the scan of a whole reply: its documents, or the failure of the read.
#[must_use]
pub fn parse_replies(replies: &[Json], args: &Json) -> CollectionScan {
    let asked = scan_args_of(args);
    let reply = replies.first().unwrap_or(&Json::Null);
    let start = start_scan(&asked.collection);
    if let Some(failure) = failure_of(reply) {
        return scan_failed(&start, &failure);
    }
    let documents: Vec<JsonObject> = match reply {
        Json::Array(items) => items.iter().filter_map(|item| json_object(Some(item)).cloned()).collect(),
        _ => Vec::new(),
    };
    let looking = ScanLooking::new(&wanted(&asked.text, asked.mode, asked.match_case), asked.field_names);
    scan_ended(&scanned(&start, &documents, &looking), asked.read)
}

/// Feature: search.scan — [`parse_replies`] of the replies as the runner gives them.
///
/// # Errors
/// None: a failed request is the scan's error.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&parse_replies(&replies, args)))
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

/// Feature: search.scan, as the runner starts it.
pub const SCAN: ReadFeature = ReadFeature { id: "search.scan", request: start, parse, after: None };

#[cfg(test)]
#[allow(clippy::panic, reason = "a test fails on a request of another kind")]
mod tests {
    use super::super::model::run::{SearchEvent, next_to_read, run_after, start_run};
    use super::super::testing::{context_on, document, int, local, object_id, recorded};
    use super::super::types::{RunState, SearchInput, SearchRun, first_input};
    use super::*;
    use crate::connection::testing::assert_match;

    fn orders() -> SearchCollection {
        SearchCollection {
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            view: false,
            estimate: Some(5000.0),
        }
    }

    fn looking() -> ScanLooking {
        ScanLooking::new(&wanted("mario", SearchMode::Contains, false), false)
    }

    fn find_of(read: ReadLimit) -> MongoRequest {
        let args = scan_args(&ScanArgs {
            connection: local().saved.id.to_string(),
            collection: orders(),
            read,
            text: "mario".to_owned(),
            mode: SearchMode::Contains,
            match_case: false,
            field_names: false,
        });
        match request(&context_on("search.scan"), &args) {
            ReadRequest::Engine { requests, .. } => match requests.into_iter().next().map(|each| each.request) {
                Some(EngineRequest::Mongodb(request)) => request,
                _ => panic!("Expected a MongoDB request"),
            },
            ReadRequest::App { .. } => panic!("Expected a MongoDB request"),
        }
    }

    fn documents(count: usize, from: usize, text: &str) -> Vec<JsonObject> {
        (0..count)
            .map(|index| document(json!({ "_id": int(i64::try_from(from + index).unwrap_or(0)), "name": text })))
            .collect()
    }

    fn running(collections: Vec<SearchCollection>) -> SearchRun {
        let input = SearchInput { text: "mario".to_owned(), ..first_input() };
        let started = start_run(1.0, &input, 1000.0);
        run_after(&started, &SearchEvent::Listed { search: 1.0, collections, excluded: None, at: 1100.0 })
    }

    fn collection(name: &str) -> SearchCollection {
        SearchCollection { database: "shop".to_owned(), collection: name.to_owned(), view: false, estimate: None }
    }

    fn scanned_event(index: usize, scan: CollectionScan, at: f64) -> SearchEvent {
        SearchEvent::Scanned { search: 1.0, index, scan, at }
    }

    mod search_scan {
        use super::*;

        #[test]
        fn sends_find_limit_1000_in_batches_of_500_with_read_at_the_first_1_000() {
            let sent = find_of(1000);
            assert_match(
                &sent,
                &json!({ "database": "shop", "collection": "orders", "method": "find", "limit": 1000 }),
            );
            assert_eq!(sent.arguments, [json!({}), json!({ "batchSize": int(500), "limit": int(1000) })]);
        }

        #[test]
        fn sends_no_limit_and_no_time_limit_with_every_document() {
            let sent = find_of(0);
            assert_eq!(sent.arguments, [json!({}), json!({ "batchSize": int(500) })]);
            assert_eq!(sent.limit, None);
            assert_eq!(sent.time_limit_ms, None);
        }

        #[test]
        fn says_first_1_000_read_for_a_collection_of_5_000_read_up_to_read_and_nothing_of_the_kind_for_800() {
            let big = scan_ended(&scanned(&start_scan(&orders()), &documents(1000, 0, "other"), &looking()), 1000);
            assert_eq!(big.state, CollectionState::FirstRead { limit: 1000.0 });
            let small = scan_ended(&scanned(&start_scan(&orders()), &documents(800, 0, "other"), &looking()), 1000);
            assert_eq!(small.state, CollectionState::Read);
        }

        #[test]
        fn lists_50_of_2_345_matching_documents_counts_them_all_and_keeps_1_000_ids() {
            let mut scan = start_scan(&orders());
            for from in (0..2345).step_by(500) {
                scan = scanned(&scan, &documents(500.min(2345 - from), from, "mario"), &looking());
            }
            assert_eq!(scan.found, 2345.0);
            assert_eq!(scan.results.len(), 50);
            assert_eq!(scan.ids.len(), 1000);
            assert_eq!(scan.ids.first(), Some(&int(0)));
        }

        #[test]
        fn keeps_what_was_found_in_300_documents_when_the_read_fails_after_them() {
            let mut batch = documents(299, 0, "other");
            batch.push(document(json!({ "_id": int(299), "name": "mario" })));
            let read = scanned(&start_scan(&orders()), &batch, &looking());
            let failed = scan_failed(&read, "cursor killed");
            assert_match(
                &failed,
                &json!({ "read": 300, "found": 1, "state": { "kind": "error", "message": "cursor killed" } }),
            );
            let message = "not authorized on shop to execute command { find: \"orders\" }";
            let last = parse_replies(&[json!({ "kind": "error", "message": message })], &Json::Null);
            assert_eq!(last.state, CollectionState::Error { message: message.to_owned() });
        }

        #[test]
        fn matches_a_field_holding_number_int_42_as_a_number() {
            let scan = scanned(
                &start_scan(&orders()),
                &[document(json!({ "_id": int(1), "qty": int(42) }))],
                &ScanLooking::new(&wanted("42", SearchMode::Contains, false), false),
            );
            let first = scan.results.first().and_then(|result| result.matches.first());
            assert_match(&first, &json!({ "path": "qty", "kind": "number" }));
        }

        #[test]
        fn reports_a_result_at_once_and_documents_read_without_results_every_250_documents() {
            let start = start_scan(&orders());
            assert!(is_report_due(&start, &scanned(&start, &documents(1, 0, "mario"), &looking())));
            assert!(!is_report_due(&start, &scanned(&start, &documents(200, 0, "other"), &looking())));
            assert!(is_report_due(&start, &scanned(&start, &documents(250, 0, "other"), &looking())));
        }

        #[test]
        fn reads_no_more_than_3_collections_at_the_same_time() {
            let names: Vec<SearchCollection> = (0..14).map(|index| collection(&format!("c{index:02}"))).collect();
            let mut search = running(names.clone());
            assert_eq!(next_to_read(&search), [0, 1, 2]);
            for (index, name) in names.iter().enumerate().take(3) {
                search = run_after(&search, &scanned_event(index, start_scan(name), 1200.0));
            }
            assert_eq!(next_to_read(&search), Vec::<usize>::new());
            let done = scan_ended(&start_scan(&names[1]), 0);
            search = run_after(&search, &scanned_event(1, done, 1300.0));
            assert_eq!(next_to_read(&search), [3]);
        }

        #[test]
        fn shows_nothing_that_arrives_after_stop_and_reads_nothing_more() {
            let search = running(vec![collection("a"), collection("b")]);
            let reading = run_after(&search, &scanned_event(0, start_scan(&collection("a")), 1200.0));
            let stopped = run_after(&reading, &SearchEvent::Stopped { search: 1.0, at: 1500.0 });
            assert_eq!(stopped.state, RunState::Stopped);
            let late = scanned(&start_scan(&collection("a")), &documents(1, 0, "mario"), &looking());
            assert_eq!(run_after(&stopped, &scanned_event(0, late, 1600.0)), stopped);
            assert_eq!(next_to_read(&stopped), Vec::<usize>::new());
        }

        #[test]
        fn drops_a_reply_of_a_search_that_is_no_longer_the_current_one() {
            let search = running(vec![collection("a")]);
            let late = scanned(&start_scan(&collection("a")), &documents(1, 0, "mario"), &looking());
            let event = SearchEvent::Scanned { search: 0.0, index: 0, scan: late, at: 1200.0 };
            assert_eq!(run_after(&search, &event), search);
        }

        #[test]
        fn ends_when_every_collection_has_with_the_time_from_search_to_then() {
            let search = running(vec![collection("a")]);
            let ended = run_after(&search, &scanned_event(0, scan_ended(&start_scan(&collection("a")), 0), 3400.0));
            assert_match(&ended, &json!({ "state": "done", "endedAt": 3400, "startedAt": 1000 }));
        }

        #[test]
        fn finds_the_matches_of_a_whole_reply_recorded_from_mongodb_8_2() {
            let args = scan_args(&ScanArgs {
                connection: local().saved.id.to_string(),
                collection: SearchCollection {
                    database: "search-record".to_owned(),
                    collection: "orders".to_owned(),
                    view: false,
                    estimate: None,
                },
                read: 0,
                text: "A-17".to_owned(),
                mode: SearchMode::Contains,
                match_case: false,
                field_names: false,
            });
            let scan = parse_replies(&recorded("find-orders"), &args);
            assert_eq!(scan.read, 4.0);
            let ids: Vec<&str> = scan.results.iter().map(|each| each.id_text.as_str()).collect();
            assert_eq!(ids, ["ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d0\")", "\"A-17\""]);
            assert_eq!(scan.ids, [object_id("65f1c0a2b3d4e5f6a7b8c9d0"), json!("A-17")]);
        }
    }
}
