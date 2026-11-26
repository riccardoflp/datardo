//! Ported from `src/features/value/remove-elements.ts`
//! Feature: value.remove-elements — removes the element at one index of a list, or at the selected indexes, and no
//! other, also when the list holds equal elements. Redis removes from a list by value (`LREM`), not by index: so each
//! element is first replaced, at its index, by a marker no list holds, and `LREM` then removes the marker, inside
//! `MULTI` and `EXEC` so that no other client ever sees it.

use super::check::{Confirm, GuardCodes, Guarded, WriteInput, current_replies, guard, read_current, write_plan};
use super::edit_element::index_answer;
use super::format::{Form, shown};
use super::text::{check_text, counted, list_text, removal_text};
use super::types::{
    KeyAt, ValueType, Word, bytes_of, fields_of, hex_of, is_same_bytes, reply_bytes, reply_number, text_word, utf8,
    write_step,
};
use datardo_shared::feature::{Answers, Context, Decided, Outcome, refuse};
use datardo_shared::js::js_number_text;
use datardo_shared::json::Json;

/// What every marker starts with.
pub const MARKER_PREFIX: &str = "__datardo_removed__:";

/// An element to remove: its index and its bytes as shown.
#[derive(Clone, PartialEq, Debug)]
pub struct ShownElement {
    /// Its index.
    pub index: f64,
    /// Its bytes as shown.
    pub element: Vec<u8>,
}

/// The elements of an answer: `[{ index, element }]`, the element as bytes or `{ hex }`.
///
/// # Errors
/// When an index is not a whole number.
pub fn elements_of(value: Option<&Json>) -> Decided<Vec<ShownElement>> {
    let Some(each) = value.and_then(Json::as_array) else {
        return Ok(vec![]);
    };
    each.iter()
        .map(|one| {
            let fields = fields_of(Some(one));
            Ok(ShownElement {
                index: index_answer(fields.get("index"))?,
                element: bytes_of(fields.get("element")).unwrap_or_default(),
            })
        })
        .collect()
}

/// 32 hexadecimal digits from a text, by FNV-1a with four seeds: a stand-in when the runner drew none.
fn digits_of(text: &str) -> String {
    [0x811c_9dc5_u32, 0x0100_0193, 0x9e37_79b9, 0x85eb_ca6b]
        .iter()
        .map(|seed| {
            let hash = utf8(text).iter().fold(*seed, |hash, byte| (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193));
            format!("{hash:08x}")
        })
        .collect()
}

/// Whether a text is 32 lowercase hexadecimal digits.
fn is_drawn(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The marker of this plan: `__datardo_removed__:` and the 32 hexadecimal digits the runner drew (`answers.marker`).
#[must_use]
pub fn marker_of(answers: &Answers, context: &Context, at: &KeyAt) -> String {
    let digits = match answers.get("marker").and_then(Json::as_str) {
        Some(drawn) if is_drawn(drawn) => drawn.to_owned(),
        _ => digits_of(&format!("{}:{}", js_number_text(context.now), hex_of(&at.key))),
    };
    format!("{MARKER_PREFIX}{digits}")
}

/// The confirmation's detail: the element in its compact form for one, and the note when they are all the elements.
fn detail_of(elements: &[ShownElement], all: bool, name: &str) -> String {
    let mut lines = vec![];
    if let [first] = elements {
        lines.push(shown(&first.element, None, Form::Compact).text);
    }
    if all {
        lines.push(check_text::all_items(name, "elements"));
    }
    lines.join("\n")
}

/// Feature: value.remove-elements — `answers.elements` are the rows, `{ index, element }`. Then `TYPE`, `LINDEX` of each
/// index and `LLEN`, and the plan `MULTI`, `LSET <key> <index> <marker>` for each, `LREM <key> <n> <marker>`, `EXEC`.
///
/// # Errors
/// When the feature is not started on a key, or an index is not a whole number.
#[allow(clippy::cast_precision_loss)]
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let codes = GuardCodes {
        read_only: "value.remove-elements/read-only",
        gone: Some("value.remove-elements/gone"),
        type_changed: "value.remove-elements/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::List, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let elements = elements_of(answers.get("elements"))?;
    let key = || Word::Bytes(at.key.clone());
    let Some(current) = current_replies(answers) else {
        let mut reads: Vec<Vec<Word>> = elements
            .iter()
            .map(|each| vec![text_word("LINDEX"), key(), Word::Text(js_number_text(each.index))])
            .collect();
        reads.push(vec![text_word("LLEN"), key()]);
        return Ok(read_current(&reads));
    };
    let moved = elements
        .iter()
        .enumerate()
        .find(|(place, each)| reply_bytes(current.get(*place)).is_none_or(|now| !is_same_bytes(&now, &each.element)));
    if let Some((_, moved)) = moved {
        return Ok(refuse("value.remove-elements/changed", list_text::changed(moved.index, &name)));
    }
    let asked = elements.len() as f64;
    let count = reply_number(current.get(elements.len())).unwrap_or(0.0);
    let all = asked >= count;
    let marker = marker_of(answers, context, &at);
    let single = match elements.as_slice() {
        [first] => Some(first.index),
        _ => None,
    };
    let many = counted(asked, "element", "elements");
    let mut steps = vec![write_step(&at, &[text_word("MULTI")])];
    steps.extend(elements.iter().map(|each| {
        write_step(&at, &[text_word("LSET"), key(), Word::Text(js_number_text(each.index)), Word::Text(marker.clone())])
    }));
    steps.push(write_step(
        &at,
        &[text_word("LREM"), key(), Word::Text(js_number_text(asked)), Word::Text(marker.clone())],
    ));
    steps.push(write_step(&at, &[text_word("EXEC")]));
    let done = if all {
        check_text::none_left(&name, "elements")
    } else {
        match single {
            Some(index) => list_text::removed_one(index, &name),
            None => removal_text::removed_many(&many, &name),
        }
    };
    Ok(write_plan(WriteInput {
        name: match single {
            Some(index) => list_text::title_one(index, &name),
            None => removal_text::title_many(&many, &name),
        },
        steps,
        done,
        confirm: Some(Confirm {
            question: match single {
                Some(index) => list_text::remove_one(index, &name),
                None => removal_text::remove_many(&many, &name),
            },
            detail: detail_of(&elements, all, &name),
            button: removal_text::REMOVE_BUTTON.to_owned(),
        }),
        at: at.clone(),
    }))
}

#[cfg(test)]
mod tests {
    mod value_remove_elements {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, hex, key_context_with, needed_commands, plan_of, question_of, raw_text, read_answers,
            refusal_of, step_texts, utf8, with,
        };
        use crate::value::types::key_of;
        use datardo_shared::feature::Danger;
        use serde_json::json;

        const MARKER: &str = "0123456789abcdef0123456789abcdef";

        fn on() -> Context {
            key_context_with(
                "value.remove-elements",
                &KeyContext { key: Some(utf8("queue:mail")), ..KeyContext::default() },
            )
        }

        fn given(elements: Json, current: Option<Vec<Json>>) -> Answers {
            with(read_answers("list", current), json!({ "elements": elements, "marker": MARKER }))
        }

        #[test]
        fn removes_the_row_at_index_2_with_multi_lset_lrem_and_exec() {
            let context = on();
            let elements = json!([{ "index": 2, "element": hex("a") }]);
            assert_eq!(
                needed_commands(&plan(&context, &given(elements.clone(), None)).unwrap(), &context),
                vec!["LINDEX queue:mail 2", "LLEN queue:mail"]
            );
            let outcome = plan(&context, &given(elements, Some(vec![raw_text("a"), json!(4)]))).unwrap();
            assert_eq!(
                step_texts(&outcome),
                vec![
                    "MULTI".to_owned(),
                    format!("LSET queue:mail 2 __datardo_removed__:{MARKER}"),
                    format!("LREM queue:mail 1 __datardo_removed__:{MARKER}"),
                    "EXEC".to_owned(),
                ]
            );
            assert_eq!(
                question_of(plan_of(&outcome)).as_deref(),
                Some("Remove the element at index 2 from queue:mail?")
            );
        }

        #[test]
        fn removes_the_rows_at_indexes_0_and_2_with_the_same_marker() {
            let elements = json!([{ "index": 0, "element": hex("a") }, { "index": 2, "element": hex("a") }]);
            let outcome = plan(&on(), &given(elements, Some(vec![raw_text("a"), raw_text("a"), json!(4)]))).unwrap();
            assert_eq!(
                step_texts(&outcome),
                vec![
                    "MULTI".to_owned(),
                    format!("LSET queue:mail 0 __datardo_removed__:{MARKER}"),
                    format!("LSET queue:mail 2 __datardo_removed__:{MARKER}"),
                    format!("LREM queue:mail 2 __datardo_removed__:{MARKER}"),
                    "EXEC".to_owned(),
                ]
            );
        }

        #[test]
        fn draws_a_marker_that_starts_with_datardo_removed_and_differs_from_one_plan_to_the_next() {
            let context = on();
            let at = key_of(&context).unwrap();
            let first = marker_of(&answers(json!({})), &context, &at);
            let mut later = context.clone();
            later.now += 1.0;
            let second = marker_of(&answers(json!({})), &later, &at);
            assert!(first.starts_with("__datardo_removed__:"));
            assert_ne!(first, second);
        }

        #[test]
        fn sends_nothing_after_the_lindex_when_the_element_is_no_longer_the_one_shown() {
            let elements = json!([{ "index": 2, "element": hex("a") }]);
            let outcome = plan(&on(), &given(elements, Some(vec![raw_text("b"), json!(4)]))).unwrap();
            assert_eq!(refusal_of(&outcome)["code"], json!("value.remove-elements/changed"));
        }

        #[test]
        fn says_the_key_is_deleted_with_the_only_element() {
            let elements = json!([{ "index": 0, "element": hex("a") }]);
            let outcome = plan(&on(), &given(elements, Some(vec![raw_text("a"), json!(1)]))).unwrap();
            let Danger::Confirm { text, .. } = &plan_of(&outcome).danger else { panic!("a confirmation") };
            assert!(text.contains("They are all the elements of queue:mail: the key is deleted with them."));
        }
    }
}
