//! Ported from `src/features/value/read-stream.ts`
//! Feature: value.read-stream — reads the entries of a stream a page at a time, newest first with `XREVRANGE` or
//! oldest first with `XRANGE`, all of them or those between two IDs or two dates, with `XLEN` in the same pipeline.
//! The next page starts after the last ID shown, left out with `(`: the core sends the key tab each page and keeps
//! that ID, which **Load more** resumes from (D84).

use super::format::{Form, shown};
use super::pages::{no_page, page_step};
use super::read_hash::form_arg;
use super::text::read_text;
use super::types::{
    COMPACT_ITEMS, PAGE_SIZE, Word, engine_read, fields_of, key_of, redis_replies, reply_bytes, reply_items,
    reply_number, reply_text, text_of, text_word,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadStart, ReadStep, Reply, refuse};
use datardo_shared::js::{js_number_text, js_trim, string_to_number};
use datardo_shared::json::{Bytes, Json, serialize_js_number, to_json};
use datardo_shared::zone::LocalZone;
use regress::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// The order of the entries shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum StreamOrder {
    Newest,
    Oldest,
}

/// What a read of a stream is started with.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StreamArgs {
    /// The form.
    pub form: Form,
    /// The order.
    pub order: StreamOrder,
    /// **From** as typed; empty is the end of the stream.
    pub from: String,
    /// **To** as typed; empty is the end of the stream.
    pub to: String,
    /// The last ID shown, for **Load more**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

/// The arguments of a read, from JSON.
#[must_use]
pub fn stream_args(args: &Json) -> StreamArgs {
    let fields = fields_of(Some(args));
    StreamArgs {
        form: form_arg(args),
        order: if fields.get("order").and_then(Json::as_str) == Some("oldest") {
            StreamOrder::Oldest
        } else {
            StreamOrder::Newest
        },
        from: text_of(fields.get("from"), ""),
        to: text_of(fields.get("to"), ""),
        after: fields.get("after").and_then(Json::as_str).map(str::to_owned),
    }
}

/// The first part of an ID before the year 2000 (946,684,800,000 ms, Datardo's choice) is not a time.
pub const EARLIEST_TIME: f64 = 946_684_800_000.0;

static LOCAL_TIME: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^(\d{4})-(\d{2})-(\d{2})(?:[ T](\d{2}):(\d{2})(?::(\d{2}))?)?$", "u").ok());

/// Milliseconds since 1970 UTC of a date and time typed in the local time zone: `2026-11-18 12:00`.
#[allow(clippy::cast_possible_truncation)]
fn local_time(typed: &str, zone: &LocalZone) -> Option<f64> {
    let found = LOCAL_TIME.as_ref()?.find(typed)?;
    let part = |index: usize| -> i64 {
        found.group(index).and_then(|range| typed.get(range)).map_or(0.0, string_to_number) as i64
    };
    let (year, month, day) = (part(1), part(2), part(3));
    let time = zone.time(year, month - 1, day, part(4), part(5), part(6))?;
    let fields = zone.fields(time)?;
    (fields.month == month - 1 && fields.date == day).then_some(time)
}

fn is_id(text: &str) -> bool {
    let (first, second) = match text.split_once('-') {
        Some((first, second)) => (first, Some(second)),
        None => (text, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    digits(first) && second.is_none_or(digits)
}

/// A bound as sent: an ID (`1700000000000-0`), the first part of one (`1700000000000`), or a date and time in the
/// local time zone as its milliseconds; `""` for the end of the stream; none when it is none of these.
#[must_use]
pub fn stream_bound(typed: &str, zone: &LocalZone) -> Option<String> {
    let text = js_trim(typed);
    if text.is_empty() || is_id(text) {
        return Some(text.to_owned());
    }
    local_time(text, zone).map(js_number_text)
}

fn range_command(key: &[u8], asked: &StreamArgs, from: &str, to: &str) -> Vec<Word> {
    let count = if asked.form == Form::Compact { COMPACT_ITEMS } else { PAGE_SIZE };
    let key = Word::Bytes(key.to_vec());
    let tail = [text_word("COUNT"), Word::Text(count.to_string())];
    if asked.form == Form::Compact {
        return [vec![text_word("XREVRANGE"), key, text_word("+"), text_word("-")], tail.to_vec()].concat();
    }
    let after = asked.after.as_ref().map(|after| format!("({after}"));
    let end = |bound: &str, otherwise: &str| if bound.is_empty() { otherwise.to_owned() } else { bound.to_owned() };
    let words = if asked.order == StreamOrder::Newest {
        vec![text_word("XREVRANGE"), key, Word::Text(after.unwrap_or_else(|| end(to, "+"))), Word::Text(end(from, "-"))]
    } else {
        vec![text_word("XRANGE"), key, Word::Text(after.unwrap_or_else(|| end(from, "-"))), Word::Text(end(to, "+"))]
    };
    [words, tail.to_vec()].concat()
}

/// Feature: value.read-stream — `XLEN <key>` and the page; a bound that is neither an ID nor a date is refused.
///
/// # Errors
/// When the feature is not started on a key.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = stream_args(args);
    let (Some(from), Some(to)) = (stream_bound(&asked.from, &context.zone), stream_bound(&asked.to, &context.zone))
    else {
        return Ok(ReadStart::Outcome(refuse("value.read-stream/invalid", read_text::STREAM_BOUND)));
    };
    let at = key_of(context)?;
    let commands =
        vec![vec![text_word("XLEN"), Word::Bytes(at.key.clone())], range_command(&at.key, &asked, &from, &to)];
    Ok(ReadStart::Request(engine_read(&at, &commands)))
}

/// An entry of a stream: its ID and its pairs, in their order, a name repeated as often as it is.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StreamEntry {
    /// Its ID.
    pub id: String,
    /// Its pairs.
    pub fields: Vec<(Bytes, Bytes)>,
}

/// A page of a stream.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct StreamPage {
    /// The length of the stream.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
    /// The entries.
    pub entries: Vec<StreamEntry>,
    /// Whether more can be loaded.
    pub more: bool,
}

/// The pairs of an entry: a flat list of names and values, or a map.
fn entry_pairs(reply: Option<&RedisReply>) -> Vec<(Bytes, Bytes)> {
    let flat: Vec<&RedisReply> = match reply {
        Some(RedisReply::Map { entries, .. }) => entries.iter().flat_map(|(name, value)| [name, value]).collect(),
        _ => reply_items(reply).iter().collect(),
    };
    let bytes = |reply: &RedisReply| Bytes(reply_bytes(Some(reply)).unwrap_or_default());
    flat.as_chunks::<2>().0.iter().map(|[name, value]| (bytes(name), bytes(value))).collect()
}

/// The entries of a reply of `XRANGE` or `XREVRANGE`.
#[must_use]
pub fn stream_entries(reply: Option<&RedisReply>) -> Vec<StreamEntry> {
    reply_items(reply)
        .iter()
        .map(|entry| {
            let parts = reply_items(Some(entry));
            StreamEntry { id: reply_text(parts.first()).unwrap_or_default(), fields: entry_pairs(parts.get(1)) }
        })
        .collect()
}

/// The length and the entries, in the order shown.
#[must_use]
pub fn stream_page(replies: &[RedisReply], args: &Json) -> StreamPage {
    let asked = stream_args(args);
    let entries = stream_entries(replies.get(1));
    let more = asked.form == Form::Full && entries.len() >= PAGE_SIZE;
    StreamPage { count: reply_number(replies.first()).unwrap_or(0.0), entries, more }
}

/// Feature: value.read-stream — the length and the entries, in the order shown.
///
/// # Errors
/// None: the replies are read as they come.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&stream_page(&redis_replies(replies), args)))
}

/// Feature: value.read-stream — what a call sends and what follows it: the page goes to the window, and the read
/// pauses while more follows, to go on after the last ID shown (**Load more** resumes), or ends.
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let Ok(page) = serde_json::from_value::<StreamPage>(result.clone()) else {
        return no_page();
    };
    let after = page.entries.last().filter(|_| page.more).map(|last| ("after", Json::String(last.id.clone())));
    page_step(args, page, after)
}

/// Feature: value.read-stream, a page at each call in the core (D84).
pub const READ_STREAM: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "value.read-stream", request, parse, after: None }, next };

/// The **Time** column: the first part of the ID as a local date and time, or `—` before the year 2000.
#[must_use]
pub fn entry_time(id: &str, zone: &LocalZone) -> String {
    let time = string_to_number(id.split('-').next().unwrap_or_default());
    if !time.is_finite() || time < EARLIEST_TIME {
        return "—".to_owned();
    }
    let Some(date) = zone.fields(time) else {
        // Beyond what `Date` holds: each getter gives `NaN`.
        return "NaN-NaN-NaN NaN:NaN:NaN".to_owned();
    };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        date.year,
        date.month + 1,
        date.date,
        date.hours,
        date.minutes,
        date.seconds
    )
}

/// The **Fields** column: the pairs on one line, each part in its compact form: `type=signup user=7`.
#[must_use]
pub fn fields_line(entry: &StreamEntry) -> String {
    entry
        .fields
        .iter()
        .map(|(name, value)| {
            format!("{}={}", shown(&name.0, None, Form::Compact).text, shown(&value.0, None, Form::Compact).text)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    mod value_read_stream {
        use super::super::*;
        use crate::value::pages::PageDelta;
        use crate::value::pages::testing::resumed;
        use crate::value::testing::{KeyContext, key_context_with, read_commands, read_refusal, recorded_read, utf8};
        use datardo_shared::feature::ReadNext;
        use serde_json::json;

        fn context() -> Context {
            key_context_with("value.read-stream", &KeyContext { key: Some(utf8("events")), ..KeyContext::default() })
        }

        fn commands(args: &Json) -> Vec<String> {
            read_commands(&request(&context(), args).unwrap())
        }

        fn recorded(name: &str) -> StreamPage {
            let (args, replies) = recorded_read(name);
            stream_page(&redis_replies(&replies), &args)
        }

        #[test]
        fn opens_with_xlen_and_xrevrange_count_200_the_newest_entry_first() {
            assert_eq!(commands(&json!({})), vec!["XLEN events", "XREVRANGE events + - COUNT 200"]);
            let page = recorded("stream-newest");
            assert_eq!(page.count, 3.0);
            assert_eq!(
                page.entries.iter().map(|each| each.id.as_str()).collect::<Vec<_>>(),
                vec!["1763400000002-0", "1763400000001-0", "1763400000000-0"]
            );
        }

        /// The replies of `XLEN` and of a page of `count` entries, the last with the ID `last`.
        fn replies(length: f64, count: usize, last: &str) -> Vec<RedisReply> {
            let entry = |id: String| {
                RedisReply::Array(vec![
                    RedisReply::Bytes(Bytes::from_text(&id)),
                    RedisReply::Array(vec![
                        RedisReply::Bytes(Bytes::from_text("type")),
                        RedisReply::Bytes(Bytes::from_text("signup")),
                    ]),
                ])
            };
            let mut entries: Vec<RedisReply> = (1..count).map(|index| entry(format!("17000000{index:05}-0"))).collect();
            if count > 0 {
                entries.push(entry(last.to_owned()));
            }
            vec![RedisReply::Number(length), RedisReply::Array(entries)]
        }

        /// One call of the read: what it sends to the window, and what follows it.
        fn step(args: &Json, replies: &[RedisReply]) -> (PageDelta<StreamPage>, ReadStep) {
            let step = next(&context(), &to_json(&stream_page(replies, args)), args);
            (serde_json::from_value(step.delta.clone()).unwrap(), step)
        }

        #[test]
        fn loads_more_after_the_last_id_shown() {
            let (first, after) = step(&json!({ "tabRun": 1 }), &replies(1204.0, 200, "1700000000000-0"));
            assert!(first.page.more);
            let more = resumed(&after);
            assert_eq!(commands(&more)[1], "XREVRANGE events (1700000000000-0 - COUNT 200");
            let (second, end) = step(&more, &replies(1204.0, 3, "1699999999990-0"));
            assert_eq!(second.calls, 2);
            assert_eq!(second.tab_run, Some(json!(1)));
            assert!(!second.page.more);
            assert_eq!(end.next, ReadNext::End);
            let oldest = json!({ "order": "oldest", "from": "1700000000000" });
            let (_, after) = step(&oldest, &replies(1204.0, 200, "1700000000300-0"));
            assert_eq!(commands(&resumed(&after))[1], "XRANGE events (1700000000300-0 + COUNT 200");
        }

        #[test]
        fn reads_oldest_first_with_xrange_and_from_1700000000000() {
            assert_eq!(commands(&json!({ "order": "oldest" }))[1], "XRANGE events - + COUNT 200");
            assert_eq!(
                commands(&json!({ "order": "oldest", "from": "1700000000000" }))[1],
                "XRANGE events 1700000000000 + COUNT 200"
            );
            assert_eq!(recorded("stream-oldest").entries[0].id, "1763400000000-0");
        }

        #[test]
        fn shows_the_time_of_an_id_in_the_local_time_zone_and_before_the_year_2000() {
            assert_eq!(entry_time("1700000000000-0", &LocalZone::UTC), "2023-11-14 22:13:20");
            let rome = LocalZone::parse("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
            assert_eq!(entry_time("1700000000000-0", &rome), "2023-11-14 23:13:20");
            assert_eq!(entry_time("5-0", &LocalZone::UTC), "—");
        }

        #[test]
        fn shows_type_signup_user_7_in_fields() {
            let entry = StreamEntry {
                id: "1-0".to_owned(),
                fields: vec![
                    (Bytes::from_text("type"), Bytes::from_text("signup")),
                    (Bytes::from_text("user"), Bytes::from_text("7")),
                ],
            };
            assert_eq!(fields_line(&entry), "type=signup user=7");
        }

        #[test]
        fn refuses_a_bound_that_is_neither_an_id_nor_a_date() {
            assert_eq!(
                read_refusal(&request(&context(), &json!({ "from": "yesterday" })).unwrap()),
                json!({ "code": "value.read-stream/invalid",
                        "message": "Enter an ID, for example 1700000000000-0, or a date and time." })
            );
        }

        #[test]
        fn reads_a_date_in_the_local_time_zone_as_its_milliseconds() {
            let rome = LocalZone::parse("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
            assert_eq!(stream_bound("2026-11-18 12:00", &rome).as_deref(), Some("1794999600000"));
            assert_eq!(stream_bound("2026-11-18", &LocalZone::UTC).as_deref(), Some("1794960000000"));
            assert_eq!(stream_bound("2026-02-30", &LocalZone::UTC), None);
            assert_eq!(stream_bound(" 17-3 ", &LocalZone::UTC).as_deref(), Some("17-3"));
        }

        #[test]
        fn ends_a_stream_without_entries_and_the_compact_form_with_their_page() {
            let (empty, end) = step(&json!({}), &replies(0.0, 0, ""));
            assert!(empty.page.entries.is_empty());
            assert_eq!(end.next, ReadNext::End);
            let compact = json!({ "form": "compact" });
            assert_eq!(commands(&compact)[1], "XREVRANGE events + - COUNT 20");
            let (page, end) = step(&compact, &replies(1204.0, 20, "1700000000000-0"));
            assert_eq!(page.page.entries.len(), 20);
            assert_eq!(end.next, ReadNext::End);
            assert_eq!(to_json(&empty), json!({ "count": 0, "entries": [], "more": false, "calls": 1 }));
        }
    }
}
