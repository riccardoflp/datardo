//! Ported from `src/features/value/add-scored-member.ts`
//! Feature: value.add-scored-member — adds a member with its score to a sorted set, never changing the score of a
//! member that is there: `ZSCORE` is read first, and `ZADD … NX` sends the score as it was typed.

use super::add_field::{form, format_field, text_field};
use super::check::{
    GuardCodes, Guarded, WriteInput, current_replies, guard, read_current, read_only_refusal, typed_answer, typed_in,
    write_plan,
};
use super::read_sorted_set::score_text;
use super::text::member_text;
use super::typed_bytes::Typed;
use super::types::{ValueType, Word, key_of, name_text, text_of, text_word, write_step};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Answers, Context, Decided, Outcome, refuse};
use datardo_shared::js::{js_trim, string_to_number};
use datardo_shared::question::{Field, TextField};
use regress::Regex;
use std::sync::LazyLock;

/// A number as a score is typed: `1.5`, `-2`, `.5`, `1e3`.
static NUMBER: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$", "u").ok());

/// `inf`, `+inf` or `-inf`, in any case.
static INFINITE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::with_flags(r"^[+-]?inf$", "iu").ok());

fn matches(pattern: &LazyLock<Option<Regex>>, text: &str) -> bool {
    pattern.as_ref().is_some_and(|pattern| pattern.find(text).is_some())
}

/// A score as typed and as sent: a number, `inf`, `+inf` or `-inf`; none for anything else (`nan`, `high`).
#[must_use]
pub fn typed_score(typed: &str) -> Option<String> {
    let text = js_trim(typed);
    (matches(&NUMBER, text) || matches(&INFINITE, text)).then(|| text.to_owned())
}

/// The score a score means, to compare two of them: `1.50` is `1.5`.
#[must_use]
pub fn score_value(score: &str) -> f64 {
    let text = js_trim(score).to_lowercase();
    if text == "inf" || text == "+inf" {
        return f64::INFINITY;
    }
    if text == "-inf" { f64::NEG_INFINITY } else { string_to_number(&text) }
}

/// Whether a reply of `ZSCORE` is a score: the member is there.
pub(crate) fn has_score(reply: Option<&RedisReply>) -> bool {
    reply.is_some_and(|reply| !matches!(reply, RedisReply::Null))
}

/// Feature: value.add-scored-member — `answers.member` as typed and `answers.score` (default `0`), asked by the form
/// **Add a member to board**. Then `TYPE`, `ZSCORE <key> <member>`, and the plan `ZADD <key> NX <score> <member>`.
///
/// # Errors
/// When the feature is not started on a key, or what was typed is not `{ text, format }`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.add-scored-member/read-only")? {
        return Ok(read_only);
    }
    if !answers.contains_key("member") {
        let score = Field::Text(TextField {
            key: "score".to_owned(),
            label: "Score".to_owned(),
            default: Some("0".to_owned()),
            placeholder: None,
            secret: None,
            selection: None,
            rules: None,
        });
        return Ok(form(
            member_text::add_form(&name_text(&key_of(context)?.key)),
            "Add",
            vec![text_field("member", "Member"), format_field("memberFormat", member_text::MEMBER_AS), score],
        ));
    }
    let member = match typed_answer(typed_in(answers, "member", "memberFormat").as_ref(), None)? {
        Typed::Problem(problem) => return Ok(refuse("value.add-scored-member/invalid", problem)),
        Typed::Bytes { bytes, .. } => bytes,
    };
    let Some(score) = typed_score(&text_of(answers.get("score"), "0")) else {
        return Ok(refuse("value.add-scored-member/invalid", member_text::SCORE));
    };
    let codes = GuardCodes {
        read_only: "value.add-scored-member/read-only",
        gone: Some("value.add-scored-member/gone"),
        type_changed: "value.add-scored-member/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Zset, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("ZSCORE"), Word::Bytes(at.key.clone()), Word::Bytes(member)]]));
    };
    let member_name = name_text(&member);
    if has_score(current.first()) {
        return Ok(refuse(
            "value.add-scored-member/exists",
            member_text::scored_exists(&member_name, &name, &score_text(current.first())),
        ));
    }
    let step = write_step(
        &at,
        &[text_word("ZADD"), Word::Bytes(at.key.clone()), text_word("NX"), Word::Text(score), Word::Bytes(member)],
    );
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
    mod value_add_scored_member {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, key_context_with, needed_commands, read_answers, refusal_of, step_texts, typed, utf8,
            with,
        };
        use datardo_shared::json::Json;
        use serde_json::json;

        fn on() -> Context {
            key_context_with(
                "value.add-scored-member",
                &KeyContext { key: Some(utf8("board")), ..KeyContext::default() },
            )
        }

        fn given(more: Json, current: Option<Vec<Json>>) -> Answers {
            with(with(read_answers("zset", current), json!({ "member": typed("ada", "text") })), more)
        }

        #[test]
        fn sends_type_board_zscore_board_ada_then_zadd_board_nx_1_5_ada() {
            let context = on();
            assert_eq!(
                needed_commands(&plan(&context, &given(json!({ "score": "1.5" }), None)).unwrap(), &context),
                vec!["ZSCORE board ada"]
            );
            assert_eq!(
                step_texts(&plan(&context, &given(json!({ "score": "1.5" }), Some(vec![Json::Null]))).unwrap()),
                vec!["ZADD board NX 1.5 ada"]
            );
        }

        #[test]
        fn sends_zadd_board_nx_0_ada_with_the_default_score_and_inf_as_it_is() {
            assert_eq!(
                step_texts(&plan(&on(), &given(json!({}), Some(vec![Json::Null]))).unwrap()),
                vec!["ZADD board NX 0 ada"]
            );
            assert_eq!(
                step_texts(&plan(&on(), &given(json!({ "score": "-inf" }), Some(vec![Json::Null]))).unwrap()),
                vec!["ZADD board NX -inf ada"]
            );
        }

        #[test]
        fn refuses_a_member_that_is_there_with_its_score() {
            let outcome = plan(&on(), &given(json!({ "score": "1" }), Some(vec![json!(3)]))).unwrap();
            assert_eq!(
                refusal_of(&outcome),
                json!({ "code": "value.add-scored-member/exists",
                        "message": "ada is already a member of board, with the score 3: change its score instead." })
            );
        }

        #[test]
        fn refuses_nan_and_high_as_a_score() {
            for score in ["nan", "high"] {
                let given = answers(json!({ "member": typed("ada", "text"), "score": score }));
                assert_eq!(
                    refusal_of(&plan(&on(), &given).unwrap()),
                    json!({ "code": "value.add-scored-member/invalid", "message": "Enter a number, inf or -inf." })
                );
            }
        }
    }
}
