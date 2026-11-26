//! Ported from `src/features/value/add-entry.ts`
//! Feature: value.add-entry — appends an entry to a stream with `XADD … NOMKSTREAM`, which keeps a stream deleted
//! meanwhile from being created again. The ID is `*` (the server gives it) unless one is typed.

use super::add_field::text_field;
use super::check::{
    GuardCodes, Guarded, WriteInput, current_replies, guard, read_current, read_only_refusal, typed_answer, write_plan,
};
use super::format::decided_format;
use super::item_editor::editor_text;
use super::stream_groups::{map_get, map_of};
use super::text::stream_text;
use super::trim_list::text_field_with;
use super::typed_bytes::Typed;
use super::types::{
    ValueType, Word, bytes_of, fields_of, key_of, name_text, reply_text, server_is_at_least, text_of, text_word,
    write_step,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Answers, Context, Decided, Outcome, ask, refuse};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use datardo_shared::question::Question;
use serde_json::json;
use std::cmp::Ordering;

/// `<milliseconds>-*` is in `XADD` since Redis 7.0.
const PARTIAL_ID_VERSION: [f64; 2] = [7.0, 0.0];

/// The kind of an ID typed: `*`, a full or partial ID, or `<milliseconds>-*`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdKind {
    /// `*`: the server gives the ID.
    Auto,
    /// A full or partial ID: `1700000000000-0`, `1700000000000`.
    Id,
    /// `<milliseconds>-*`: the server gives the sequence.
    Sequence,
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The kind of an ID typed; none for anything else.
#[must_use]
pub fn id_kind(typed: &str) -> Option<IdKind> {
    let text = js_trim(typed);
    if text == "*" {
        return Some(IdKind::Auto);
    }
    let (time, sequence) = match text.split_once('-') {
        Some((time, sequence)) => (time, Some(sequence)),
        None => (text, None),
    };
    if !is_digits(time) {
        return None;
    }
    match sequence {
        None => Some(IdKind::Id),
        Some(sequence) if is_digits(sequence) => Some(IdKind::Id),
        Some("*") => Some(IdKind::Sequence),
        Some(_) => None,
    }
}

/// The pairs of the form: `answers.pairs` as `[{ field, value }]`, or one pair `answers.field` and `answers.value`.
fn pairs_of(answers: &Answers) -> Vec<(Option<Json>, Option<Json>)> {
    if let Some(pairs) = answers.get("pairs").and_then(Json::as_array) {
        return pairs
            .iter()
            .map(|pair| {
                let fields = fields_of(Some(pair));
                (fields.get("field").cloned(), fields.get("value").cloned())
            })
            .collect();
    }
    match answers.get("field") {
        None => vec![],
        Some(field) => vec![(
            Some(field.clone()),
            Some(answers.get("value").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| json!(""))),
        )],
    }
}

/// Bytes as the form opens them: their text in the format `value.format` gives them, hexadecimal as pairs of digits.
fn typed_json(bytes: &[u8]) -> Json {
    let format = decided_format(bytes);
    json!({ "text": editor_text(bytes, format), "format": format.as_str() })
}

/// The pairs of **Add a copy…**: `answers.copy` as `[{ field, value }]`, each as bytes or `{ hex }`.
fn copied_pairs(answers: &Answers) -> Vec<Json> {
    answers.get("copy").and_then(Json::as_array).map_or_else(Vec::new, |copy| {
        copy.iter()
            .map(|pair| {
                let fields = fields_of(Some(pair));
                json!({
                    "field": typed_json(&bytes_of(fields.get("field")).unwrap_or_default()),
                    "value": typed_json(&bytes_of(fields.get("value")).unwrap_or_default()),
                })
            })
            .collect()
    })
}

/// The form **Add an entry to events**: **ID** (`*`), and rows of **Field** and **Value**, which the window draws with
/// **Add a field** from the question's `about`, filled with the pairs of the entry copied by **Add a copy…**.
fn entry_form(key: &str, answers: &Answers) -> Outcome {
    ask(Question {
        title: stream_text::add_form(key),
        text: None,
        button: "Add".to_owned(),
        fields: vec![text_field_with("id", "ID", "*"), text_field("field", "Field"), text_field("value", "Value")],
        element: None,
        about: Some(json!({ "form": "value.add-entry", "pairs": copied_pairs(answers) })),
        key: None,
    })
}

/// Two whole numbers written in digits, compared as numbers.
fn compare_digits(one: &str, other: &str) -> Ordering {
    let one = one.trim_start_matches('0');
    let other = other.trim_start_matches('0');
    one.len().cmp(&other.len()).then_with(|| one.cmp(other))
}

/// An ID as its two numbers; a missing sequence is 0, and `*` as the sequence is none.
fn id_parts(id: &str) -> (&str, Option<&str>) {
    let mut parts = id.split('-');
    let time = parts.next().unwrap_or("0");
    let sequence = parts.next().unwrap_or("0");
    (time, if sequence == "*" { None } else { Some(sequence) })
}

/// Whether an ID typed comes after the last ID the stream gave (`last-generated-id`), as `XADD` requires.
#[must_use]
pub fn is_after_last(id: &str, last: &str) -> bool {
    let full = last.split_once('-').is_some_and(|(time, sequence)| is_digits(time) && is_digits(sequence));
    if !full {
        return true;
    }
    let (time, sequence) = id_parts(id);
    let (last_time, last_sequence) = id_parts(last);
    let times = compare_digits(time, last_time);
    match sequence {
        None => times != Ordering::Less,
        Some(sequence) => {
            times == Ordering::Greater
                || (times == Ordering::Equal
                    && compare_digits(sequence, last_sequence.unwrap_or("0")) == Ordering::Greater)
        }
    }
}

/// The words of the pairs, or the problem of the first that cannot be read; an empty name is no field.
fn pair_words(answers: &Answers) -> Decided<Result<Vec<Word>, String>> {
    let mut words = vec![];
    for (field, value) in pairs_of(answers) {
        let field = typed_answer(field.as_ref(), None)?;
        let value = typed_answer(value.as_ref(), None)?;
        let (field, value) = match (field, value) {
            (Typed::Problem(problem), _) | (_, Typed::Problem(problem)) => return Ok(Err(problem)),
            (Typed::Bytes { bytes: field, .. }, Typed::Bytes { bytes: value, .. }) => (field, value),
        };
        if field.is_empty() {
            return Ok(Err(stream_text::NO_PAIR.to_owned()));
        }
        words.push(Word::Bytes(field));
        words.push(Word::Bytes(value));
    }
    Ok(if words.is_empty() { Err(stream_text::NO_PAIR.to_owned()) } else { Ok(words) })
}

/// Feature: value.add-entry — `answers.id` and the pairs, as typed. Then `TYPE`, `XINFO STREAM <key>` for an ID typed
/// (it must come after the last one), and the plan `XADD <key> NOMKSTREAM <id> <field> <value> …`.
///
/// # Errors
/// When the feature is not started on a key, or what was typed is not `{ text, format }`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.add-entry/read-only")? {
        return Ok(read_only);
    }
    if !answers.contains_key("pairs") && !answers.contains_key("field") {
        return Ok(entry_form(&name_text(&key_of(context)?.key), answers));
    }
    let id = js_trim(&text_of(answers.get("id"), "*")).to_owned();
    let Some(kind) = id_kind(&id) else {
        return Ok(refuse("value.add-entry/invalid", stream_text::BAD_ID));
    };
    let pairs = match pair_words(answers)? {
        Err(problem) => return Ok(refuse("value.add-entry/invalid", problem)),
        Ok(pairs) => pairs,
    };
    let codes = GuardCodes {
        read_only: "value.add-entry/read-only",
        gone: Some("value.add-entry/gone"),
        type_changed: "value.add-entry/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Stream, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    if kind == IdKind::Sequence && !server_is_at_least(context, &at, &PARTIAL_ID_VERSION) {
        return Ok(refuse("value.add-entry/unsupported", stream_text::NEEDS_FULL_ID));
    }
    let current = if kind == IdKind::Auto { Some(vec![]) } else { current_replies(answers) };
    let Some(current) = current else {
        return Ok(read_current(&[vec![text_word("XINFO"), text_word("STREAM"), Word::Bytes(at.key.clone())]]));
    };
    let info = map_of(current.first());
    let last = reply_text(map_get(&info, "last-generated-id")).unwrap_or_default();
    if kind != IdKind::Auto && !is_after_last(&id, &last) {
        return Ok(refuse("value.add-entry/invalid", stream_text::id_not_greater(&last)));
    }
    let mut words =
        vec![text_word("XADD"), Word::Bytes(at.key.clone()), text_word("NOMKSTREAM"), Word::Text(id.clone())];
    words.extend(pairs);
    Ok(write_plan(WriteInput {
        name: stream_text::add_title(&name),
        steps: vec![write_step(&at, &words)],
        done: if kind == IdKind::Id { stream_text::added(&id, &name) } else { stream_text::added_new(&name) },
        confirm: None,
        at,
    }))
}

/// What the notification says once the server answered: the ID it gave; a nil reply means the stream is gone.
#[must_use]
pub fn added_text(reply: Option<&RedisReply>, key: &str) -> Option<String> {
    reply_text(reply).map(|id| stream_text::added(&id, key))
}

#[cfg(test)]
mod tests {
    mod value_add_entry {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, key_context_with, need_of, needed_commands, plan_of, raw_text, read_answers,
            refusal_of, step_texts, typed, utf8, with,
        };
        use crate::value::types::hex_of;
        use datardo_shared::json::to_json;

        fn on(version: Option<&str>) -> Context {
            key_context_with(
                "value.add-entry",
                &KeyContext { key: Some(utf8("events")), version: version.map(str::to_owned), ..KeyContext::default() },
            )
        }

        fn pairs() -> Json {
            json!([
                { "field": typed("type", "text"), "value": typed("signup", "text") },
                { "field": typed("user", "text"), "value": typed("7", "text") },
            ])
        }

        /// The reply of `XINFO STREAM events`, as RESP2 gives it: names and values in turn.
        fn info(last: &str) -> Option<Vec<Json>> {
            Some(vec![json!([raw_text("length"), 2, raw_text("last-generated-id"), raw_text(last)])])
        }

        fn given(type_: &str, current: Option<Vec<Json>>, more: Json) -> Answers {
            with(with(read_answers(type_, current), json!({ "pairs": pairs() })), more)
        }

        #[test]
        fn asks_for_the_id_by_default_and_a_pair() {
            let outcome = to_json(&plan(&on(None), &answers(json!({}))).unwrap());
            assert_eq!(outcome["question"]["fields"][0]["default"], json!("*"));
        }

        #[test]
        fn sends_type_events_then_xadd_events_nomkstream_type_signup_user_7() {
            let first = plan(&on(None), &answers(json!({ "pairs": pairs() }))).unwrap();
            assert_eq!(need_of(&first)["read"], json!("value.check"));
            assert_eq!(
                step_texts(&plan(&on(None), &given("stream", None, json!({}))).unwrap()),
                vec!["XADD events NOMKSTREAM * type signup user 7"]
            );
        }

        #[test]
        fn sends_an_id_1700000000000_5_in_the_place_of() {
            let context = on(None);
            let id = json!({ "id": "1700000000000-5" });
            assert_eq!(
                needed_commands(&plan(&context, &given("stream", None, id.clone())).unwrap(), &context),
                vec!["XINFO STREAM events"]
            );
            let outcome = plan(&context, &given("stream", info("1700000000000-4"), id)).unwrap();
            assert_eq!(step_texts(&outcome), vec!["XADD events NOMKSTREAM 1700000000000-5 type signup user 7"]);
            let after = to_json(&plan_of(&outcome).after[0]);
            assert_eq!(after["kind"], json!("notify"));
            assert_eq!(after["text"], json!("Added the entry 1700000000000-5 to events."));
        }

        #[test]
        fn refuses_an_id_that_is_not_greater_than_the_last_one() {
            let given = given("stream", info("1700000000000-4"), json!({ "id": "1700000000000-4" }));
            assert_eq!(
                refusal_of(&plan(&on(None), &given).unwrap()),
                json!({ "code": "value.add-entry/invalid",
                        "message": "The ID must be greater than the last one, 1700000000000-4." })
            );
            assert!(is_after_last("1700000000000-*", "1700000000000-4"));
            assert!(!is_after_last("1699999999999-*", "1700000000000-4"));
            assert!(is_after_last("1-1", "0-0"));
        }

        #[test]
        fn opens_the_form_of_add_a_copy_with_the_fields_of_the_entry() {
            let copy = json!([{ "field": { "hex": hex_of(&utf8("type")) }, "value": { "hex": "00ff" } }]);
            let outcome = to_json(&plan(&on(None), &answers(json!({ "copy": copy }))).unwrap());
            assert_eq!(
                outcome["question"]["about"],
                json!({ "form": "value.add-entry",
                        "pairs": [{ "field": { "text": "type", "format": "text" },
                                    "value": { "text": "00 ff", "format": "hex" } }] })
            );
        }

        #[test]
        fn refuses_a_form_without_a_pair_and_an_id_that_is_not_one() {
            let empty = answers(json!({ "pairs": [{ "field": typed("", "text"), "value": typed("x", "text") }] }));
            assert_eq!(
                refusal_of(&plan(&on(None), &empty).unwrap()),
                json!({ "code": "value.add-entry/invalid", "message": "An entry needs at least one field with a name." })
            );
            let bad = answers(json!({ "pairs": pairs(), "id": "abc" }));
            assert_eq!(
                refusal_of(&plan(&on(None), &bad).unwrap()),
                json!({ "code": "value.add-entry/invalid", "message": "Enter *, or an ID such as 1700000000000-0." })
            );
        }

        #[test]
        fn refuses_a_stream_deleted_meanwhile_and_an_id_with_as_its_sequence_before_redis_7_0() {
            let gone = plan(&on(None), &given("none", None, json!({}))).unwrap();
            assert_eq!(refusal_of(&gone)["code"], json!("value.add-entry/gone"));
            let old = plan(&on(Some("6.2.14")), &given("stream", None, json!({ "id": "1700000000000-*" }))).unwrap();
            assert_eq!(
                refusal_of(&old),
                json!({ "code": "value.add-entry/unsupported", "message": "This server needs * or a full ID." })
            );
        }

        #[test]
        fn says_which_id_the_server_gave() {
            let reply = RedisReply::Bytes(datardo_shared::json::Bytes(utf8("1700000000000-0")));
            assert_eq!(
                added_text(Some(&reply), "events").as_deref(),
                Some("Added the entry 1700000000000-0 to events.")
            );
        }
    }
}
