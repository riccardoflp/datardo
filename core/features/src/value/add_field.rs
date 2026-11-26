//! Ported from `src/features/value/add-field.ts`
//! Feature: value.add-field — adds a field with its value to a hash, never over a field that is there: `HEXISTS` is
//! read first, and a field that exists is refused under **Field** with the form still open.

use super::check::{
    GuardCodes, Guarded, WriteInput, current_replies, format_choices, guard, read_current, read_only_refusal,
    typed_answer, typed_in, write_plan,
};
use super::text::hash_text;
use super::typed_bytes::Typed;
use super::types::{ValueType, Word, key_of, name_text, reply_number, text_word, write_step};
use datardo_shared::feature::{Answers, Context, Decided, Outcome, ask, refuse};
use datardo_shared::question::{Field, PickOne, Question, TextField};

/// A text field of a form.
pub(crate) fn text_field(key: &str, label: &str) -> Field {
    Field::Text(TextField {
        key: key.to_owned(),
        label: label.to_owned(),
        default: None,
        placeholder: None,
        secret: None,
        selection: None,
        rules: None,
    })
}

/// The choice of the format a text of a form is typed in, **Text** at first.
pub(crate) fn format_field(key: &str, label: &str) -> Field {
    Field::PickOne(PickOne {
        key: key.to_owned(),
        label: label.to_owned(),
        choices: format_choices(),
        default: Some("text".to_owned()),
    })
}

/// A form of the area: its title, its button and its fields.
pub(crate) fn form(title: String, button: &str, fields: Vec<Field>) -> Outcome {
    ask(Question { title, text: None, button: button.to_owned(), fields, element: None, about: None, key: None })
}

/// The form **Add a field to user:7**: **Field** and **Value**, each typed as text, JSON or hexadecimal, as chosen in
/// **Field as** and **Value as** (**Text** at first).
fn add_form(key: &str) -> Outcome {
    form(
        hash_text::add_field_form(key),
        "Add",
        vec![
            text_field("field", "Field"),
            format_field("fieldFormat", hash_text::FIELD_AS),
            text_field("value", "Value"),
            format_field("valueFormat", hash_text::VALUE_AS),
        ],
    )
}

/// Feature: value.add-field — `answers.field` and `answers.value` as typed (`{ text, format }`); then `TYPE`,
/// `HEXISTS <key> <field>`, and the plan `HSET <key> <field> <value>`.
///
/// # Errors
/// When the feature is not started on a key, or what was typed is not `{ text, format }`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.add-field/read-only")? {
        return Ok(read_only);
    }
    if !answers.contains_key("field") || !answers.contains_key("value") {
        return Ok(add_form(&name_text(&key_of(context)?.key)));
    }
    let field = match typed_answer(typed_in(answers, "field", "fieldFormat").as_ref(), None)? {
        Typed::Problem(problem) => return Ok(refuse("value.add-field/invalid", problem)),
        Typed::Bytes { bytes, .. } => bytes,
    };
    let value = match typed_answer(typed_in(answers, "value", "valueFormat").as_ref(), None)? {
        Typed::Problem(problem) => return Ok(refuse("value.add-field/invalid", problem)),
        Typed::Bytes { bytes, .. } => bytes,
    };
    let codes = GuardCodes {
        read_only: "value.add-field/read-only",
        gone: Some("value.add-field/gone"),
        type_changed: "value.add-field/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Hash, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("HEXISTS"), Word::Bytes(at.key.clone()), Word::Bytes(field)]]));
    };
    let field_name = name_text(&field);
    if reply_number(current.first()) == Some(1.0) {
        return Ok(refuse("value.add-field/exists", hash_text::field_exists(&name, &field_name)));
    }
    let step =
        write_step(&at, &[text_word("HSET"), Word::Bytes(at.key.clone()), Word::Bytes(field), Word::Bytes(value)]);
    Ok(write_plan(WriteInput {
        name: hash_text::add_field_title(&field_name, &name),
        steps: vec![step],
        done: hash_text::added_field(&field_name, &name),
        confirm: None,
        at,
    }))
}

#[cfg(test)]
mod tests {
    mod value_check {
        use super::super::*;
        use crate::value::testing::{answers, hex, key_context, need_of, read_answers, refusal_of, typed, with};
        use serde_json::json;

        #[test]
        fn every_write_sends_type_key_before_its_first_step() {
            let context = key_context("value.add-field");
            let given = answers(json!({ "field": typed("nickname", "text"), "value": typed("Ada", "text") }));
            let outcome = plan(&context, &given).unwrap();
            assert_eq!(need_of(&outcome), json!({ "key": "check", "read": "value.check", "args": null }));
        }

        #[test]
        fn refuses_a_save_on_a_key_that_expired() {
            let context = key_context("value.edit-field");
            let given = with(
                read_answers("none", None),
                json!({ "field": hex("visits"), "loaded": hex("12"), "value": typed("14", "text") }),
            );
            assert_eq!(
                refusal_of(&crate::value::edit_field::plan(&context, &given).unwrap()),
                json!({ "code": "value.edit-field/gone",
                        "message": "The key user:7 no longer exists: it was deleted or it expired." })
            );
        }

        #[test]
        fn refuses_adding_a_field_to_a_hash_another_client_replaced_with_a_list() {
            let context = key_context("value.add-field");
            let given = with(
                read_answers("list", None),
                json!({ "field": typed("nickname", "text"), "value": typed("Ada", "text") }),
            );
            assert_eq!(
                refusal_of(&plan(&context, &given).unwrap()),
                json!({ "code": "value.add-field/type-changed",
                        "message": "user:7 is now a list: it was a hash when this tab read it. Refresh to see it." })
            );
        }
    }

    mod value_add_field {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, key_context, key_context_with, needed_commands, plan_of, read_answers, refusal_of,
            step_texts, typed, with,
        };
        use datardo_shared::json::{Json, to_json};
        use serde_json::json;

        fn given(value: &str, current: Option<Vec<Json>>) -> Answers {
            with(
                read_answers("hash", current),
                json!({ "field": typed("nickname", "text"), "value": typed(value, "text") }),
            )
        }

        #[test]
        fn asks_for_the_field_and_the_value() {
            let outcome = plan(&key_context("value.add-field"), &answers(json!({}))).unwrap();
            assert!(matches!(outcome, Outcome::Ask { .. }));
        }

        #[test]
        fn sends_type_hexists_user_7_nickname_then_hset_user_7_nickname_ada() {
            let context = key_context("value.add-field");
            assert_eq!(
                needed_commands(&plan(&context, &given("Ada", None)).unwrap(), &context),
                vec!["HEXISTS user:7 nickname"]
            );
            let outcome = plan(&context, &given("Ada", Some(vec![json!(0)]))).unwrap();
            assert_eq!(step_texts(&outcome), vec!["HSET user:7 nickname Ada"]);
            assert_eq!(
                to_json(&plan_of(&outcome).after[0]),
                json!({ "kind": "notify", "level": "success", "text": "Added the field nickname to user:7." })
            );
        }

        #[test]
        fn sends_a_value_with_a_space_in_quotes() {
            let outcome = plan(&key_context("value.add-field"), &given("Ada Lovelace", Some(vec![json!(0)]))).unwrap();
            assert_eq!(step_texts(&outcome), vec![r#"HSET user:7 nickname "Ada Lovelace""#]);
        }

        #[test]
        fn refuses_a_field_that_exists() {
            let outcome = plan(&key_context("value.add-field"), &given("Ada", Some(vec![json!(1)]))).unwrap();
            assert_eq!(
                refusal_of(&outcome),
                json!({ "code": "value.add-field/exists",
                        "message": "user:7 already has a field named nickname: edit its value instead." })
            );
        }

        #[test]
        fn refuses_on_a_read_only_connection() {
            let context = key_context_with("value.add-field", &KeyContext { read_only: true, ..KeyContext::default() });
            assert_eq!(
                refusal_of(&plan(&context, &answers(json!({}))).unwrap()),
                json!({ "code": "value.add-field/read-only", "message": "The connection Cache local is read-only." })
            );
        }

        #[test]
        fn asks_for_the_field_and_the_value_each_with_text_json_and_hex() {
            let outcome = to_json(&plan(&key_context("value.add-field"), &answers(json!({}))).unwrap());
            let labels: Vec<&Json> =
                outcome["question"]["fields"].as_array().unwrap().iter().map(|field| &field["label"]).collect();
            assert_eq!(labels, vec!["Field", "Field as", "Value", "Value as"]);
        }

        #[test]
        fn sends_a_field_typed_in_hex_as_its_bytes() {
            let given = with(
                read_answers("hash", Some(vec![json!(0)])),
                json!({ "field": "00 ff", "fieldFormat": "hex", "value": "Ada", "valueFormat": "text" }),
            );
            let outcome = plan(&key_context("value.add-field"), &given).unwrap();
            assert_eq!(step_texts(&outcome), vec![r#"HSET user:7 "\x00\xff" Ada"#]);
            assert_eq!(plan_of(&outcome).title, r"Add field \x00\xff to user:7");
        }
    }
}
