//! Ported from `src/features/key/details.ts`
//! Feature: key.details
//!
//! Reads the expiry and the size of the keys the table shows, and of no other, so that a table of a hundred thousand
//! keys costs the server only what the user looks at: one pipeline of `PTTL <key>` and `MEMORY USAGE <key>` for each.

use super::scan::scan_call;
use super::text;
use super::types::{
    KeyName, database_at, fields_of, hex_of, is_error_reply, names_of_hex, number_of, redis_reply, text_at, words,
};
use crate::connection::overview::size_text;
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, js_number, to_json};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::json;
use std::collections::HashSet;

/// How long after the table stops scrolling the rows on screen are read, in ms (Datardo's choice).
pub const SETTLE_MS: u64 = 150;

/// Whether `MEMORY USAGE` is sent: not again in a tab whose server refused it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SizesAsked {
    /// It is sent.
    #[default]
    Read,
    /// It is not.
    Skip,
}

/// What the table reads: the names on screen not read yet.
#[must_use]
pub fn details_args(connection: &ConnectionId, database: u32, keys: &[KeyName], sizes: SizesAsked) -> Json {
    let keys: Vec<String> = keys.iter().map(|key| hex_of(key.as_slice())).collect();
    json!({ "connection": connection.as_str(), "database": database, "keys": keys, "sizes": sizes })
}

struct Asked {
    connection: ConnectionId,
    database: u32,
    keys: Vec<KeyName>,
    sizes: SizesAsked,
}

fn asked_of(args: &Json) -> Asked {
    let fields = fields_of(Some(args));
    Asked {
        connection: ConnectionId::from(text_at(fields, "connection").unwrap_or("")),
        database: database_at(fields, "database").unwrap_or(0),
        keys: names_of_hex(fields.get("keys")),
        sizes: if text_at(fields, "sizes") == Some("skip") { SizesAsked::Skip } else { SizesAsked::Read },
    }
}

/// Feature: key.details — one pipeline: `PTTL <key>` and `MEMORY USAGE <key>` (without `SAMPLES`) for each key.
///
/// # Errors
/// None: the arguments it cannot read ask for nothing.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = asked_of(args);
    let requests = asked
        .keys
        .iter()
        .flat_map(|name| {
            let mut pttl = words(&["PTTL"]);
            pttl.push(name.clone());
            let mut calls = vec![scan_call(&asked.connection, asked.database, pttl)];
            if asked.sizes == SizesAsked::Read {
                let mut usage = words(&["MEMORY", "USAGE"]);
                usage.push(name.clone());
                calls.push(scan_call(&asked.connection, asked.database, usage));
            }
            calls
        })
        .collect();
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests,
        // A server that refuses MEMORY USAGE or OBJECT ENCODING still answers the other lines: `parse` says `—`.
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// `timeLeft?: number | null`: absent, `null` for a persistent key, or the milliseconds.
#[allow(clippy::ref_option, reason = "the shape `serialize_with` is given")]
fn serialize_time_left<S: Serializer>(left: &Option<Option<f64>>, serializer: S) -> Result<S::Ok, S::Error> {
    match left {
        Some(Some(left)) => js_number(*left).serialize(serializer),
        _ => serializer.serialize_none(),
    }
}

/// What was read of one key.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyDetails {
    /// The key's name.
    pub name: KeyName,
    /// `PTTL` answered `-2`, or the size was nil: the row is marked **gone**.
    pub gone: bool,
    /// The time left in ms; `Some(None)` for a persistent key (`PTTL` `-1`); `None` when it was not read.
    #[serde(serialize_with = "serialize_time_left", skip_serializing_if = "Option::is_none")]
    pub time_left: Option<Option<f64>>,
    /// The bytes `MEMORY USAGE` answered.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub size: Option<f64>,
}

/// Whether the server reports sizes, as one read found it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SizesRead {
    /// It does.
    Read,
    /// The server refused `MEMORY USAGE`, which is not sent again in this tab.
    Refused,
    /// It was not asked.
    Skipped,
}

/// What one read gave: each key's details, and whether the server reports sizes.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DetailsRead {
    /// Each key's details, in the order asked.
    pub keys: Vec<KeyDetails>,
    /// Whether the server reports sizes.
    pub sizes: SizesRead,
}

/// Whether a reply is an error the server gave: inside a reply, or a request that failed (`failedRequests`).
fn is_refused(replies: &[Reply], index: usize) -> bool {
    matches!(replies.get(index), Some(Reply::Failed { .. })) || is_error_reply(redis_reply(replies, index))
}

#[allow(clippy::float_cmp)]
fn key_details(name: &KeyName, pttl: Option<&RedisReply>, size: Option<&RedisReply>, sizes: SizesAsked) -> KeyDetails {
    let left = number_of(pttl);
    let bytes = number_of(size);
    let gone = left == Some(-2.0) || (sizes == SizesAsked::Read && size == Some(&RedisReply::Null));
    KeyDetails {
        name: name.clone(),
        gone,
        time_left: if gone { None } else { left.map(|left| if left == -1.0 { None } else { Some(left) }) },
        size: if gone { None } else { bytes },
    }
}

/// Feature: key.details — the expiry and the size of each key, in the order asked.
#[must_use]
pub fn details_read(replies: &[Reply], args: &Json) -> DetailsRead {
    let asked = asked_of(args);
    let each = if asked.sizes == SizesAsked::Read { 2 } else { 1 };
    let keys = asked
        .keys
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let size = if asked.sizes == SizesAsked::Read { redis_reply(replies, index * each + 1) } else { None };
            key_details(name, redis_reply(replies, index * each), size, asked.sizes)
        })
        .collect();
    let refused =
        asked.sizes == SizesAsked::Read && (0..asked.keys.len()).any(|index| is_refused(replies, index * each + 1));
    let sizes = match (asked.sizes, refused) {
        (SizesAsked::Skip, _) => SizesRead::Skipped,
        (SizesAsked::Read, true) => SizesRead::Refused,
        (SizesAsked::Read, false) => SizesRead::Read,
    };
    DetailsRead { keys, sizes }
}

/// Feature: key.details — [`details_read`], as the result crosses the bridge.
///
/// # Errors
/// None.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&details_read(replies, args)))
}

/// The date of expiry: the time of the read plus the time left; `None` for a persistent key.
#[must_use]
pub fn expires_at_of(time_left: Option<f64>, read_at: f64) -> Option<f64> {
    time_left.map(|left| read_at + left)
}

/// The size as the table writes it: `512 B`, `1.2 KB`, `3.4 MB`, or `—` where the server does not report it.
#[must_use]
pub fn size_cell_text(size: Option<f64>) -> String {
    size.map_or_else(|| text::inspect::REFUSED.to_owned(), size_text)
}

/// The tooltip of the **Size** column on a server that does not report sizes.
pub const NO_SIZE_TOOLTIP: &str = text::details::NO_SIZE;

/// The names of the rows on screen that have not been read: what the table reads once it settles.
#[must_use]
pub fn unread_on_screen(on_screen: &[KeyName], read: &HashSet<String>) -> Vec<KeyName> {
    on_screen.iter().filter(|name| !read.contains(&hex_of(name.as_slice()))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::key::format_expiry::expiry_cell_text;
    use crate::key::select::{KeySelection, SelectGesture, selection_after};
    use crate::key::testing::{cache, key_context, name, on_database, recorded_replies, sent};
    use std::collections::BTreeSet;

    fn context() -> Context {
        key_context("key.details", on_database(0))
    }

    fn redis(replies: Vec<RedisReply>) -> Vec<Reply> {
        replies.into_iter().map(Reply::Redis).collect()
    }

    fn recorded_args() -> Json {
        details_args(
            &cache().saved.id,
            15,
            &[name("user:7"), name("orders:41"), name("nothing:here")],
            SizesAsked::Read,
        )
    }

    mod key_details {
        use super::*;

        #[test]
        fn sends_30_pttl_and_30_memory_usage_in_one_pipeline_for_30_rows_on_screen() {
            let on_screen: Vec<KeyName> = (0..30).map(|index| name(&format!("orders:{index}"))).collect();
            let words =
                sent(&request(&context(), &details_args(&cache().saved.id, 0, &on_screen, SizesAsked::Read)).unwrap());
            assert_eq!(words.len(), 60);
            assert_eq!(words.iter().filter(|each| each.starts_with("PTTL ")).count(), 30);
            assert_eq!(words.iter().filter(|each| each.starts_with("MEMORY USAGE ")).count(), 30);
            assert_eq!(words[..2], ["PTTL orders:0", "MEMORY USAGE orders:0"]);
        }

        #[test]
        fn reads_the_rows_on_screen_150_ms_after_the_table_stops_scrolling() {
            assert_eq!(SETTLE_MS, 150);
        }

        #[test]
        fn does_not_read_again_rows_read_once() {
            let read = HashSet::from([hex_of(b"a"), hex_of(b"b")]);
            assert_eq!(unread_on_screen(&[name("a"), name("c"), name("b")], &read), [name("c")]);
        }

        #[test]
        fn shows_2_h_5_min_for_pttl_7_500_000_and_for_1() {
            let now = 1_763_400_000_000.0;
            let replies = redis(vec![
                RedisReply::Number(7_500_000.0),
                RedisReply::Number(64.0),
                RedisReply::Number(-1.0),
                RedisReply::Number(88.0),
            ]);
            let read =
                details_read(&replies, &details_args(&cache().saved.id, 0, &[name("a"), name("b")], SizesAsked::Read));
            let left = |at: usize| read.keys.get(at).and_then(|key| key.time_left).flatten();
            assert_eq!(expiry_cell_text(expires_at_of(left(0), now), now), "2 h 5 min");
            assert_eq!(expiry_cell_text(expires_at_of(left(1), now), now), "—");
        }

        #[test]
        fn marks_gone_a_key_deleted_after_the_scan_which_leaves_the_selection() {
            let read = details_read(&redis(recorded_replies("details")), &recorded_args());
            assert_json(
                &read,
                &json!({
                    "keys": [
                        { "name": name("user:7"), "gone": false, "timeLeft": null, "size": 88 },
                        { "name": name("orders:41"), "gone": false, "timeLeft": 7_499_955, "size": 64 },
                        { "name": name("nothing:here"), "gone": true },
                    ],
                    "sizes": "read",
                }),
            );
            let selected =
                KeySelection { keys: BTreeSet::from([hex_of(b"nothing:here"), hex_of(b"user:7")]), anchor: None };
            let after = selection_after(&selected, &SelectGesture::Gone { key: name("nothing:here") }, &[]);
            assert_eq!(after.keys.into_iter().collect::<Vec<_>>(), [hex_of(b"user:7")]);
        }

        #[test]
        fn shows_1_2_kb_for_a_key_of_1_228_bytes() {
            assert_eq!(size_cell_text(Some(1228.0)), "1.2 KB");
            assert_eq!(size_cell_text(Some(512.0)), "512 B");
        }

        #[test]
        fn shows_for_every_size_on_a_server_that_refuses_memory_usage_and_sends_it_no_more() {
            let refused = recorded_replies("unknown-command").remove(0);
            let replies =
                redis(vec![RedisReply::Number(7_500_000.0), refused.clone(), RedisReply::Number(-1.0), refused]);
            let read =
                details_read(&replies, &details_args(&cache().saved.id, 0, &[name("a"), name("b")], SizesAsked::Read));
            assert_eq!(read.sizes, SizesRead::Refused);
            assert_eq!(read.keys.iter().map(|key| size_cell_text(key.size)).collect::<Vec<_>>(), ["—", "—"]);
            assert_eq!(NO_SIZE_TOOLTIP, "This server does not report the size of a key.");
            let next = details_args(&cache().saved.id, 0, &[name("c")], SizesAsked::Skip);
            assert_eq!(sent(&request(&context(), &next).unwrap()), ["PTTL c"]);
            assert_json(
                &details_read(&redis(vec![RedisReply::Number(-1.0)]), &next),
                &json!({ "keys": [{ "name": name("c"), "gone": false, "timeLeft": null }], "sizes": "skipped" }),
            );
        }
    }
}
