//! Ported from `src/features/value/read-hash.ts`
//! Feature: value.read-hash — reads the fields of a hash a page at a time with `HSCAN`, all of them or those whose name
//! matches the filter, and on Redis 7.4 or later the expiry of each field with `HPTTL`. The core calls it again with
//! the cursor each reply gives, sending the page the rows each call adds (D84); a run of calls stops at cursor 0, at
//! 200 fields found or after 100 calls, and **Load more** starts the next run from where it stopped. The scan of a set
//! works the same way (`value.read-set`).

use super::format::Form;
use super::types::{
    COMPACT_ITEMS, FIELD_EXPIRY_VERSION, PAGE_SIZE, Word, engine_read, fields_of, filter_pattern, hex_of, key_of,
    redis_replies, reply_bytes, reply_items, reply_number, reply_text, server_is_at_least, text_of, text_word,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadNext, ReadStart, ReadStep, Reply};
use datardo_shared::js::serialize_opt_js_number;
use datardo_shared::json::{Bytes, Json, to_json};
use serde::de::DeserializeOwned;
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
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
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

/// How a run of a scan ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanEnd {
    /// The cursor came back 0.
    Whole,
    /// 200 items or 100 calls: **Load more** goes on.
    Paused,
}

/// Where a scan of a hash or a set is, as the arguments of its next call carry it (D84), beside the cursor and the
/// filter: what the window never needs again.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanCarried {
    /// The names found so far, in hexadecimal: a name a later reply gives again is left out.
    #[serde(default)]
    pub seen: Vec<String>,
    /// The calls of the whole scan.
    #[serde(default)]
    pub calls: u32,
    /// The calls of the run in progress.
    #[serde(default)]
    pub run_calls: u32,
    /// The items found by the run in progress.
    #[serde(default)]
    pub found_in_run: usize,
    /// The fields of a hash's page whose expiries the next call reads (`HPTTL`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<Vec<HashField>>,
    /// The first call of a run that **Load more** started: the counters of the run start again.
    #[serde(default)]
    pub resume: bool,
}

/// What a scan carries, from the arguments of a call.
#[must_use]
pub fn carried_of(args: &Json) -> ScanCarried {
    serde_json::from_value(args.clone()).unwrap_or_default()
}

/// What a step of a scan sends to the window: the rows new since the step before, how the run ended, the calls of the
/// whole scan (a step the window has already is left) and which run of the tab it is (`tabRun`, as the page gave it).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanDelta<T> {
    /// The rows this step found, after those before.
    pub rows: Vec<T>,
    /// How the run ended; none while it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<ScanEnd>,
    /// The calls of the whole scan.
    pub calls: u32,
    /// Which run of the tab this is, as the page started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_run: Option<Json>,
}

/// A row of a hash as a step sends it: the field, its value and, on Redis 7.4 or later, its milliseconds left.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct HashRow {
    /// The field's name.
    pub field: Bytes,
    /// Its value.
    pub value: Bytes,
    /// Its milliseconds left; none without an expiry of its own.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub left: Option<f64>,
}

/// The items of a page whose names were not found before, each once.
#[must_use]
pub fn fresh_items<T: Clone>(seen: &[String], items: &[T], name_of: impl Fn(&T) -> &[u8]) -> Vec<T> {
    let mut known: HashSet<String> = seen.iter().cloned().collect();
    items.iter().filter(|item| known.insert(hex_of(name_of(item)))).cloned().collect()
}

/// The arguments of the next call: those given, with the cursor and what the scan carries.
fn next_args(args: &Json, cursor: &str, carried: &ScanCarried) -> Json {
    let mut next = args.as_object().cloned().unwrap_or_default();
    for name in ["waiting", "resume"] {
        next.remove(name);
    }
    next.insert("cursor".to_owned(), Json::String(cursor.to_owned()));
    if let Json::Object(carried) = to_json(carried) {
        next.extend(carried);
    }
    Json::Object(next)
}

/// The step of a call that read a page's rows: they go to the window, and the scan goes on until its cursor comes back
/// 0 (the end) or its run found 200 items or made 100 calls (a pause **Load more** goes on from, with a new run).
#[must_use]
pub fn scan_step<T: Serialize>(
    args: &Json,
    carried: ScanCarried,
    cursor: &str,
    rows: Vec<T>,
    name_of: impl Fn(&T) -> &[u8],
) -> ReadStep {
    let (run_calls, found_in_run) = if carried.resume { (0, 0) } else { (carried.run_calls, carried.found_in_run) };
    let run_calls = run_calls + 1;
    let found_in_run = found_in_run + rows.len();
    let ended = if cursor == "0" {
        Some(ScanEnd::Whole)
    } else if found_in_run >= PAGE_SIZE || run_calls >= MOST_CALLS {
        Some(ScanEnd::Paused)
    } else {
        None
    };
    let mut seen = carried.seen;
    seen.extend(rows.iter().map(|row| hex_of(name_of(row))));
    let carried = ScanCarried { seen, calls: carried.calls + 1, run_calls, found_in_run, waiting: None, resume: false };
    let delta = ScanDelta { rows, ended, calls: carried.calls, tab_run: args.get("tabRun").cloned() };
    let next = match ended {
        Some(ScanEnd::Whole) => ReadNext::End,
        Some(ScanEnd::Paused) => ReadNext::Pause(next_args(args, cursor, &carried)),
        None => ReadNext::Continue(next_args(args, cursor, &carried)),
    };
    ReadStep { delta: to_json(&delta), next }
}

/// The step of the compact form: its one call ends the read.
#[must_use]
pub fn compact_step<T: Serialize>(args: &Json, cursor: &str, rows: Vec<T>) -> ReadStep {
    let ended = if cursor == "0" { ScanEnd::Whole } else { ScanEnd::Paused };
    let delta = ScanDelta { rows, ended: Some(ended), calls: 1, tab_run: args.get("tabRun").cloned() };
    ReadStep { delta: to_json(&delta), next: ReadNext::End }
}

/// A result of a call, read as what it should be; none when it is not.
#[must_use]
pub(crate) fn result_as<T: DeserializeOwned>(result: &Json) -> Option<T> {
    serde_json::from_value(result.clone()).ok()
}

/// Feature: value.read-hash — one call of the scan: `HSCAN` from the cursor; or, when the page before has fields whose
/// expiries are read, their `HPTTL`.
///
/// # Errors
/// When the feature is not started on a key.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let at = key_of(context)?;
    let command = match carried_of(args).waiting {
        None => scan_command("HSCAN", &at.key, &scan_args(args)),
        Some(fields) => {
            let names: Vec<Vec<u8>> = fields.into_iter().map(|each| each.field.0).collect();
            expiry_command(&at.key, &names)
        }
    };
    Ok(ReadStart::Request(engine_read(&at, &[command])))
}

/// Feature: value.read-hash — the fields of an `HSCAN` (`{ cursor, items }`), or, for `HPTTL`, each field's
/// milliseconds left (`{ expiries }`, `null` for none).
///
/// # Errors
/// None: the replies are read as they come.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies = redis_replies(replies);
    if carried_of(args).waiting.is_some() {
        return Ok(to_json(&expiries_of(&replies)));
    }
    Ok(to_json(&hash_page(&replies)))
}

fn row_of(field: HashField, left: Option<f64>) -> HashRow {
    HashRow { field: field.field, value: field.value, left }
}

fn row_name(row: &HashRow) -> &[u8] {
    &row.field.0
}

/// Whether the server keeps an expiry for each field (`HPTTL`, Redis 7.4 or later, or a version not known).
fn fields_expire(context: &Context) -> bool {
    key_of(context).is_ok_and(|at| server_is_at_least(context, &at, &FIELD_EXPIRY_VERSION))
}

/// Feature: value.read-hash — what a call sends and what follows it. A page with fields not found before, on a server
/// that keeps their expiries, sends nothing and reads their `HPTTL` next; then its rows go to the window, with their
/// milliseconds left, and the scan goes on as [`scan_step`] says. The compact form is one call.
#[must_use]
pub fn next(context: &Context, result: &Json, args: &Json) -> ReadStep {
    let mut carried = carried_of(args);
    if let Some(fields) = carried.waiting.take() {
        let expiries = result_as::<Expiries>(result).unwrap_or_default().expiries;
        let rows = fields
            .into_iter()
            .enumerate()
            .map(|(index, field)| row_of(field, expiries.get(index).copied().flatten()))
            .collect();
        return scan_step(args, carried, &scan_args(args).cursor, rows, row_name);
    }
    let Some(page) = result_as::<ScanPage<HashField>>(result) else {
        return ReadStep { delta: Json::Null, next: ReadNext::End };
    };
    if form_arg(args) == Form::Compact {
        let rows = page.items.into_iter().map(|field| row_of(field, None)).collect();
        return compact_step(args, &page.cursor, rows);
    }
    let fresh = fresh_items(&carried.seen, &page.items, |each| &each.field.0);
    if !fresh.is_empty() && fields_expire(context) {
        let waiting = ScanCarried { waiting: Some(fresh), ..carried };
        return ReadStep { delta: Json::Null, next: ReadNext::Continue(next_args(args, &page.cursor, &waiting)) };
    }
    let rows = fresh.into_iter().map(|field| row_of(field, None)).collect();
    scan_step(args, carried, &page.cursor, rows, row_name)
}

/// Feature: value.read-hash — the scan of a hash, call after call in the core (D84).
pub const READ_HASH: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "value.read-hash", request, parse, after: None }, next };

#[cfg(test)]
pub(crate) mod scanning {
    //! What the tests of the scans of a hash and of a set share: steps from pages, and the arguments that follow.
    use datardo_shared::feature::{ReadNext, ReadStep};
    use datardo_shared::json::Json;

    /// The arguments of the call that follows a step.
    pub(crate) fn args_of(next: &ReadNext) -> Json {
        match next {
            ReadNext::Continue(args) | ReadNext::Pause(args) => args.clone(),
            ReadNext::End => panic!("ended"),
        }
    }

    /// The arguments of a resume (**Load more**), as the runner makes them from those kept and those given.
    pub(crate) fn resumed(kept: &Json, tab_run: u32) -> Json {
        let mut more = kept.clone();
        more["resume"] = Json::Bool(true);
        more["tabRun"] = Json::from(tab_run);
        more
    }

    /// The delta of a step, which it must have.
    pub(crate) fn delta_of(step: &ReadStep) -> &Json {
        assert!(!step.delta.is_null(), "no delta: {step:?}");
        &step.delta
    }
}

#[cfg(test)]
mod tests {
    mod value_read_hash {
        use super::super::scanning::{args_of, delta_of, resumed};
        use super::super::*;
        use crate::value::testing::{KeyContext, key_context, key_context_with, read_commands, recorded_read, utf8};
        use serde_json::json;

        fn text(bytes: &[u8]) -> String {
            String::from_utf8_lossy(bytes).into_owned()
        }

        fn field(name: &str, value: &str) -> HashField {
            HashField { field: Bytes(utf8(name)), value: Bytes(utf8(value)) }
        }

        fn page(cursor: &str, items: Vec<HashField>) -> Json {
            to_json(&ScanPage { cursor: cursor.to_owned(), items })
        }

        fn many(from: usize, count: usize) -> Vec<HashField> {
            (from..from + count).map(|index| field(&format!("f{index}"), "v")).collect()
        }

        /// Redis 6.2, which has no `HPTTL`: a page's rows come with the `HSCAN` that read them.
        fn old_server() -> Context {
            key_context_with(
                "value.read-hash",
                &KeyContext { version: Some("6.2.14".to_owned()), ..KeyContext::default() },
            )
        }

        fn sent(context: &Context, args: &Json) -> Vec<String> {
            read_commands(&request(context, args).unwrap())
        }

        fn row_names(delta: &Json) -> Vec<String> {
            let delta: ScanDelta<HashRow> = serde_json::from_value(delta.clone()).unwrap();
            delta.rows.iter().map(|row| text(&row.field.0)).collect()
        }

        #[test]
        fn scans_user_7_with_hscan_user_7_0_count_200_and_parses_the_recorded_reply() {
            let context = key_context("value.read-hash");
            assert_eq!(sent(&context, &json!({})), vec!["HSCAN user:7 0 COUNT 200"]);
            let (args, replies) = recorded_read("hash-scan");
            let parsed = parse(&replies, &args).unwrap();
            let page: ScanPage<HashField> = serde_json::from_value(parsed.clone()).unwrap();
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
            let step = next(&old_server(), &parsed, &json!({ "form": "full", "tabRun": 4 }));
            assert_eq!(step.next, ReadNext::End);
            assert_eq!(
                delta_of(&step),
                &json!({
                    "rows": [
                        { "field": Bytes(utf8("nickname")), "value": Bytes(utf8("Ada")) },
                        { "field": Bytes(utf8("name")), "value": Bytes(utf8("Ada Lovelace")) },
                        { "field": Bytes(utf8("age")), "value": Bytes(utf8("36")) },
                    ],
                    "ended": "whole",
                    "calls": 1,
                    "tabRun": 4,
                })
            );
        }

        #[test]
        fn filters_with_match_nick() {
            let context = key_context("value.read-hash");
            assert_eq!(sent(&context, &json!({ "filter": "nick" })), vec!["HSCAN user:7 0 MATCH *nick* COUNT 200"]);
            let step = next(&old_server(), &page("88", vec![field("nickname", "Ada")]), &json!({ "filter": "nick" }));
            assert_eq!(sent(&context, &args_of(&step.next)), vec!["HSCAN user:7 88 MATCH *nick* COUNT 200"]);
        }

        #[test]
        fn stops_a_run_at_200_found_and_load_more_goes_on_from_the_cursor() {
            let context = old_server();
            let one = next(&context, &page("4096", many(0, 150)), &json!({ "tabRun": 1 }));
            assert!(matches!(one.next, ReadNext::Continue(_)));
            assert_eq!(delta_of(&one).get("ended"), None);
            let two = next(&context, &page("8192", many(150, 60)), &args_of(&one.next));
            assert_eq!(delta_of(&two)["ended"], "paused");
            assert_eq!(row_names(delta_of(&two)).len(), 60);
            let ReadNext::Pause(kept) = &two.next else { panic!("not paused") };
            let more = resumed(kept, 1);
            assert_eq!(sent(&context, &more), vec!["HSCAN user:7 8192 COUNT 200"]);
            let three = next(&context, &page("12288", many(210, 10)), &more);
            assert!(matches!(three.next, ReadNext::Continue(_)));
            assert_eq!(delta_of(&three)["calls"], 3);
            assert_eq!(carried_of(&args_of(&three.next)).run_calls, 1);
            assert_eq!(carried_of(&args_of(&three.next)).found_in_run, 10);
        }

        #[test]
        fn stops_a_run_that_finds_nothing_after_100_calls_and_offers_load_more() {
            let context = old_server();
            let mut step = next(&context, &page("17", vec![]), &json!({ "filter": "zzz" }));
            let mut calls = 1;
            while let ReadNext::Continue(args) = &step.next {
                step = next(&context, &page("17", vec![]), args);
                calls += 1;
            }
            assert_eq!(calls, 100);
            assert_eq!(delta_of(&step)["ended"], "paused");
            assert!(matches!(step.next, ReadNext::Pause(_)));
        }

        #[test]
        fn lists_a_field_returned_by_two_replies_once() {
            let context = old_server();
            let one = next(&context, &page("5", vec![field("a", "1"), field("b", "2")]), &json!({}));
            let two = next(&context, &page("0", vec![field("b", "2"), field("c", "3")]), &args_of(&one.next));
            assert_eq!(row_names(delta_of(&one)), ["a", "b"]);
            assert_eq!(row_names(delta_of(&two)), ["c"]);
            assert_eq!(two.next, ReadNext::End);
        }

        #[test]
        fn reads_the_expiry_of_each_field_with_hpttl_from_the_recorded_reply() {
            let context = key_context("value.read-hash");
            let scanned =
                next(&context, &page("0", vec![field("nickname", "Ada"), field("name", "Ada Lovelace")]), &json!({}));
            assert_eq!(scanned.delta, Json::Null);
            let waiting = args_of(&scanned.next);
            assert_eq!(sent(&context, &waiting), vec!["HPTTL user:7 FIELDS 2 nickname name"]);
            let (args, replies) = recorded_read("hash-expiry");
            assert_eq!(sent(&context, &args), vec!["HPTTL user:7 FIELDS 2 nickname name"]);
            let parsed = parse(&replies, &args).unwrap();
            assert!(parsed["expiries"][0].as_f64().unwrap() > 0.0);
            assert_eq!(parsed["expiries"][1], Json::Null);
            let step = next(&context, &parsed, &waiting);
            assert_eq!(step.next, ReadNext::End);
            let delta: ScanDelta<HashRow> = serde_json::from_value(delta_of(&step).clone()).unwrap();
            assert_eq!(delta.rows[0].left, Some(599_954.0));
            assert_eq!(delta.rows[1].left, None);
            assert_eq!(delta.ended, Some(ScanEnd::Whole));
        }

        #[test]
        fn sends_no_hpttl_on_redis_6_2() {
            let step = next(&old_server(), &page("0", vec![field("nickname", "Ada")]), &json!({}));
            assert_eq!(row_names(delta_of(&step)), ["nickname"]);
            assert_eq!(delta_of(&step)["rows"][0].get("left"), None);
        }

        #[test]
        fn reads_the_first_20_fields_in_the_compact_form_in_one_call() {
            let context = key_context("value.read-hash");
            let args = json!({ "form": "compact" });
            assert_eq!(sent(&context, &args), vec!["HSCAN user:7 0 COUNT 20"]);
            let step = next(&context, &page("31", many(0, 20)), &args);
            assert_eq!(step.next, ReadNext::End);
            assert_eq!(row_names(delta_of(&step)).len(), 20);
            assert_eq!(delta_of(&step)["ended"], "paused");
        }
    }
}
