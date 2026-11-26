//! Ported from `src/features/value/edit-element.ts`
//! Feature: value.edit-element — changes the element at one index of a list with `LSET`. The element at that index is
//! read first: an index names a place, not an element, so when another element is there now nothing is written.

use super::check::{
    GuardCodes, Guarded, WriteInput, current_replies, guard, nothing_to_write, read_current, read_only_refusal,
    typed_answer, write_plan,
};
use super::text::list_text;
use super::typed_bytes::Typed;
use super::types::{ValueType, Word, bytes_of, is_same_bytes, key_of, name_text, reply_bytes, text_word, write_step};
use datardo_shared::feature::{Answers, Context, Decided, Failure, Outcome, refuse};
use datardo_shared::js::{is_integer, js_number_text};
use datardo_shared::json::Json;

/// The index of an answer: a whole number.
///
/// # Errors
/// When the answer is not a whole number.
pub fn index_answer(value: Option<&Json>) -> Decided<f64> {
    match value.and_then(Json::as_f64) {
        Some(index) if is_integer(index) => Ok(index),
        _ => Err(Failure::new("The window sends the index of an element as a whole number.".to_owned())),
    }
}

/// Feature: value.edit-element — `answers.index`, `answers.loaded` (the element shown, as bytes) and `answers.value`
/// (what the editor holds). Then `TYPE`, `LINDEX <key> <index>`, and the plan `LSET <key> <index> <element>`.
///
/// # Errors
/// When the feature is not started on a key, the index is not a whole number, or what was typed is not
/// `{ text, format }`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.edit-element/read-only")? {
        return Ok(read_only);
    }
    let index = index_answer(answers.get("index"))?;
    let loaded = bytes_of(answers.get("loaded")).unwrap_or_default();
    let typed = match typed_answer(answers.get("value"), Some(&loaded))? {
        Typed::Problem(problem) => return Ok(refuse("value.edit-element/invalid", problem)),
        Typed::Bytes { bytes, .. } => bytes,
    };
    if is_same_bytes(&typed, &loaded) {
        return Ok(nothing_to_write(&list_text::edit_title(index, &name_text(&key_of(context)?.key))));
    }
    let codes = GuardCodes {
        read_only: "value.edit-element/read-only",
        gone: Some("value.edit-element/gone"),
        type_changed: "value.edit-element/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::List, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        let read = vec![text_word("LINDEX"), Word::Bytes(at.key.clone()), Word::Text(js_number_text(index))];
        return Ok(read_current(&[read]));
    };
    if reply_bytes(current.first()).is_none_or(|now| !is_same_bytes(&now, &loaded)) {
        return Ok(refuse("value.edit-element/changed", list_text::changed(index, &name)));
    }
    let step = write_step(
        &at,
        &[text_word("LSET"), Word::Bytes(at.key.clone()), Word::Text(js_number_text(index)), Word::Bytes(typed)],
    );
    Ok(write_plan(WriteInput {
        name: list_text::edit_title(index, &name),
        steps: vec![step],
        done: list_text::saved(index, &name),
        confirm: None,
        at,
    }))
}

#[cfg(test)]
mod tests {
    mod value_edit_element {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, hex, key_context_with, needed_commands, raw_text, read_answers, refusal_of, step_texts, typed,
            utf8, with,
        };
        use serde_json::json;

        fn on() -> Context {
            key_context_with(
                "value.edit-element",
                &KeyContext { key: Some(utf8("queue:mail")), ..KeyContext::default() },
            )
        }

        fn given(current: Option<Vec<Json>>) -> Answers {
            with(
                read_answers("list", current),
                json!({ "index": 3, "loaded": hex("hello"), "value": typed("welcome", "text") }),
            )
        }

        #[test]
        fn sends_type_lindex_queue_mail_3_then_lset_queue_mail_3_welcome() {
            let context = on();
            assert_eq!(needed_commands(&plan(&context, &given(None)).unwrap(), &context), vec!["LINDEX queue:mail 3"]);
            assert_eq!(
                step_texts(&plan(&context, &given(Some(vec![raw_text("hello")]))).unwrap()),
                vec!["LSET queue:mail 3 welcome"]
            );
        }

        #[test]
        fn refuses_when_index_3_holds_another_element_or_the_list_became_shorter() {
            let changed = json!({
                "code": "value.edit-element/changed",
                "message": "The element at index 3 of queue:mail is no longer the one shown: the list changed. Refresh and retry.",
            });
            assert_eq!(refusal_of(&plan(&on(), &given(Some(vec![raw_text("other")]))).unwrap()), changed);
            assert_eq!(refusal_of(&plan(&on(), &given(Some(vec![Json::Null]))).unwrap()), changed);
        }
    }
}
