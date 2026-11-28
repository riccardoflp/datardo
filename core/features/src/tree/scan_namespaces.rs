//! Ported from `src/features/tree/scan-namespaces.ts`
//! Feature: tree.scan-namespaces
//!
//! Reads a bounded number of key names of one database, from which the tree makes its namespaces: `SCAN <cursor> COUNT
//! 1000`, in the database of the node, from the cursor `0` or from where the last scan stopped, call after call until
//! the server returns the cursor `0` or 10,000 more keys have been returned. `KEYS` is never sent, and neither `MATCH`
//! nor `TYPE` is used. The calls go on in the core (D84), each sending the names it returned; [`next`] says whether
//! another follows, and the window keeps them with [`after_page`]. The names are kept as bytes, in memory, for the
//! tree only.

use super::types::{KeyScan, ScanEnd, ScanState, Scanning, failure_of, hex_of, text_arg, whole_arg};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisRequest, redis_command};
use datardo_shared::feature::{
    Context, ContinuingRead, Decided, Failure, ReadFeature, ReadNext, ReadRequest, ReadStart, ReadStep, Reply,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{string_of, text_decode};
use datardo_shared::json::{Bytes, Json, js_number, json_bytes, to_json};
use serde::{Deserialize, Serialize};

use std::collections::BTreeSet;

/// What each `SCAN` asks the server to look at (Datardo's choice).
pub const SCAN_COUNT: u32 = 1000;

/// How many keys a run of calls returns before it stops, until **Load more** (Datardo's choice).
pub const KEYS_OF_RUN: u64 = 10_000;

/// How long each call may take, in ms (R9.2; Datardo's choice).
pub const SCAN_TIME_LIMIT_MS: u64 = 5000;

/// Feature: tree.scan-namespaces, as the runner starts it: call after call until the run ends.
pub const SCAN_NAMESPACES: ContinuingRead = ContinuingRead {
    read: ReadFeature { id: "tree.scan-namespaces", request: start, parse: parse_json, after: None },
    next,
};

/// `SCAN <cursor> COUNT 1000` in a database.
#[must_use]
pub fn scan_request(database: u32, cursor: &str) -> RedisRequest {
    let count = SCAN_COUNT.to_string();
    RedisRequest {
        time_limit_ms: Some(SCAN_TIME_LIMIT_MS),
        ..redis_command(database, &["SCAN", cursor, "COUNT", &count])
    }
}

/// Feature: tree.scan-namespaces — one call, `{ connection, database, cursor }`, from the cursor `0` by default.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    // A number of a database beyond the numbers of Redis is sent as the largest one.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let database = whole_arg(args, "database", 0.0) as u32;
    ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_arg(args, "connection", "")),
            request: EngineRequest::Redis(scan_request(database, &text_arg(args, "cursor", "0"))),
        }],
        failed_requests: None,
    }
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

/// What one call gives: the next cursor, and the names returned, as bytes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ScanPage {
    /// The next cursor.
    pub cursor: String,
    /// The names returned.
    pub keys: Vec<Bytes>,
}

/// Feature: tree.scan-namespaces — the cursor and the names of a `SCAN` reply.
///
/// # Errors
/// The server's message, when the call failed; a message of its own when the reply is not a list.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<ScanPage> {
    let reply = replies.first().map(Reply::to_json);
    if let Some(failure) = reply.as_ref().and_then(failure_of) {
        return Err(Failure::new(failure));
    }
    let Some(Json::Array(items)) = reply else {
        return Err(Failure::new("SCAN did not give a cursor and a list of keys."));
    };
    let cursor = items.first();
    let keys = items
        .get(1)
        .and_then(Json::as_array)
        .map(|keys| keys.iter().filter_map(json_bytes).map(Bytes).collect())
        .unwrap_or_default();
    let cursor = match cursor.and_then(json_bytes) {
        Some(bytes) => text_decode(&bytes),
        None => string_of(cursor),
    };
    Ok(ScanPage { cursor, keys })
}

fn parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    parse(replies, args).map(|page| to_json(&page))
}

/// Feature: tree.scan-namespaces — what a call sends and what follows it. Started with `{ connection, database,
/// cursor, returned }` (the keys this run returned so far, 0 from **Load more**) and the window's `scanRun`, each call
/// sends its page with `call`, from 1, and `scanRun`; the next starts from the cursor it gave, until the cursor comes
/// back `0` (the end) or the run has returned 10,000 keys (a pause: **Load more** starts the next run).
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let page: ScanPage = serde_json::from_value(result.clone())
        .unwrap_or_else(|_| ScanPage { cursor: "0".to_owned(), keys: Vec::new() });
    let call = args.get("call").and_then(Json::as_f64).unwrap_or(1.0);
    let returned = args.get("returned").and_then(Json::as_f64).unwrap_or(0.0);
    #[allow(clippy::cast_precision_loss)]
    let returned = returned + page.keys.len() as f64;
    let mut delta = result.as_object().cloned().unwrap_or_default();
    delta.insert("call".to_owned(), js_number(call));
    if let Some(run) = args.get("scanRun") {
        delta.insert("scanRun".to_owned(), run.clone());
    }
    let mut following = args.as_object().cloned().unwrap_or_default();
    following.insert("cursor".to_owned(), Json::from(page.cursor.clone()));
    following.insert("call".to_owned(), js_number(call + 1.0));
    #[allow(clippy::cast_precision_loss)]
    let next = if page.cursor == "0" {
        ReadNext::End
    } else if returned >= KEYS_OF_RUN as f64 {
        following.insert("returned".to_owned(), js_number(0.0));
        ReadNext::Pause(Json::Object(following))
    } else {
        following.insert("returned".to_owned(), js_number(returned));
        ReadNext::Continue(Json::Object(following))
    };
    ReadStep { delta: Json::Object(delta), next }
}

/// A scan with nothing seen: what expanding a database, and refreshing it, start from.
#[must_use]
pub fn fresh_scan() -> KeyScan {
    KeyScan { keys: Vec::new(), seen: BTreeSet::new(), cursor: "0".to_owned(), returned: 0, ended: None }
}

/// The scan after one more call: the names not seen yet are added, and it says whether the run goes on.
#[must_use]
pub fn after_page(scan: &KeyScan, page: &ScanPage) -> KeyScan {
    let mut seen = scan.seen.clone();
    let mut keys = scan.keys.clone();
    for key in &page.keys {
        if seen.insert(hex_of(key.as_slice())) {
            keys.push(key.clone());
        }
    }
    let returned = scan.returned + page.keys.len() as u64;
    let ended = if page.cursor == "0" {
        Some(ScanEnd::Whole)
    } else if returned >= KEYS_OF_RUN {
        Some(ScanEnd::Paused)
    } else {
        None
    };
    KeyScan { keys, seen, cursor: page.cursor.clone(), returned, ended }
}

/// The scan once its run was cancelled: the names seen are kept, and **Load more** goes on from the cursor.
#[must_use]
pub fn cancelled(scan: &KeyScan) -> KeyScan {
    KeyScan { ended: Some(scan.ended.unwrap_or(ScanEnd::Paused)), ..scan.clone() }
}

/// The scan **Load more** continues: from the cursor kept, for 10,000 more keys, with the names already seen.
#[must_use]
pub fn load_more(scan: &KeyScan) -> KeyScan {
    if scan.ended == Some(ScanEnd::Whole) {
        return scan.clone();
    }
    KeyScan { ended: None, returned: 0, ..scan.clone() }
}

/// The scan of a database after one more call: still scanning while its run goes on.
#[must_use]
pub fn scanning_after(state: &ScanState, page: &ScanPage) -> ScanState {
    let scan = after_page(&state.scan, page);
    let scanning = if scan.ended.is_none() { state.scanning } else { None };
    ScanState { scan, scanning, failed: None }
}

/// The scan of a database once **Load more** was chosen: scanning again from the cursor kept.
#[must_use]
pub fn loading_more(state: Option<&ScanState>, now: f64) -> ScanState {
    let scan = load_more(&state.map_or_else(fresh_scan, |state| state.scan.clone()));
    ScanState { scan, scanning: Some(Scanning { since: now }), failed: None }
}

/// The scan of a database whose call was cancelled, or failed with the server's message: what was seen stays.
#[must_use]
pub fn scan_stopped(state: &ScanState, message: Option<&str>) -> ScanState {
    ScanState { scan: cancelled(&state.scan), scanning: None, failed: message.map(str::to_owned) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::testing::{context_of, default_state, failed, recorded_redis};
    use serde_json::json;

    fn page(cursor: &str, count: u64, from: u64) -> ScanPage {
        let names: Vec<String> = (0..count).map(|index| format!("k:{}", from + index)).collect();
        ScanPage { cursor: cursor.to_owned(), keys: names.iter().map(|name| Bytes::from_text(name)).collect() }
    }

    mod tree_scan_namespaces {
        use super::*;

        /// One call of the read in the core: what it sends, and what follows it.
        fn call(page: &ScanPage, args: &Json) -> (Json, ReadNext) {
            let step = next(&context_of("tree.scan-namespaces", default_state()), &to_json(page), args);
            (step.delta, step.next)
        }

        #[test]
        fn expanding_db1_sends_scan_0_count_1000_in_database_1_then_each_cursor_the_server_returned_never_keys_match_or_type()
         {
            let context = context_of("tree.scan-namespaces", default_state());
            let first = request(&context, &json!({ "connection": "c-cache", "database": 1 }));
            let next = request(&context, &json!({ "connection": "c-cache", "database": 1, "cursor": "1792" }));
            let words: Vec<String> = [first, next]
                .iter()
                .map(|read| match read {
                    ReadRequest::Engine { requests, .. } => match requests.first().map(|each| &each.request) {
                        Some(EngineRequest::Redis(sent)) => format!(
                            "{} {}",
                            sent.database,
                            sent.command.iter().map(|word| text_decode(word.as_slice())).collect::<Vec<_>>().join(" ")
                        ),
                        _ => String::new(),
                    },
                    ReadRequest::App { .. } => String::new(),
                })
                .collect();
            assert_eq!(words, ["1 SCAN 0 COUNT 1000", "1 SCAN 1792 COUNT 1000"]);
        }

        #[test]
        fn the_scan_stops_after_the_call_that_brings_the_keys_returned_to_10_000_or_when_the_cursor_is_0() {
            let mut scan = fresh_scan();
            for call in 0..9 {
                scan = after_page(&scan, &page(&(call + 1).to_string(), 1000, call * 1000));
                assert_eq!(scan.ended, None);
            }
            scan = after_page(&scan, &page("77", 1000, 9000));
            assert_eq!(scan.ended, Some(ScanEnd::Paused));
            assert_eq!(scan.returned, KEYS_OF_RUN);
            // The core counts the same way: the call that brings this run to 10,000 keys pauses it at its cursor.
            let args = json!({ "connection": "c-cache", "database": 0, "cursor": "9", "returned": 9000, "scanRun": 2 });
            let (delta, after) = call(&page("77", 1000, 9000), &args);
            assert_eq!(
                (delta["cursor"].clone(), delta["call"].clone(), delta["scanRun"].clone()),
                (json!("77"), json!(1), json!(2))
            );
            assert_eq!(
                after,
                ReadNext::Pause(
                    json!({ "connection": "c-cache", "database": 0, "cursor": "77", "returned": 0, "scanRun": 2, "call": 2 })
                )
            );
            let (_, going) =
                call(&page("78", 1000, 0), &json!({ "connection": "c-cache", "database": 0, "returned": 1000 }));
            assert_eq!(
                going,
                ReadNext::Continue(
                    json!({ "connection": "c-cache", "database": 0, "cursor": "78", "returned": 2000, "call": 2 })
                )
            );
            assert_eq!(call(&page("0", 5, 0), &json!({ "connection": "c-cache", "database": 0 })).1, ReadNext::End);
        }

        #[test]
        fn a_database_of_3_500_keys_is_scanned_to_the_end_and_offers_no_load_more() {
            let mut scan = fresh_scan();
            scan = after_page(&scan, &page("5", 1000, 0));
            scan = after_page(&scan, &page("9", 1000, 1000));
            scan = after_page(&scan, &page("0", 1500, 2000));
            assert_eq!(scan.ended, Some(ScanEnd::Whole));
            assert_eq!(scan.keys.len(), 3500);
            assert_eq!(load_more(&scan), scan);
        }

        #[test]
        fn load_more_goes_on_from_the_cursor_kept_for_10_000_more_keys_a_key_returned_twice_is_counted_once() {
            let paused = KeyScan { ended: Some(ScanEnd::Paused), ..after_page(&fresh_scan(), &page("42", 10_000, 0)) };
            let more = load_more(&paused);
            assert_eq!(more.returned, 0);
            let (_, going) = call(
                &page("43", 5, 0),
                &json!({ "connection": "c-cache", "database": 3, "cursor": "42", "returned": 0 }),
            );
            assert_eq!(
                going,
                ReadNext::Continue(
                    json!({ "connection": "c-cache", "database": 3, "cursor": "43", "returned": 5, "call": 2 })
                )
            );
            let after = after_page(&more, &page("0", 10, 9995));
            assert_eq!(after.keys.len(), 10_005);
            assert_eq!(after.ended, Some(ScanEnd::Whole));
        }

        #[test]
        fn cancelled_the_keys_seen_so_far_are_kept_and_load_more_is_offered() {
            let scan = cancelled(&after_page(&fresh_scan(), &page("8", 300, 0)));
            assert_eq!(scan.keys.len(), 300);
            assert_eq!(scan.ended, Some(ScanEnd::Paused));
        }

        #[test]
        fn keeps_key_names_as_bytes_a_name_that_is_not_utf_8_is_scanned_and_counted_recorded_from_redis_7_4() {
            let reply = recorded_redis(include_str!("../../../../test/fixtures/replies/redis-7.4-tree-scan.json"));
            let scanned = parse(&[reply], &Json::Null).unwrap_or(ScanPage { cursor: String::new(), keys: vec![] });
            assert_eq!(scanned.cursor, "0");
            assert_eq!(scanned.keys.len(), 3);
            assert!(scanned.keys.iter().any(|key| key.as_slice().contains(&0xff)));
            assert_eq!(after_page(&fresh_scan(), &scanned).keys.len(), 3);
        }

        #[test]
        fn a_call_that_fails_fails_the_scan_with_the_message_of_the_server() {
            assert_eq!(parse(&[failed("NOPERM")], &Json::Null), Err(Failure::new("NOPERM")));
        }

        #[test]
        fn the_island_keeps_scanning_while_the_run_goes_on_load_more_scans_again_and_a_stop_keeps_what_was_seen() {
            let scanning = ScanState { scan: fresh_scan(), scanning: Some(Scanning { since: 100.0 }), failed: None };
            let going = scanning_after(&scanning, &page("7", 3, 0));
            assert_eq!((going.scan.keys.len(), going.scanning), (3, Some(Scanning { since: 100.0 })));
            assert_eq!(
                scanning_after(&going, &page("0", 2, 3)),
                ScanState { scan: after_page(&going.scan, &page("0", 2, 3)), scanning: None, failed: None }
            );
            let stopped = scan_stopped(&going, Some("BUSY Redis is busy running a script"));
            let paused = KeyScan { ended: Some(ScanEnd::Paused), ..going.scan.clone() };
            assert_eq!(
                stopped,
                ScanState {
                    scan: paused.clone(),
                    scanning: None,
                    failed: Some("BUSY Redis is busy running a script".to_owned())
                }
            );
            assert_eq!(scan_stopped(&going, None), ScanState { scan: paused, scanning: None, failed: None });
            let more = loading_more(Some(&stopped), 200.0);
            assert_eq!(
                (more.scan.keys.len(), more.scan.cursor.as_str(), more.scan.ended, more.scanning),
                (3, "7", None, Some(Scanning { since: 200.0 }))
            );
            assert_eq!(
                loading_more(None, 300.0),
                ScanState {
                    scan: KeyScan { returned: 0, ..fresh_scan() },
                    scanning: Some(Scanning { since: 300.0 }),
                    failed: None
                }
            );
        }
    }
}
