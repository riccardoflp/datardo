//! Ported from `src/features/key/delete.ts`
//! Feature: key.delete
//!
//! Deletes one key, after a confirmation: `UNLINK orders:42`, never `DEL`, because `DEL` frees the value while the
//! server waits and `UNLINK` frees it in another thread.

use super::text;
use super::types::{
    KeysPlace, ReplyOutcome, args_of, close_key_tabs, database_name, keys_undo, name_text, needs, notify_success,
    place_of, read_only_message, refresh_after, type_word, undo_note, words, write_step,
};
use crate::connection::overview::size_text;
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Answers, Context, Danger, Decided, Level, Outcome, Plan, Step, refuse, run};
use datardo_shared::json::{Json, JsonObject};

/// *A hash, 1.2 KB.*: what `key.inspect` or `key.details` read of the key (`args.type`, `args.size`), when they did.
#[must_use]
pub fn delete_detail(args: &JsonObject) -> Option<String> {
    let type_ = args.get("type").and_then(Json::as_str)?;
    let size = args.get("size").and_then(Json::as_f64)?;
    Some(text::delete::detail(&type_word(type_), &size_text(size)))
}

fn question(place: &KeysPlace, name: &str, detail: Option<&str>, undo_line: &str) -> String {
    let asked = text::delete::question(name, &database_name(place.database));
    match detail {
        None => format!("{asked}\n{undo_line}"),
        Some(detail) => format!("{asked}\n{detail} {undo_line}"),
    }
}

/// Feature: key.delete — `UNLINK orders:42` after **Delete key orders:42 from db0?**, recorded as `Delete key
/// orders:42`; the open key tab of the key closes.
///
/// # Errors
/// When it was not started on a key of a Redis connection, or a setting is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let Some((place, key)) = place.as_ref().and_then(|place| Some((place, place.key.clone()?))) else {
        return Err(needs("key.delete needs a key of a Redis connection."));
    };
    if place.connection.saved.read_only {
        return Ok(refuse("key.delete/read-only", read_only_message(place)));
    }
    let name = name_text(key.as_slice());
    let mut command = words(&["UNLINK"]);
    command.push(key.clone());
    let detail = delete_detail(args_of(answers));
    let undo_line = undo_note(context, place, 1)?.line;
    let mut after = vec![notify_success(text::delete::done(&name, &database_name(place.database)), vec![])];
    after.extend(close_key_tabs(context, place, std::slice::from_ref(&key)));
    after.push(refresh_after(place));
    Ok(run(Plan {
        title: text::delete::title(&name),
        steps: vec![Step::Engine(write_step(place, command, None))],
        danger: Danger::Confirm {
            text: question(place, &name, detail.as_deref(), &undo_line),
            button: text::delete::BUTTON.to_owned(),
        },
        touches: Some("1 key".to_owned()),
        undo: keys_undo(context, place, std::slice::from_ref(&key), None)?,
        publishes: false,
        after,
    }))
}

/// What the reply of `UNLINK` means: 0 is a key deleted already, or expired, which is said instead.
#[must_use]
pub fn after_reply(reply: &RedisReply) -> ReplyOutcome {
    if reply.number() == Some(0.0) {
        ReplyOutcome::Notify { level: Level::Warning, text: text::delete::NOT_FOUND.to_owned() }
    } else {
        ReplyOutcome::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match, redis_connection};
    use crate::key::show::row_menu;
    use crate::key::testing::{
        answers, cache, cache_read_only, commands_of, connected, key_context, key_context_in, name, on_key, on_key_of,
        plan_of, recorded_replies, undo_names,
    };
    use crate::key::types::hex_of;
    use datardo_shared::state::tabs::TabShows;
    use serde_json::json;

    fn context() -> Context {
        key_context("key.delete", on_key(name("orders:42")))
    }

    fn keys_tab() -> TabShows {
        TabShows::Keys { connection: cache().saved.id, database: 0, namespace: None, separator: ":".to_owned() }
    }

    fn key_tab() -> TabShows {
        crate::connection::testing::from_json(json!({
            "kind": "key", "connection": cache().saved.id, "database": 0, "key": "orders:42", "separator": ":",
        }))
    }

    mod key_delete {
        use super::*;

        #[test]
        fn asks_delete_key_orders_42_from_db0_with_the_type_the_size_and_the_undo_then_sends_unlink_orders_42() {
            let deleted =
                plan_of(&plan(&context(), &answers(json!({ "args": { "type": "hash", "size": 1228 } }))).unwrap());
            assert_json(
                &deleted.danger,
                &json!({
                    "kind": "confirm",
                    "text": "Delete key orders:42 from db0?\nA hash, 1.2 KB. It can be undone from the Undo history.",
                    "button": "Delete",
                }),
            );
            assert_eq!(commands_of(&plan(&context(), &Answers::new()).unwrap()), ["UNLINK orders:42"]);
            assert!(
                deleted.after.iter().any(|after| datardo_shared::json::to_json(after)
                    == json!({ "kind": "refresh", "connection": "c-cache" }))
            );
        }

        #[test]
        fn runs_nothing_before_the_confirmation_the_plan_is_confirmed_first() {
            let deleted = plan_of(&plan(&context(), &Answers::new()).unwrap());
            assert!(matches!(deleted.danger, Danger::Confirm { .. }));
        }

        #[test]
        fn says_the_undo_history_is_off_for_this_connection_when_it_is() {
            let no_undo = redis_connection(&json!({ "keepsUndo": false }));
            let context = key_context_in(
                "key.delete",
                on_key_of(name("orders:42"), &no_undo, 0),
                connected(&no_undo, "7.4.1", vec![]),
            );
            let off = plan_of(&plan(&context, &Answers::new()).unwrap());
            assert_match(
                &off.danger,
                &json!({
                    "text": "Delete key orders:42 from db0?\nThe undo history is off for this connection: this can't be undone.",
                }),
            );
            assert_json(
                &off.undo,
                &json!({ "cannot": "The undo history is off for this connection: this can't be undone." }),
            );
        }

        #[test]
        fn says_key_not_found_when_unlink_answers_0() {
            assert_eq!(recorded_replies("unlink-gone"), [RedisReply::Number(0.0)]);
            assert_json(
                &after_reply(&RedisReply::Number(0.0)),
                &json!({
                    "kind": "notify",
                    "level": "warning",
                    "text": "Key not found: it may have been deleted already, or have expired.",
                }),
            );
        }

        #[test]
        fn keeps_the_key_for_the_undo_recorded_as_delete_key_orders_42_and_closes_its_key_tab() {
            let context = key_context_in(
                "key.delete",
                on_key(name("orders:42")),
                connected(&cache(), "7.4.1", vec![keys_tab(), key_tab()]),
            );
            let deleted = plan_of(&plan(&context, &Answers::new()).unwrap());
            assert_eq!(deleted.title, "Delete key orders:42");
            assert_json(
                &deleted.undo,
                &json!({ "keeps": { "kind": "keys", "database": 0, "keys": undo_names(&[hex_of(b"orders:42")]) } }),
            );
            assert!(deleted.after.iter().any(|after| {
                crate::connection::testing::matches(
                    &datardo_shared::json::to_json(after),
                    &json!({ "kind": "start", "feature": "tab.close", "args": { "tab": "t2" } }),
                )
                .is_ok()
            }));
            assert_match(&deleted.after[0], &json!({ "text": "Deleted key orders:42 from db0." }));
        }

        #[test]
        fn has_no_delete_key_on_a_read_only_connection_and_refuses_there() {
            assert!(!row_menu(true, true).iter().any(|entry| entry.feature == "key.delete"));
            let read_only = cache_read_only();
            let context = key_context_in(
                "key.delete",
                on_key_of(name("orders:42"), &read_only, 0),
                connected(&read_only, "7.4.1", vec![]),
            );
            assert_match(&plan(&context, &Answers::new()).unwrap(), &json!({ "code": "key.delete/read-only" }));
        }

        /// The TypeScript read the sources of `src/features/key`; here, the Rust modules that port them, without
        /// their tests.
        #[test]
        fn never_sends_del() {
            let sources = [
                include_str!("delete.rs"),
                include_str!("delete_selected.rs"),
                include_str!("delete_by_pattern.rs"),
                include_str!("import.rs"),
            ];
            for source in sources {
                let code = source.split("#[cfg(test)]").next().unwrap_or(source);
                for word in "DEL FLUSHDB FLUSHALL KEYS".split(' ') {
                    assert!(!code.contains(&format!("\"{word}\"")), "{word} is sent");
                }
            }
        }
    }
}
