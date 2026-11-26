//! Ported from `src/features/value/push-element.ts`
//! Feature: value.push-element — adds an element at the tail (the default) or at the head of a list. A list deleted
//! meanwhile is refused by the check before the push, so the key is not created again.

use super::add_field::{form, format_field, text_field};
use super::check::{GuardCodes, Guarded, WriteInput, guard, read_only_refusal, typed_answer, typed_in, write_plan};
use super::text::list_text;
use super::typed_bytes::Typed;
use super::types::{ValueType, Word, key_of, name_text, text_word, write_step};
use datardo_shared::feature::{Answers, Context, Decided, Outcome, refuse};
use datardo_shared::question::{Choice, Field, PickOne};

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

/// The form **Push to queue:mail**: **Element** with **Element as**, and **At**: **The tail** or **The head**.
fn push_form(key: &str) -> Outcome {
    form(
        list_text::push_form(key),
        "Push",
        vec![
            text_field("element", "Element"),
            format_field("elementFormat", list_text::ELEMENT_AS),
            Field::PickOne(PickOne {
                key: "end".to_owned(),
                label: "At".to_owned(),
                choices: vec![choice("tail", "The tail"), choice("head", "The head")],
                default: Some("tail".to_owned()),
            }),
        ],
    )
}

/// Feature: value.push-element — `answers.element` as typed and `answers.end` (`tail` or `head`). Then `TYPE`, and the
/// plan `RPUSH <key> <element>` or `LPUSH <key> <element>`.
///
/// # Errors
/// When the feature is not started on a key, or what was typed is not `{ text, format }`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.push-element/read-only")? {
        return Ok(read_only);
    }
    if !answers.contains_key("element") {
        return Ok(push_form(&name_text(&key_of(context)?.key)));
    }
    let element = match typed_answer(typed_in(answers, "element", "elementFormat").as_ref(), None)? {
        Typed::Problem(problem) => return Ok(refuse("value.push-element/invalid", problem)),
        Typed::Bytes { bytes, .. } => bytes,
    };
    let codes = GuardCodes {
        read_only: "value.push-element/read-only",
        gone: Some("value.push-element/gone"),
        type_changed: "value.push-element/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::List, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let end = if answers.get("end").and_then(|end| end.as_str()) == Some("head") { "head" } else { "tail" };
    let command = if end == "head" { "LPUSH" } else { "RPUSH" };
    let step = write_step(&at, &[text_word(command), Word::Bytes(at.key.clone()), Word::Bytes(element)]);
    Ok(write_plan(WriteInput {
        name: list_text::push_title(&name),
        steps: vec![step],
        done: list_text::pushed(end, &name),
        confirm: None,
        at,
    }))
}

#[cfg(test)]
mod tests {
    mod value_push_element {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, key_context_with, need_of, read_answers, refusal_of, step_texts, typed, utf8, with,
        };
        use datardo_shared::json::{Json, to_json};
        use serde_json::json;

        fn on() -> Context {
            key_context_with(
                "value.push-element",
                &KeyContext { key: Some(utf8("queue:mail")), ..KeyContext::default() },
            )
        }

        fn listed(more: Json) -> Answers {
            with(read_answers("list", None), more)
        }

        #[test]
        fn asks_for_the_element_its_format_and_the_end_the_tail_by_default() {
            let outcome = to_json(&plan(&on(), &answers(json!({}))).unwrap());
            let fields = outcome["question"]["fields"].as_array().unwrap();
            let keys: Vec<&Json> = fields.iter().map(|field| &field["key"]).collect();
            assert_eq!(keys, vec!["element", "elementFormat", "end"]);
            assert_eq!(fields[2]["default"], json!("tail"));
        }

        #[test]
        fn takes_an_element_typed_as_a_string_with_the_format_chosen() {
            let outcome = plan(&on(), &listed(json!({ "element": "00 ff", "elementFormat": "hex" }))).unwrap();
            assert_eq!(step_texts(&outcome), vec![r#"RPUSH queue:mail "\x00\xff""#]);
        }

        #[test]
        fn sends_type_queue_mail_then_rpush_queue_mail_welcome() {
            let first = plan(&on(), &answers(json!({ "element": typed("welcome", "text") }))).unwrap();
            assert_eq!(need_of(&first)["read"], json!("value.check"));
            let outcome = plan(&on(), &listed(json!({ "element": typed("welcome", "text"), "end": "tail" }))).unwrap();
            assert_eq!(step_texts(&outcome), vec!["RPUSH queue:mail welcome"]);
        }

        #[test]
        fn sends_lpush_queue_mail_welcome_with_the_head() {
            let outcome = plan(&on(), &listed(json!({ "element": typed("welcome", "text"), "end": "head" }))).unwrap();
            assert_eq!(step_texts(&outcome), vec!["LPUSH queue:mail welcome"]);
        }

        #[test]
        fn sends_an_element_typed_in_hex_as_00_ff_as_rpush_queue_mail_x00_xff() {
            let outcome = plan(&on(), &listed(json!({ "element": typed("00 ff", "hex") }))).unwrap();
            assert_eq!(step_texts(&outcome), vec![r#"RPUSH queue:mail "\x00\xff""#]);
        }

        #[test]
        fn pushes_nothing_on_a_list_deleted_meanwhile() {
            let given = with(read_answers("none", None), json!({ "element": typed("welcome", "text") }));
            assert_eq!(
                refusal_of(&plan(&on(), &given).unwrap()),
                json!({ "code": "value.push-element/gone",
                        "message": "The key queue:mail no longer exists: it was deleted or it expired." })
            );
        }
    }
}
