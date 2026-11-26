//! Ported from `src/features/key/delete-selected.ts`
//! Feature: key.delete-selected
//!
//! Deletes the keys selected in the table, after one confirmation: `UNLINK <key> <key> …`, 500 names a command, in the
//! order of the table. When the delete cannot be recorded, it is destructive and the user types the number of keys.

use super::text;
use super::types::{
    KeysPlace, ReplyOutcome, UndoNote, args_of, close_key_tabs, database_name, keys_kept, names_of_hex, needs,
    notify_success, place_of, read_only_message, refresh_after, steps_in_batches, undo_note,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Answers, Context, Danger, Decided, Level, Outcome, Plan, Step, Undo, refuse, run};
use datardo_shared::text_units::group_thousands;

/// How many names one `UNLINK` holds (Datardo's choice).
pub const NAMES_PER_UNLINK: usize = 500;

#[allow(clippy::cast_precision_loss)]
fn danger(place: &KeysPlace, count: usize, note: &UndoNote) -> Danger {
    let number = count as f64;
    let confirmation = [
        text::delete_selected::question(number, &database_name(place.database)),
        format!("{} {}", text::delete_selected::detail(number), note.line),
    ]
    .join("\n");
    if note.recorded {
        Danger::Confirm { text: confirmation, button: text::delete_selected::BUTTON.to_owned() }
    } else {
        Danger::Destructive {
            text: confirmation,
            button: text::delete_selected::BUTTON.to_owned(),
            name: count.to_string(),
        }
    }
}

/// `1 key`, `1,200 keys`: how much a delete touches.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn keys_touched(count: f64) -> String {
    format!("{} {}", group_thousands(count), if (count - 1.0).abs() < f64::EPSILON { "key" } else { "keys" })
}

/// Feature: key.delete-selected — the names of `args.keys` (hexadecimal, in the order of the table), deleted with
/// `UNLINK`, 500 a command; confirmed, or destructive when it cannot be undone.
///
/// # Errors
/// When it was not started on a database of a Redis connection, or a setting is not declared.
#[allow(clippy::cast_precision_loss)]
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers)
        .ok_or_else(|| needs("key.delete-selected needs a database of a Redis connection."))?;
    if place.connection.saved.read_only {
        return Ok(refuse("key.delete-selected/read-only", read_only_message(&place)));
    }
    let names = names_of_hex(args_of(answers).get("keys"));
    let note = undo_note(context, &place, names.len())?;
    let count = names.len() as f64;
    let mut after = vec![notify_success(text::delete_selected::done(count, &database_name(place.database)), vec![])];
    after.extend(close_key_tabs(context, &place, &names));
    after.push(refresh_after(&place));
    Ok(run(Plan {
        title: text::delete_selected::title(count),
        steps: steps_in_batches(&place, "UNLINK", &names, NAMES_PER_UNLINK).into_iter().map(Step::Engine).collect(),
        danger: danger(&place, names.len(), &note),
        touches: Some(keys_touched(count)),
        undo: if note.recorded { keys_kept(place.database, &names) } else { Undo::Cannot { cannot: note.line } },
        publishes: false,
        after,
    }))
}

/// What the replies of the `UNLINK` say: when they deleted fewer keys than were selected, *Deleted 35 of 37 keys from
/// db0: the others were already gone.* instead.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn after_replies(replies: &[RedisReply], selected: usize, database: u32) -> ReplyOutcome {
    let deleted: f64 = replies.iter().filter_map(RedisReply::number).sum();
    if deleted < selected as f64 {
        ReplyOutcome::Notify {
            level: Level::Info,
            text: text::delete_selected::some_gone(deleted, selected as f64, &database_name(database)),
        }
    } else {
        ReplyOutcome::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::select::{KeySelection, SelectState, view};
    use crate::key::testing::{
        answers, cache_read_only, connected, key_context, key_context_in, name, on_database, on_database_of, plan_of,
        undo_names, words_of,
    };
    use crate::key::types::{KeyName, hex_of};
    use serde_json::json;

    fn context() -> Context {
        key_context("key.delete-selected", on_database(0))
    }

    fn names(count: usize) -> Vec<KeyName> {
        (0..count).map(|index| name(&format!("k{index}"))).collect()
    }

    fn hexes(count: usize) -> Vec<String> {
        names(count).iter().map(|each| hex_of(each.as_slice())).collect()
    }

    fn selected(count: usize) -> Answers {
        answers(json!({ "args": { "keys": hexes(count) } }))
    }

    mod key_delete_selected {
        use super::*;

        #[test]
        fn asks_delete_3_keys_from_db0_and_sends_one_unlink_with_the_three_names() {
            let deleted = plan_of(&plan(&context(), &selected(3)).unwrap());
            assert_json(
                &deleted.danger,
                &json!({
                    "kind": "confirm",
                    "text": "Delete 3 keys from db0?\nThe 3 keys selected in the table. It can be undone from the Undo history.",
                    "button": "Delete",
                }),
            );
            assert_eq!(deleted.steps.iter().map(Step::text).collect::<Vec<_>>(), ["UNLINK k0 k1 k2"]);
        }

        #[test]
        fn sends_three_unlink_of_500_500_and_200_names_for_1_200_keys() {
            let deleted = plan_of(&plan(&context(), &selected(1200)).unwrap());
            assert_eq!(deleted.steps.iter().map(|step| words_of(step).len() - 1).collect::<Vec<_>>(), [500, 500, 200]);
            assert!(deleted.steps.iter().all(|step| words_of(step)[0] == "UNLINK"));
        }

        #[test]
        fn says_deleted_2_of_3_keys_from_db0_when_one_was_gone_already() {
            assert_json(
                &after_replies(&[RedisReply::Number(2.0)], 3, 0),
                &json!({
                    "kind": "notify",
                    "level": "info",
                    "text": "Deleted 2 of 3 keys from db0: the others were already gone.",
                }),
            );
            let replies = [RedisReply::Number(500.0), RedisReply::Number(500.0), RedisReply::Number(200.0)];
            assert_eq!(after_replies(&replies, 1200, 0), ReplyOutcome::Done);
        }

        #[test]
        fn cannot_be_undone_with_10_001_keys_and_asks_for_10001_to_be_typed() {
            let deleted = plan_of(&plan(&context(), &selected(10_001)).unwrap());
            assert_json(
                &deleted.danger,
                &json!({
                    "kind": "destructive",
                    "text": "Delete 10,001 keys from db0?\nThe 10,001 keys selected in the table. This can't be undone: the undo history keeps operations of up to 10,000 keys.",
                    "button": "Delete",
                    "name": "10001",
                }),
            );
            assert_json(
                &deleted.undo,
                &json!({ "cannot": "This can't be undone: the undo history keeps operations of up to 10,000 keys." }),
            );
        }

        #[test]
        fn keeps_the_3_keys_for_the_undo() {
            assert_json(
                &plan_of(&plan(&context(), &selected(3)).unwrap()).undo,
                &json!({ "keeps": { "kind": "keys", "database": 0, "keys": undo_names(&hexes(3)) } }),
            );
        }

        #[test]
        fn has_no_delete_in_the_selection_bar_of_a_read_only_connection_and_refuses_there() {
            let selection = KeySelection { keys: hexes(3).into_iter().collect(), anchor: None };
            let shown = view(&SelectState { selection, rows: names(3), read_only: true });
            let features: Vec<String> =
                shown.bar.map(|bar| bar.entries.into_iter().map(|entry| entry.feature).collect()).unwrap_or_default();
            assert!(!features.iter().any(|feature| feature == "key.delete-selected"));
            let read_only = cache_read_only();
            let context = key_context_in(
                "key.delete-selected",
                on_database_of(0, &read_only),
                connected(&read_only, "7.4.1", vec![]),
            );
            assert_match(&plan(&context, &selected(3)).unwrap(), &json!({ "code": "key.delete-selected/read-only" }));
        }
    }
}
