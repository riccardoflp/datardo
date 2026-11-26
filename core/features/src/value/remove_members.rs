//! Ported from `src/features/value/remove-members.ts`
//! Feature: value.remove-members — removes one member of a set, or the selected ones, with `SREM`, 500 members a
//! command, after a confirmation that says when they are all the members of the key.

use super::check::{GuardCodes, Guarded, current_replies, guard, read_current};
use super::remove_fields::{Removal, items_of, removal_plan};
use super::types::{ValueType, Word, reply_number, text_word};
use datardo_shared::feature::{Answers, Context, Decided, Outcome};

/// Feature: value.remove-members — `answers.members` are the members, as bytes. Then `TYPE`, `SCARD`, and the
/// plan `SREM <key> <member> …`.
///
/// # Errors
/// When the feature is not started on a key.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let codes = GuardCodes {
        read_only: "value.remove-members/read-only",
        gone: Some("value.remove-members/gone"),
        type_changed: "value.remove-members/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Set, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("SCARD"), Word::Bytes(at.key.clone())]]));
    };
    let items = items_of(answers.get("members"));
    let count = reply_number(current.first()).unwrap_or(0.0);
    Ok(removal_plan(&Removal { at, name, command: "SREM", items, count, words: ("member", "members") }))
}

#[cfg(test)]
mod tests {
    mod value_remove_members {
        use super::super::*;
        use crate::value::remove_fields::{Removal, removed_text};
        use crate::value::testing::{
            KeyContext, detail_of, hex, key_context_with, plan_of, question_of, read_answers, step_texts, utf8, with,
        };
        use crate::value::types::key_of;
        use datardo_shared::json::Json;
        use serde_json::json;

        fn on() -> Context {
            key_context_with("value.remove-members", &KeyContext { key: Some(utf8("tags")), ..KeyContext::default() })
        }

        fn given(members: Json, count: f64) -> Answers {
            with(read_answers("set", Some(vec![json!(count)])), json!({ "members": members }))
        }

        #[test]
        fn asks_remove_the_member_redis_from_tags_and_sends_srem_tags_redis() {
            let outcome = plan(&on(), &given(json!([hex("redis")]), 3.0)).unwrap();
            assert_eq!(question_of(plan_of(&outcome)).as_deref(), Some("Remove the member redis from tags?"));
            assert_eq!(step_texts(&outcome), vec!["SREM tags redis"]);
        }

        #[test]
        fn sends_one_srem_with_three_members_and_says_when_one_was_already_gone() {
            let members = json!([hex("a"), hex("b"), hex("c")]);
            assert_eq!(step_texts(&plan(&on(), &given(members, 10.0)).unwrap()), vec!["SREM tags a b c"]);
            let removal = Removal {
                at: key_of(&on()).unwrap(),
                name: "tags".to_owned(),
                command: "SREM",
                items: vec![utf8("a"), utf8("b"), utf8("c")],
                count: 10.0,
                words: ("member", "members"),
            };
            assert_eq!(removed_text(&removal, 2.0), "Removed 2 of 3 members from tags: the others were already gone.");
        }

        #[test]
        fn says_the_key_is_deleted_with_every_member() {
            let outcome = plan(&on(), &given(json!([hex("a")]), 1.0)).unwrap();
            assert_eq!(
                detail_of(plan_of(&outcome)).as_deref(),
                Some("They are all the members of tags: the key is deleted with them.")
            );
        }
    }
}
