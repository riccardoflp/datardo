//! Ported from `src/features/value/remove-scored-members.ts`
//! Feature: value.remove-scored-members — removes one member of a sorted set, or the selected ones, with `ZREM`, 500
//! members a command, after a confirmation that says when they are all the members of the key.

use super::check::{GuardCodes, Guarded, current_replies, guard, read_current};
use super::remove_fields::{Removal, items_of, removal_plan};
use super::types::{ValueType, Word, reply_number, text_word};
use datardo_shared::feature::{Answers, Context, Decided, Outcome};

/// Feature: value.remove-scored-members — `answers.members` are the members, as bytes. Then `TYPE`, `ZCARD`, and the
/// plan `ZREM <key> <member> …`.
///
/// # Errors
/// When the feature is not started on a key.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let codes = GuardCodes {
        read_only: "value.remove-scored-members/read-only",
        gone: Some("value.remove-scored-members/gone"),
        type_changed: "value.remove-scored-members/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Zset, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("ZCARD"), Word::Bytes(at.key.clone())]]));
    };
    let items = items_of(answers.get("members"));
    let count = reply_number(current.first()).unwrap_or(0.0);
    Ok(removal_plan(&Removal { at, name, command: "ZREM", items, count, words: ("member", "members") }))
}

#[cfg(test)]
mod tests {
    mod value_remove_scored_members {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, detail_of, hex, key_context_with, plan_of, question_of, read_answers, step_texts, utf8, with,
        };
        use datardo_shared::json::Json;
        use serde_json::json;

        fn on() -> Context {
            key_context_with(
                "value.remove-scored-members",
                &KeyContext { key: Some(utf8("board")), ..KeyContext::default() },
            )
        }

        fn given(members: Json, count: f64) -> Answers {
            with(read_answers("zset", Some(vec![json!(count)])), json!({ "members": members }))
        }

        #[test]
        fn asks_remove_the_member_ada_from_board_and_sends_zrem_board_ada() {
            let outcome = plan(&on(), &given(json!([hex("ada")]), 3.0)).unwrap();
            assert_eq!(question_of(plan_of(&outcome)).as_deref(), Some("Remove the member ada from board?"));
            assert_eq!(step_texts(&outcome), vec!["ZREM board ada"]);
        }

        #[test]
        fn sends_one_zrem_with_three_members_and_says_the_key_goes_with_every_member() {
            let outcome = plan(&on(), &given(json!([hex("a"), hex("b"), hex("c")]), 3.0)).unwrap();
            assert_eq!(step_texts(&outcome), vec!["ZREM board a b c"]);
            assert_eq!(
                detail_of(plan_of(&outcome)).as_deref(),
                Some("They are all the members of board: the key is deleted with them.")
            );
        }
    }
}
