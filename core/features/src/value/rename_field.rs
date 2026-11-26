//! Ported from `src/features/value/rename-field.ts`
//! Feature: value.rename-field — gives a field of a hash another name, keeping its value and its expiry. Redis has no
//! command for it: the field is set under the new name and removed under the old one, in one transaction, with the
//! bytes of the value as they were read.

use super::check::{
    GuardCodes, Guarded, WriteInput, current_replies, guard, nothing_to_write, read_current, read_only_refusal,
    typed_answer, write_plan,
};
use super::edit_field::{expire_step, field_expiry};
use super::text::hash_text;
use super::typed_bytes::Typed;
use super::types::{
    FIELD_EXPIRY_VERSION, ValueType, Word, bytes_of, is_same_bytes, key_of, name_text, reply_bytes, reply_number,
    server_is_at_least, text_word, write_step,
};
use datardo_shared::feature::{Answers, Context, Decided, Outcome, refuse};

/// Feature: value.rename-field — `answers.field` is the old name as bytes, `answers.name` the new one as typed. Then
/// `TYPE`, `HGET` of the old name, `HEXISTS` of the new one (and `HPTTL`), and the plan `MULTI`, `HSET`, `HDEL`, `EXEC`.
///
/// # Errors
/// When the feature is not started on a key, or what was typed is not `{ text, format }`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.rename-field/read-only")? {
        return Ok(read_only);
    }
    let old = bytes_of(answers.get("field")).unwrap_or_default();
    let typed = match typed_answer(answers.get("name"), Some(&old))? {
        Typed::Problem(problem) => return Ok(refuse("value.rename-field/invalid", problem)),
        Typed::Bytes { bytes, .. } => bytes,
    };
    let from = name_text(&old);
    let to = name_text(&typed);
    if is_same_bytes(&typed, &old) {
        return Ok(nothing_to_write(&hash_text::rename_title(&from, &to, &name_text(&key_of(context)?.key))));
    }
    let codes = GuardCodes {
        read_only: "value.rename-field/read-only",
        gone: Some("value.rename-field/gone"),
        type_changed: "value.rename-field/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Hash, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let expires = server_is_at_least(context, &at, &FIELD_EXPIRY_VERSION);
    let key = || Word::Bytes(at.key.clone());
    let Some(current) = current_replies(answers) else {
        let mut reads = vec![
            vec![text_word("HGET"), key(), Word::Bytes(old.clone())],
            vec![text_word("HEXISTS"), key(), Word::Bytes(typed.clone())],
        ];
        if expires {
            reads.push(vec![text_word("HPTTL"), key(), text_word("FIELDS"), text_word("1"), Word::Bytes(old.clone())]);
        }
        return Ok(read_current(&reads));
    };
    let Some(value) = reply_bytes(current.first()) else {
        return Ok(refuse("value.rename-field/gone-item", hash_text::field_gone(&from, &name)));
    };
    if reply_number(current.get(1)) == Some(1.0) {
        return Ok(refuse("value.rename-field/exists", hash_text::name_exists(&name, &to)));
    }
    let mut steps = vec![
        write_step(&at, &[text_word("MULTI")]),
        write_step(&at, &[text_word("HSET"), key(), Word::Bytes(typed.clone()), Word::Bytes(value)]),
    ];
    if let Some(expiry) = field_expiry(current.get(2)) {
        steps.push(expire_step(&at, &typed, expiry));
    }
    steps.push(write_step(&at, &[text_word("HDEL"), key(), Word::Bytes(old.clone())]));
    steps.push(write_step(&at, &[text_word("EXEC")]));
    Ok(write_plan(WriteInput {
        name: hash_text::rename_title(&from, &to, &name),
        steps,
        done: hash_text::renamed(&from, &to),
        confirm: None,
        at: at.clone(),
    }))
}

#[cfg(test)]
mod tests {
    mod value_rename_field {
        use super::super::*;
        use crate::value::testing::{
            answers, bytes, hex, key_context, needed_commands, plan_of, raw, raw_text, read_answers, refusal_of,
            sent_commands, step_texts, typed, with,
        };
        use datardo_shared::json::Json;
        use serde_json::json;

        fn given(current: Option<Vec<Json>>) -> Answers {
            with(read_answers("hash", current), json!({ "field": hex("nickname"), "name": typed("nick", "text") }))
        }

        #[test]
        fn sends_multi_hset_user_7_nick_ada_hdel_user_7_nickname_exec() {
            let context = key_context("value.rename-field");
            assert_eq!(
                needed_commands(&plan(&context, &given(None)).unwrap(), &context),
                vec!["HGET user:7 nickname", "HEXISTS user:7 nick", "HPTTL user:7 FIELDS 1 nickname"]
            );
            let outcome = plan(&context, &given(Some(vec![raw_text("Ada"), json!(0), json!([-1])]))).unwrap();
            assert_eq!(step_texts(&outcome), vec!["MULTI", "HSET user:7 nick Ada", "HDEL user:7 nickname", "EXEC"]);
        }

        #[test]
        fn gives_nick_the_same_bytes_nickname_had_also_when_they_are_not_text() {
            let context = key_context("value.rename-field");
            let outcome = plan(&context, &given(Some(vec![raw(&bytes("00 ff")), json!(0), json!([-1])]))).unwrap();
            assert_eq!(sent_commands(&outcome)[1][3], vec![0x00, 0xff]);
        }

        #[test]
        fn refuses_a_name_that_exists_and_a_field_removed_meanwhile() {
            let context = key_context("value.rename-field");
            assert_eq!(
                refusal_of(&plan(&context, &given(Some(vec![raw_text("Ada"), json!(1), json!([-1])]))).unwrap()),
                json!({ "code": "value.rename-field/exists", "message": "user:7 already has a field named nick." })
            );
            assert_eq!(
                refusal_of(&plan(&context, &given(Some(vec![Json::Null, json!(0), json!([-2])]))).unwrap()),
                json!({ "code": "value.rename-field/gone-item", "message": "The field nickname is no longer in user:7." })
            );
        }

        #[test]
        fn sends_nothing_for_enter_without_a_change() {
            let given = answers(json!({ "field": hex("nickname"), "name": typed("nickname", "text") }));
            assert!(plan_of(&plan(&key_context("value.rename-field"), &given).unwrap()).steps.is_empty());
        }
    }
}
