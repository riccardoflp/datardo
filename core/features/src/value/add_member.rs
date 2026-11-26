//! Ported from `src/features/value/add-member.ts`
//! Feature: value.add-member — adds a member to a set, after `SISMEMBER` says it is not there: a member that is there
//! is refused under the field, and nothing is written or recorded.

use super::add_field::{form, format_field, text_field};
use super::check::{
    GuardCodes, Guarded, WriteInput, current_replies, guard, read_current, read_only_refusal, typed_answer, typed_in,
    write_plan,
};
use super::text::member_text;
use super::typed_bytes::Typed;
use super::types::{ValueType, Word, key_of, name_text, reply_number, text_word, write_step};
use datardo_shared::feature::{Answers, Context, Decided, Outcome, refuse};

/// Feature: value.add-member — `answers.member` as typed (`{ text, format }`), asked by the form **Add a member to
/// tags**. Then `TYPE`, `SISMEMBER <key> <member>`, and the plan `SADD <key> <member>`.
///
/// # Errors
/// When the feature is not started on a key, or what was typed is not `{ text, format }`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.add-member/read-only")? {
        return Ok(read_only);
    }
    if !answers.contains_key("member") {
        return Ok(form(
            member_text::add_form(&name_text(&key_of(context)?.key)),
            "Add",
            vec![text_field("member", "Member"), format_field("memberFormat", member_text::MEMBER_AS)],
        ));
    }
    let member = match typed_answer(typed_in(answers, "member", "memberFormat").as_ref(), None)? {
        Typed::Problem(problem) => return Ok(refuse("value.add-member/invalid", problem)),
        Typed::Bytes { bytes, .. } => bytes,
    };
    let codes = GuardCodes {
        read_only: "value.add-member/read-only",
        gone: Some("value.add-member/gone"),
        type_changed: "value.add-member/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Set, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("SISMEMBER"), Word::Bytes(at.key.clone()), Word::Bytes(member)]]));
    };
    let member_name = name_text(&member);
    if reply_number(current.first()) == Some(1.0) {
        return Ok(refuse("value.add-member/exists", member_text::exists(&member_name, &name)));
    }
    let step = write_step(&at, &[text_word("SADD"), Word::Bytes(at.key.clone()), Word::Bytes(member)]);
    Ok(write_plan(WriteInput {
        name: member_text::add_title(&member_name, &name),
        steps: vec![step],
        done: member_text::added(&member_name, &name),
        confirm: None,
        at,
    }))
}

#[cfg(test)]
mod tests {
    mod value_add_member {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, key_context_with, need_of, needed_commands, read_answers, refusal_of, step_texts,
            typed, utf8, with,
        };
        use datardo_shared::json::{Json, to_json};
        use serde_json::json;

        fn on(read_only: bool) -> Context {
            key_context_with(
                "value.add-member",
                &KeyContext { key: Some(utf8("tags")), read_only, ..KeyContext::default() },
            )
        }

        fn member(text: &str, current: Option<Vec<Json>>) -> Answers {
            with(read_answers("set", current), json!({ "member": typed(text, "text") }))
        }

        #[test]
        fn sends_type_tags_sismember_tags_redis_then_sadd_tags_redis() {
            let context = on(false);
            let first = plan(&context, &answers(json!({ "member": typed("redis", "text") }))).unwrap();
            assert_eq!(need_of(&first)["read"], json!("value.check"));
            assert_eq!(
                needed_commands(&plan(&context, &member("redis", None)).unwrap(), &context),
                vec!["SISMEMBER tags redis"]
            );
            assert_eq!(
                step_texts(&plan(&context, &member("redis", Some(vec![json!(0)]))).unwrap()),
                vec!["SADD tags redis"]
            );
        }

        #[test]
        fn asks_for_the_member_and_its_format_text_by_default_and_takes_a_member_typed_in_hex() {
            let outcome = to_json(&plan(&on(false), &answers(json!({}))).unwrap());
            let fields: Vec<(Json, Json)> = outcome["question"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .map(|field| (field["key"].clone(), field["default"].clone()))
                .collect();
            assert_eq!(fields, vec![(json!("member"), Json::Null), (json!("memberFormat"), json!("text"))]);
            let given =
                with(read_answers("set", Some(vec![json!(0)])), json!({ "member": "00 ff", "memberFormat": "hex" }));
            assert_eq!(step_texts(&plan(&on(false), &given).unwrap()), vec![r#"SADD tags "\x00\xff""#]);
        }

        #[test]
        fn refuses_a_member_that_is_there() {
            assert_eq!(
                refusal_of(&plan(&on(false), &member("redis", Some(vec![json!(1)]))).unwrap()),
                json!({ "code": "value.add-member/exists", "message": "redis is already a member of tags." })
            );
        }

        #[test]
        fn sends_a_member_with_a_space_in_quotes() {
            assert_eq!(
                step_texts(&plan(&on(false), &member("key value", Some(vec![json!(0)]))).unwrap()),
                vec![r#"SADD tags "key value""#]
            );
        }

        #[test]
        fn refuses_on_a_read_only_connection() {
            let outcome = plan(&on(true), &answers(json!({}))).unwrap();
            assert_eq!(refusal_of(&outcome)["code"], json!("value.add-member/read-only"));
        }
    }
}
