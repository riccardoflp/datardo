//! Ported from `src/features/value/trim-list.ts`
//! Feature: value.trim-list — keeps a range of a list with `LTRIM` and removes the rest, after the form **Trim
//! queue:mail** and a confirmation that says how many elements are removed. A range that keeps everything, or nothing,
//! is refused.

use super::add_field::form;
use super::check::{
    Confirm, GuardCodes, Guarded, WriteInput, current_replies, guard, read_current, read_only_refusal, write_plan,
};
use super::read_list::index_of;
use super::text::{list_text, read_text};
use super::types::{ValueType, Word, key_of, name_text, reply_number, text_of, text_word, write_step};
use datardo_shared::feature::{Answers, Context, Decided, Outcome, refuse};
use datardo_shared::js::{js_number_text, math_max, math_min};
use datardo_shared::question::{Field, TextField};

/// The indexes a range keeps of a list of `count` elements, as `LTRIM` reads them; none when it keeps none.
#[must_use]
pub fn kept_range(from: f64, to: f64, count: f64) -> Option<(f64, f64)> {
    let start = math_max(if from < 0.0 { count + from } else { from }, 0.0);
    let stop = math_min(if to < 0.0 { count + to } else { to }, count - 1.0);
    if start > stop || start >= count { None } else { Some((start, stop)) }
}

/// What the form says under the range: *Keeps 100 of 1,204 elements.*
#[must_use]
pub fn keeps_text(from: f64, to: f64, count: f64) -> String {
    let kept = kept_range(from, to, count).map_or(0.0, |(start, stop)| stop - start + 1.0);
    list_text::keeps(kept, count)
}

/// A text field of the form, with what it holds at first.
pub(crate) fn text_field_with(key: &str, label: &str, default: &str) -> Field {
    Field::Text(TextField {
        key: key.to_owned(),
        label: label.to_owned(),
        default: Some(default.to_owned()),
        placeholder: None,
        secret: None,
        selection: None,
        rules: None,
    })
}

fn trim_form(key: &str) -> Outcome {
    form(
        list_text::trim_form(key),
        list_text::TRIM_BUTTON,
        vec![text_field_with("from", list_text::TRIM_FROM, "0"), text_field_with("to", list_text::TRIM_TO, "-1")],
    )
}

/// Feature: value.trim-list — `answers.from` and `answers.to`, asked by the form (`0` and `-1`). Then `TYPE`, `LLEN`,
/// the confirmation, and the plan `LTRIM <key> <from> <to>`.
///
/// # Errors
/// When the feature is not started on a key.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.trim-list/read-only")? {
        return Ok(read_only);
    }
    if !answers.contains_key("from") || !answers.contains_key("to") {
        return Ok(trim_form(&name_text(&key_of(context)?.key)));
    }
    let (Some(from), Some(to)) =
        (index_of(&text_of(answers.get("from"), "")), index_of(&text_of(answers.get("to"), "")))
    else {
        return Ok(refuse("value.trim-list/invalid", read_text::INDEX));
    };
    let codes = GuardCodes {
        read_only: "value.trim-list/read-only",
        gone: Some("value.trim-list/gone"),
        type_changed: "value.trim-list/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::List, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("LLEN"), Word::Bytes(at.key.clone())]]));
    };
    let count = reply_number(current.first()).unwrap_or(0.0);
    let Some((start, stop)) = kept_range(from, to, count) else {
        return Ok(refuse("value.trim-list/empty-range", list_text::KEEPS_NONE));
    };
    let kept = stop - start + 1.0;
    if kept >= count {
        return Ok(refuse("value.trim-list/nothing", list_text::KEEPS_ALL));
    }
    let (from, to) = (js_number_text(from), js_number_text(to));
    let step = write_step(
        &at,
        &[text_word("LTRIM"), Word::Bytes(at.key.clone()), Word::Text(from.clone()), Word::Text(to.clone())],
    );
    Ok(write_plan(WriteInput {
        name: list_text::trim_title(&name, &from, &to),
        steps: vec![step],
        done: list_text::trimmed(&name, kept),
        confirm: Some(Confirm {
            question: list_text::trim_question(&name, kept),
            detail: list_text::trim_detail(count - kept, count, start, stop),
            button: list_text::TRIM_BUTTON.to_owned(),
        }),
        at,
    }))
}

#[cfg(test)]
mod tests {
    mod value_trim_list {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, key_context_with, plan_of, question_of, read_answers, refusal_of, step_texts, utf8,
            with,
        };
        use datardo_shared::json::{Json, to_json};
        use serde_json::json;

        fn on() -> Context {
            key_context_with("value.trim-list", &KeyContext { key: Some(utf8("queue:mail")), ..KeyContext::default() })
        }

        fn of(from: &str, to: &str, count: f64) -> Answers {
            with(read_answers("list", Some(vec![json!(count)])), json!({ "from": from, "to": to }))
        }

        #[test]
        fn asks_for_the_range_0_to_1_by_default() {
            let outcome = to_json(&plan(&on(), &answers(json!({}))).unwrap());
            let defaults: Vec<&Json> =
                outcome["question"]["fields"].as_array().unwrap().iter().map(|field| &field["default"]).collect();
            assert_eq!(defaults, vec!["0", "-1"]);
        }

        #[test]
        fn asks_trim_queue_mail_to_100_elements_for_0_to_99_of_1_204() {
            let outcome = plan(&on(), &of("0", "99", 1204.0)).unwrap();
            let plan = plan_of(&outcome);
            assert_eq!(question_of(plan).as_deref(), Some("Trim queue:mail to 100 elements?"));
            assert_eq!(
                to_json(&plan.danger),
                json!({ "kind": "confirm",
                        "text": "Trim queue:mail to 100 elements?\n1,104 of 1,204 elements are removed: those before index 0 and after index 99.",
                        "button": "Trim" })
            );
            assert_eq!(step_texts(&outcome), vec!["LTRIM queue:mail 0 99"]);
        }

        #[test]
        fn keeps_100_to_1_with_ltrim_queue_mail_100_1() {
            assert_eq!(step_texts(&plan(&on(), &of("-100", "-1", 1204.0)).unwrap()), vec!["LTRIM queue:mail -100 -1"]);
        }

        #[test]
        fn refuses_a_range_that_keeps_every_element_one_that_keeps_none_and_one_that_is_not_a_number() {
            assert_eq!(
                refusal_of(&plan(&on(), &of("0", "-1", 1204.0)).unwrap()),
                json!({ "code": "value.trim-list/nothing",
                        "message": "This range keeps every element: there is nothing to trim." })
            );
            assert_eq!(
                refusal_of(&plan(&on(), &of("5000", "6000", 1204.0)).unwrap()),
                json!({ "code": "value.trim-list/empty-range",
                        "message": "This range keeps no element: the key would be deleted. Use Delete key instead." })
            );
            let invalid = plan(&on(), &answers(json!({ "from": "x", "to": "6" }))).unwrap();
            assert_eq!(refusal_of(&invalid)["code"], json!("value.trim-list/invalid"));
        }

        #[test]
        fn writes_what_the_range_keeps_under_the_form() {
            assert_eq!(keeps_text(0.0, 99.0, 1204.0), "Keeps 100 of 1,204 elements.");
        }
    }
}
