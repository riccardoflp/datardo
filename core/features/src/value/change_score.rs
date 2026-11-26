//! Ported from `src/features/value/change-score.ts`
//! Feature: value.change-score — changes the score of one member of a sorted set, from its cell, with `ZADD … XX`, so
//! that a member removed meanwhile is never added again. When the score in the database is no longer the one shown,
//! the confirmation asks to overwrite it.

use super::add_scored_member::{has_score, score_value, typed_score};
use super::check::{
    Confirm, GuardCodes, Guarded, WriteInput, current_replies, guard, nothing_to_write, read_current,
    read_only_refusal, write_plan,
};
use super::read_sorted_set::score_text;
use super::text::{hash_text, member_text};
use super::types::{ValueType, Word, bytes_of, key_of, name_text, text_of, text_word, write_step};
use datardo_shared::feature::{Answers, Context, Decided, Outcome, refuse};
use datardo_shared::json::Json;

/// Whether two scores mean the same number, as `===` compares them: `NaN` is never the same.
#[allow(clippy::float_cmp)]
fn same_score(one: &str, other: &str) -> bool {
    score_value(one) == score_value(other)
}

/// Feature: value.change-score — `answers.member` is the member as bytes, `answers.loaded` the score shown and
/// `answers.score` the score typed. Then `TYPE`, `ZSCORE <key> <member>`, and the plan `ZADD <key> XX <score> <member>`.
///
/// # Errors
/// When the feature is not started on a key.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.change-score/read-only")? {
        return Ok(read_only);
    }
    let member = bytes_of(answers.get("member")).unwrap_or_default();
    let loaded = text_of(answers.get("loaded"), "");
    let Some(score) = typed_score(&text_of(answers.get("score"), "")) else {
        return Ok(refuse("value.change-score/invalid", member_text::SCORE));
    };
    let member_name = name_text(&member);
    if same_score(&score, &loaded) {
        return Ok(nothing_to_write(&member_text::score_title(&member_name, &name_text(&key_of(context)?.key))));
    }
    let codes = GuardCodes {
        read_only: "value.change-score/read-only",
        gone: Some("value.change-score/gone"),
        type_changed: "value.change-score/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Zset, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("ZSCORE"), Word::Bytes(at.key.clone()), Word::Bytes(member)]]));
    };
    if !has_score(current.first()) {
        return Ok(refuse("value.change-score/gone-item", member_text::member_gone(&member_name, &name)));
    }
    if answers.get("overwrite") == Some(&Json::Bool(false)) {
        return Ok(refuse("value.change-score/changed", member_text::NOT_SAVED_SCORE));
    }
    let now = score_text(current.first());
    let changed = !same_score(&now, &loaded);
    let step = write_step(
        &at,
        &[text_word("ZADD"), Word::Bytes(at.key.clone()), text_word("XX"), Word::Text(score), Word::Bytes(member)],
    );
    Ok(write_plan(WriteInput {
        name: member_text::score_title(&member_name, &name),
        steps: vec![step],
        done: member_text::saved_score(&member_name, &name),
        confirm: changed.then(|| Confirm {
            question: member_text::score_changed(&member_name, &name, &now),
            detail: String::new(),
            button: hash_text::OVERWRITE.to_owned(),
        }),
        at,
    }))
}

#[cfg(test)]
mod tests {
    mod value_change_score {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, hex, key_context_with, needed_commands, plan_of, question_of, read_answers,
            refusal_of, step_texts, utf8, with,
        };
        use serde_json::json;

        fn on() -> Context {
            key_context_with("value.change-score", &KeyContext { key: Some(utf8("board")), ..KeyContext::default() })
        }

        fn base() -> Json {
            json!({ "member": hex("ada"), "loaded": "1.5", "score": "2.5" })
        }

        fn given(current: Option<Vec<Json>>) -> Answers {
            with(read_answers("zset", current), base())
        }

        #[test]
        fn sends_type_board_zscore_board_ada_then_zadd_board_xx_2_5_ada() {
            let context = on();
            assert_eq!(needed_commands(&plan(&context, &given(None)).unwrap(), &context), vec!["ZSCORE board ada"]);
            assert_eq!(
                step_texts(&plan(&context, &given(Some(vec![json!(1.5)]))).unwrap()),
                vec!["ZADD board XX 2.5 ada"]
            );
        }

        #[test]
        fn refuses_a_member_removed_meanwhile_and_does_not_add_it_again() {
            assert_eq!(
                refusal_of(&plan(&on(), &given(Some(vec![Json::Null]))).unwrap()),
                json!({ "code": "value.change-score/gone-item", "message": "ada is no longer a member of board." })
            );
        }

        #[test]
        fn asks_overwrite_when_the_score_was_set_to_2_meanwhile_and_closing_it_writes_nothing() {
            let changed = given(Some(vec![json!(2)]));
            assert_eq!(
                question_of(plan_of(&plan(&on(), &changed).unwrap())).as_deref(),
                Some("The score of ada in board was changed to 2 in the database after it was loaded. Overwrite it?")
            );
            let closed = plan(&on(), &with(changed, json!({ "overwrite": false }))).unwrap();
            assert_eq!(refusal_of(&closed)["code"], json!("value.change-score/changed"));
        }

        #[test]
        fn sends_nothing_for_enter_with_the_same_score() {
            let same = with(answers(base()), json!({ "score": "1.50" }));
            assert!(plan_of(&plan(&on(), &same).unwrap()).steps.is_empty());
        }
    }
}
