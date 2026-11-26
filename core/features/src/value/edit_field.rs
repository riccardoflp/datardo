//! Ported from `src/features/value/edit-field.ts`
//! Feature: value.edit-field — changes the value of one field of a hash, from its cell. The value in the database is
//! read first: when it is no longer the one shown, the confirmation asks to overwrite it. A field with an expiry of its
//! own, which `HSET` would remove, gets it back in the same transaction.

use super::check::{
    Confirm, GuardCodes, Guarded, WriteInput, current_replies, guard, nothing_to_write, read_current,
    read_only_refusal, typed_answer, write_plan,
};
use super::format::{Form, shown};
use super::text::hash_text;
use super::typed_bytes::Typed;
use super::types::{
    FIELD_EXPIRY_VERSION, KeyAt, ValueType, Word, bytes_of, is_same_bytes, key_of, name_text, reply_bytes, reply_items,
    reply_number, server_is_at_least, text_word, write_step,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Answers, Context, Decided, EngineStep, Outcome, refuse};
use datardo_shared::js::js_number_text;
use datardo_shared::json::Json;

/// The milliseconds a field has left from a reply of `HPTTL … FIELDS 1 <field>`; none when it has no expiry.
#[must_use]
pub fn field_expiry(reply: Option<&RedisReply>) -> Option<f64> {
    reply_number(reply_items(reply).first()).filter(|left| *left >= 0.0)
}

/// The reads of the field before it is written: `HGET`, and `HPTTL` on Redis 7.4 or later.
#[must_use]
pub fn field_reads(context: &Context, at: &KeyAt, field: &[u8]) -> Vec<Vec<Word>> {
    let value = vec![text_word("HGET"), Word::Bytes(at.key.clone()), Word::Bytes(field.to_vec())];
    if server_is_at_least(context, at, &FIELD_EXPIRY_VERSION) {
        let expiry = vec![
            text_word("HPTTL"),
            Word::Bytes(at.key.clone()),
            text_word("FIELDS"),
            text_word("1"),
            Word::Bytes(field.to_vec()),
        ];
        vec![value, expiry]
    } else {
        vec![value]
    }
}

/// `HPEXPIRE <key> <ms> FIELDS 1 <field>`: the expiry a field gets back.
pub(crate) fn expire_step(at: &KeyAt, field: &[u8], expiry: f64) -> EngineStep {
    write_step(
        at,
        &[
            text_word("HPEXPIRE"),
            Word::Bytes(at.key.clone()),
            Word::Text(js_number_text(expiry)),
            text_word("FIELDS"),
            text_word("1"),
            Word::Bytes(field.to_vec()),
        ],
    )
}

/// `HSET`, or, for a field that expires, `MULTI`, `HSET`, `HPEXPIRE <key> <ms> FIELDS 1 <field>`, `EXEC`.
fn set_steps(at: &KeyAt, field: &[u8], value: Vec<u8>, expiry: Option<f64>) -> Vec<EngineStep> {
    let set = write_step(
        at,
        &[text_word("HSET"), Word::Bytes(at.key.clone()), Word::Bytes(field.to_vec()), Word::Bytes(value)],
    );
    match expiry {
        None => vec![set],
        Some(expiry) => vec![
            write_step(at, &[text_word("MULTI")]),
            set,
            expire_step(at, field, expiry),
            write_step(at, &[text_word("EXEC")]),
        ],
    }
}

/// Feature: value.edit-field — `answers.field` is the field's name and `answers.loaded` the value shown, as bytes;
/// `answers.value` what the editor holds. Then `TYPE`, `HGET` (and `HPTTL`), and the plan `HSET <key> <field> <value>`.
///
/// # Errors
/// When the feature is not started on a key, or what was typed is not `{ text, format }`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.edit-field/read-only")? {
        return Ok(read_only);
    }
    let field = bytes_of(answers.get("field")).unwrap_or_default();
    let loaded = bytes_of(answers.get("loaded"));
    let typed = match typed_answer(answers.get("value"), loaded.as_deref())? {
        Typed::Problem(problem) => return Ok(refuse("value.edit-field/invalid", problem)),
        Typed::Bytes { bytes, .. } => bytes,
    };
    let field_name = name_text(&field);
    if loaded.as_deref().is_some_and(|loaded| is_same_bytes(&typed, loaded)) {
        return Ok(nothing_to_write(&hash_text::edit_field_title(&field_name, &name_text(&key_of(context)?.key))));
    }
    let codes = GuardCodes {
        read_only: "value.edit-field/read-only",
        gone: Some("value.edit-field/gone"),
        type_changed: "value.edit-field/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Hash, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&field_reads(context, &at, &field)));
    };
    if answers.get("overwrite") == Some(&Json::Bool(false)) {
        return Ok(refuse("value.edit-field/changed", hash_text::NOT_SAVED));
    }
    let question = match reply_bytes(current.first()) {
        None => Some(hash_text::field_removed(&field_name, &name)),
        Some(now) if loaded.as_deref().is_some_and(|loaded| !is_same_bytes(&now, loaded)) => {
            Some(hash_text::field_changed(&field_name, &name, &shown(&now, None, Form::Compact).text))
        }
        Some(_) => None,
    };
    Ok(write_plan(WriteInput {
        name: hash_text::edit_field_title(&field_name, &name),
        steps: set_steps(&at, &field, typed, field_expiry(current.get(1))),
        done: hash_text::saved_field(&field_name, &name),
        confirm: question.map(|question| Confirm {
            question,
            detail: String::new(),
            button: hash_text::OVERWRITE.to_owned(),
        }),
        at,
    }))
}

#[cfg(test)]
mod tests {
    mod value_edit_field {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, hex, key_context, key_context_with, needed_commands, plan_of, raw_text, read_answers,
            step_texts, typed, with,
        };
        use datardo_shared::feature::Danger;
        use serde_json::json;

        fn given(current: Option<Vec<Json>>) -> Answers {
            with(
                read_answers("hash", current),
                json!({ "field": hex("visits"), "loaded": hex("12"), "value": typed("14", "text") }),
            )
        }

        #[test]
        fn sends_type_hget_user_7_visits_then_hset_user_7_visits_14() {
            let context = key_context_with(
                "value.edit-field",
                &KeyContext { version: Some("6.2.14".to_owned()), ..KeyContext::default() },
            );
            assert_eq!(needed_commands(&plan(&context, &given(None)).unwrap(), &context), vec!["HGET user:7 visits"]);
            assert_eq!(
                step_texts(&plan(&context, &given(Some(vec![raw_text("12")]))).unwrap()),
                vec!["HSET user:7 visits 14"]
            );
        }

        #[test]
        fn asks_overwrite_when_another_client_set_visits_to_13_meanwhile() {
            let context = key_context("value.edit-field");
            let outcome = plan(&context, &given(Some(vec![raw_text("13"), json!([-1])]))).unwrap();
            let plan = plan_of(&outcome);
            assert_eq!(plan.title, "Edit field visits of user:7");
            let Danger::Confirm { text, .. } = &plan.danger else { panic!("a confirmation") };
            assert_eq!(text, "visits of user:7 was changed to 13 in the database after it was loaded. Overwrite it?");
        }

        #[test]
        fn writes_nothing_for_a_value_saved_without_a_change() {
            let given = answers(json!({ "field": hex("visits"), "loaded": hex("12"), "value": typed("12", "text") }));
            assert!(plan_of(&plan(&key_context("value.edit-field"), &given).unwrap()).steps.is_empty());
        }

        #[test]
        fn keeps_the_expiry_of_a_field_on_redis_7_4_with_multi_hset_hpexpire_exec() {
            let context = key_context("value.edit-field");
            assert_eq!(
                needed_commands(&plan(&context, &given(None)).unwrap(), &context),
                vec!["HGET user:7 visits", "HPTTL user:7 FIELDS 1 visits"]
            );
            let outcome = plan(&context, &given(Some(vec![raw_text("12"), json!([86_400_000])]))).unwrap();
            assert_eq!(
                step_texts(&outcome),
                vec!["MULTI", "HSET user:7 visits 14", "HPEXPIRE user:7 86400000 FIELDS 1 visits", "EXEC"]
            );
        }
    }
}
