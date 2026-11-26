//! Ported from `src/features/value/read-hash.ts`
//! Feature: value.read-hash — reads the fields of a hash a page at a time with `HSCAN`, all of them or those whose name
//! matches the filter, and on Redis 7.4 or later the expiry of each field with `HPTTL`. A run of calls stops at cursor
//! 0, at 200 fields found or after 100 calls; **Load more** starts the next run. The scan of a set works the same way.

use super::format::Form;
use super::types::{
    COMPACT_ITEMS, PAGE_SIZE, Word, bytes_of, engine_read, fields_of, filter_pattern, hex_of, key_of, redis_replies,
    reply_bytes, reply_items, reply_number, reply_text, text_of, text_word,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::js::serialize_opt_js_number;
use datardo_shared::json::{Bytes, Json, to_json};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A run of a scan stops after 100 calls (Datardo's choice), about 20,000 items looked at.
pub const MOST_CALLS: u32 = 100;

/// What a scan of a hash or a set is started with.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ScanArgs {
    /// The form.
    pub form: Form,
    /// The cursor.
    pub cursor: String,
    /// What is typed in the filter; empty for none.
    pub filter: String,
}

/// The form a Read of the area was started for: `args.form`, the full form unless it is `compact`.
#[must_use]
pub fn form_arg(args: &Json) -> Form {
    if fields_of(Some(args)).get("form").and_then(Json::as_str) == Some("compact") { Form::Compact } else { Form::Full }
}

/// The arguments of a scan, from JSON.
#[must_use]
pub fn scan_args(args: &Json) -> ScanArgs {
    let fields = fields_of(Some(args));
    ScanArgs {
        form: form_arg(args),
        cursor: text_of(fields.get("cursor"), "0"),
        filter: text_of(fields.get("filter"), ""),
    }
}

/// `<command> <key> <cursor> MATCH <pattern> COUNT 200`; `MATCH` only with a filter; `<command> <key> 0 COUNT 20`
/// compact. The command is `HSCAN` or `SSCAN`.
#[must_use]
pub fn scan_command(command: &str, key: &[u8], asked: &ScanArgs) -> Vec<Word> {
    let mut words = vec![text_word(command), Word::Bytes(key.to_vec())];
    if asked.form == Form::Compact {
        words.extend([text_word("0"), text_word("COUNT"), Word::Text(COMPACT_ITEMS.to_string())]);
        return words;
    }
    words.push(text_word(&asked.cursor));
    if let Some(pattern) = filter_pattern(&asked.filter) {
        words.extend([text_word("MATCH"), Word::Text(pattern)]);
    }
    words.extend([text_word("COUNT"), Word::Text(PAGE_SIZE.to_string())]);
    words
}

/// `HPTTL <key> FIELDS <n> <field> …`, for the **Expiry** column.
#[must_use]
pub fn expiry_command(key: &[u8], fields: &[Vec<u8>]) -> Vec<Word> {
    let mut words =
        vec![text_word("HPTTL"), Word::Bytes(key.to_vec()), text_word("FIELDS"), Word::Text(fields.len().to_string())];
    words.extend(fields.iter().map(|field| Word::Bytes(field.clone())));
    words
}

fn expiry_fields(args: &Json) -> Option<Vec<Vec<u8>>> {
    let asked = fields_of(Some(args)).get("expiryOf")?.as_array()?;
    Some(asked.iter().map(|each| bytes_of(Some(each)).unwrap_or_default()).collect())
}

/// Feature: value.read-hash — one `HSCAN`; or, with `args.expiryOf` (the fields of a reply), their `HPTTL`.
///
/// # Errors
/// When the feature is not started on a key.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let at = key_of(context)?;
    let command = match expiry_fields(args) {
        None => scan_command("HSCAN", &at.key, &scan_args(args)),
        Some(fields) => expiry_command(&at.key, &fields),
    };
    Ok(ReadStart::Request(engine_read(&at, &[command])))
}

/// A field of a hash and its value, as bytes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct HashField {
    /// The field's name.
    pub field: Bytes,
    /// Its value.
    pub value: Bytes,
}

/// What one call of a scan gives: the next cursor and the items.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ScanPage<T> {
    /// The next cursor.
    pub cursor: String,
    /// The items.
    pub items: Vec<T>,
}

/// The cursor and the flat list of a reply of `HSCAN` or `SSCAN`.
#[must_use]
pub fn scan_reply(reply: Option<&RedisReply>) -> (String, Vec<Vec<u8>>) {
    let items = reply_items(reply);
    let words = reply_items(items.get(1)).iter().map(|each| reply_bytes(Some(each)).unwrap_or_default()).collect();
    (reply_text(items.first()).unwrap_or_else(|| "0".to_owned()), words)
}

/// The milliseconds left of each field, as `HPTTL` answers; none for a field without an expiry.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Expiries {
    /// Each field's milliseconds left.
    #[serde(serialize_with = "serialize_expiries")]
    pub expiries: Vec<Option<f64>>,
}

#[allow(clippy::ref_option)]
fn serialize_expiries<S: serde::Serializer>(expiries: &[Option<f64>], serializer: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    struct Each<'a>(&'a Option<f64>);
    impl Serialize for Each<'_> {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serialize_opt_js_number(self.0, serializer)
        }
    }
    let mut seq = serializer.serialize_seq(Some(expiries.len()))?;
    for each in expiries {
        seq.serialize_element(&Each(each))?;
    }
    seq.end()
}

/// The page of an `HSCAN`.
#[must_use]
pub fn hash_page(replies: &[RedisReply]) -> ScanPage<HashField> {
    let (cursor, words) = scan_reply(replies.first());
    let items = words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[field, value]| HashField { field: Bytes(field.clone()), value: Bytes(value.clone()) })
        .collect();
    ScanPage { cursor, items }
}

/// Each field's milliseconds left of an `HPTTL` (none for none).
#[must_use]
pub fn expiries_of(replies: &[RedisReply]) -> Expiries {
    Expiries {
        expiries: reply_items(replies.first())
            .iter()
            .map(|each| reply_number(Some(each)).filter(|left| *left >= 0.0))
            .collect(),
    }
}

/// Feature: value.read-hash — the fields of an `HSCAN` (`{ cursor, items }`), or, for `HPTTL`, each field's
/// milliseconds left (`{ expiries }`, `null` for none).
///
/// # Errors
/// None: the replies are read as they come.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies = redis_replies(replies);
    if expiry_fields(args).is_some() {
        return Ok(to_json(&expiries_of(&replies)));
    }
    Ok(to_json(&hash_page(&replies)))
}

/// Feature: value.read-hash.
pub const READ_HASH: ReadFeature = ReadFeature { id: "value.read-hash", request, parse, after: None };

/// How a run of a scan ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanEnd {
    /// The cursor came back 0.
    Whole,
    /// 200 items or 100 calls: **Load more** goes on.
    Paused,
}

/// A scan in progress: the items found, the cursor, and the calls and items of the current run.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanState<T> {
    /// The items found.
    pub items: Vec<T>,
    /// The cursor.
    pub cursor: String,
    /// The calls of the current run.
    pub calls: u32,
    /// The items found in the current run.
    pub found_in_run: usize,
    /// How the run ended; none while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<ScanEnd>,
}

/// No call made yet.
#[must_use]
pub fn scan_start<T>() -> ScanState<T> {
    ScanState { items: vec![], cursor: "0".to_owned(), calls: 0, found_in_run: 0, ended: None }
}

/// The scan after one more reply: items returned twice are listed once, by `name_of`.
#[must_use]
pub fn after_scan_page<T: Clone>(
    state: &ScanState<T>,
    page: &ScanPage<T>,
    name_of: impl Fn(&T) -> &[u8],
) -> ScanState<T> {
    let mut seen: HashSet<String> = state.items.iter().map(|item| hex_of(name_of(item))).collect();
    let fresh: Vec<T> = page.items.iter().filter(|item| seen.insert(hex_of(name_of(item)))).cloned().collect();
    let found_in_run = state.found_in_run + fresh.len();
    let calls = state.calls + 1;
    let mut items = state.items.clone();
    items.extend(fresh);
    let ended = if page.cursor == "0" {
        Some(ScanEnd::Whole)
    } else if found_in_run >= PAGE_SIZE || calls >= MOST_CALLS {
        Some(ScanEnd::Paused)
    } else {
        None
    };
    ScanState { items, cursor: page.cursor.clone(), calls, found_in_run, ended }
}

/// **Load more**: a new run from the cursor where the last one paused.
#[must_use]
pub fn next_run<T: Clone>(state: &ScanState<T>) -> ScanState<T> {
    if state.ended == Some(ScanEnd::Paused) {
        ScanState { items: state.items.clone(), cursor: state.cursor.clone(), calls: 0, found_in_run: 0, ended: None }
    } else {
        state.clone()
    }
}

/// The arguments of the next call of a scan, or none when the run has ended.
#[must_use]
pub fn next_scan_args<T>(state: &ScanState<T>, filter: &str) -> Option<ScanArgs> {
    state.ended.is_none().then(|| ScanArgs {
        form: Form::Full,
        cursor: state.cursor.clone(),
        filter: filter.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    mod value_read_hash {
        use super::super::*;
        use crate::value::testing::{key_context, read_commands, recorded_read, utf8};
        use serde_json::json;

        fn text(bytes: &[u8]) -> String {
            String::from_utf8_lossy(bytes).into_owned()
        }

        #[test]
        fn scans_user_7_with_hscan_user_7_0_count_200_and_parses_the_recorded_reply() {
            let context = key_context("value.read-hash");
            assert_eq!(read_commands(&request(&context, &json!({})).unwrap()), vec!["HSCAN user:7 0 COUNT 200"]);
            let (_, replies) = recorded_read("hash-scan");
            let page = hash_page(&redis_replies(&replies));
            let items: Vec<(String, String)> =
                page.items.iter().map(|each| (text(&each.field.0), text(&each.value.0))).collect();
            assert_eq!(
                items,
                vec![
                    ("nickname".to_owned(), "Ada".to_owned()),
                    ("name".to_owned(), "Ada Lovelace".to_owned()),
                    ("age".to_owned(), "36".to_owned())
                ]
            );
        }

        #[test]
        fn filters_with_match_nick() {
            let context = key_context("value.read-hash");
            assert_eq!(
                read_commands(&request(&context, &json!({ "filter": "nick" })).unwrap()),
                vec!["HSCAN user:7 0 MATCH *nick* COUNT 200"]
            );
        }

        #[test]
        fn stops_a_run_at_200_found_and_load_more_goes_on_from_the_cursor() {
            let items: Vec<HashField> = (0..200)
                .map(|index| HashField { field: Bytes(utf8(&format!("f{index}"))), value: Bytes(utf8("v")) })
                .collect();
            let paused =
                after_scan_page(&scan_start::<HashField>(), &ScanPage { cursor: "4096".to_owned(), items }, |each| {
                    &each.field.0
                });
            assert_eq!(paused.ended, Some(ScanEnd::Paused));
            assert_eq!(next_scan_args(&paused, ""), None);
            assert_eq!(
                to_json(&next_scan_args(&next_run(&paused), "")),
                json!({ "form": "full", "cursor": "4096", "filter": "" })
            );
        }

        #[test]
        fn stops_a_run_that_finds_nothing_after_100_calls_and_offers_load_more() {
            let mut state = scan_start::<HashField>();
            for _ in 0..100 {
                state =
                    after_scan_page(&state, &ScanPage { cursor: "17".to_owned(), items: vec![] }, |each| &each.field.0);
            }
            assert_eq!(state.calls, 100);
            assert_eq!(state.ended, Some(ScanEnd::Paused));
        }

        #[test]
        fn reads_the_expiry_of_each_field_with_hpttl_from_the_recorded_reply() {
            let context = key_context("value.read-hash");
            let (args, replies) = recorded_read("hash-expiry");
            assert_eq!(read_commands(&request(&context, &args).unwrap()), vec!["HPTTL user:7 FIELDS 2 nickname name"]);
            let parsed = parse(&replies, &args).unwrap();
            assert!(parsed["expiries"][0].as_f64().unwrap() > 0.0);
            assert_eq!(parsed["expiries"][1], Json::Null);
        }
    }
}
