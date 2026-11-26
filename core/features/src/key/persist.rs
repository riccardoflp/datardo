//! Ported from `src/features/key/persist.ts`
//! Feature: key.persist
//!
//! Removes the expiry of a key, so that the server no longer deletes it: `PERSIST orders:42`. The undo gives the key
//! the time it had left when it was made persistent.

use super::text;
use super::types::{
    ReplyOutcome, keys_undo, name_text, needs, notify_success, place_of, read_only_message, refresh_after,
    refused_reply, words, write_step,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Answers, Context, Decided, Level, NO_DANGER, Outcome, Plan, Step, refuse, run};

/// Feature: key.persist — `PERSIST orders:42`, recorded as `Make orders:42 persistent`.
///
/// # Errors
/// When it was not started on a key of a Redis connection, or a setting is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let Some((place, key)) = place.as_ref().and_then(|place| Some((place, place.key.clone()?))) else {
        return Err(needs("key.persist needs a key of a Redis connection."));
    };
    if place.connection.saved.read_only {
        return Ok(refuse("key.persist/read-only", read_only_message(place)));
    }
    let name = name_text(key.as_slice());
    let mut command = words(&["PERSIST"]);
    command.push(key.clone());
    Ok(run(Plan {
        title: text::persist::title(&name),
        steps: vec![Step::Engine(write_step(place, command, None))],
        danger: NO_DANGER,
        touches: None,
        undo: keys_undo(context, place, &[key], None)?,
        publishes: false,
        after: vec![notify_success(text::persist::done(&name), vec![]), refresh_after(place)],
    }))
}

/// What the reply of `PERSIST` means. 0 makes the key read again (`PTTL <key>`): `-2` is the key that is gone
/// (`/gone`); otherwise it was already persistent, which is said.
#[must_use]
#[allow(clippy::float_cmp)]
pub fn after_reply(reply: &RedisReply, name: &[u8], time_left_after: Option<f64>) -> ReplyOutcome {
    if reply.number() != Some(0.0) {
        return ReplyOutcome::Done;
    }
    if time_left_after == Some(-2.0) {
        refused_reply("key.persist/gone", text::gone(&name_text(name)))
    } else {
        ReplyOutcome::Notify { level: Level::Info, text: text::persist::already(&name_text(name)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::show::row_menu;
    use crate::key::testing::{
        cache_read_only, commands_of, connected, key_context, key_context_in, name, on_key, on_key_of, plan_of,
        recorded_replies, undo_names,
    };
    use crate::key::types::hex_of;
    use serde_json::json;

    fn context() -> Context {
        key_context("key.persist", on_key(name("orders:42")))
    }

    mod key_persist {
        use super::*;

        #[test]
        fn sends_persist_orders_42_and_says_orders_42_no_longer_expires() {
            let persisted = plan(&context(), &Answers::new()).unwrap();
            assert_eq!(commands_of(&persisted), ["PERSIST orders:42"]);
            assert_match(&plan_of(&persisted).after[0], &json!({ "text": "orders:42 no longer expires." }));
        }

        #[test]
        fn is_not_in_the_menu_of_a_key_without_an_expiry() {
            assert!(!row_menu(false, false).iter().any(|entry| entry.feature == "key.persist"));
            assert!(row_menu(false, true).iter().any(|entry| entry.feature == "key.persist"));
        }

        #[test]
        fn says_orders_42_is_already_persistent_when_persist_answers_0_on_a_key_that_exists() {
            assert_eq!(recorded_replies("persist-persistent"), [RedisReply::Number(0.0)]);
            assert_json(
                &after_reply(&RedisReply::Number(0.0), b"orders:42", Some(-1.0)),
                &json!({ "kind": "notify", "level": "info", "text": "orders:42 is already persistent." }),
            );
            assert_match(
                &after_reply(&RedisReply::Number(0.0), b"orders:42", Some(-2.0)),
                &json!({ "kind": "refuse", "code": "key.persist/gone" }),
            );
            assert_eq!(after_reply(&RedisReply::Number(1.0), b"orders:42", None), ReplyOutcome::Done);
        }

        #[test]
        fn keeps_the_key_with_its_time_left_for_the_undo_recorded_as_make_orders_42_persistent() {
            let persisted = plan_of(&plan(&context(), &Answers::new()).unwrap());
            assert_eq!(persisted.title, "Make orders:42 persistent");
            assert_json(
                &persisted.undo,
                &json!({ "keeps": { "kind": "keys", "database": 0, "keys": undo_names(&[hex_of(b"orders:42")]) } }),
            );
        }

        #[test]
        fn has_no_make_persistent_on_a_read_only_connection() {
            assert!(!row_menu(true, true).iter().any(|entry| entry.feature == "key.persist"));
            let read_only = cache_read_only();
            let context = key_context_in(
                "key.persist",
                on_key_of(name("orders:42"), &read_only, 0),
                connected(&read_only, "7.4.1", vec![]),
            );
            assert_match(&plan(&context, &Answers::new()).unwrap(), &json!({ "code": "key.persist/read-only" }));
        }
    }
}
