//! Ported from `src/features/value/delete-entries.ts`
//! Feature: value.delete-entries — deletes one entry of a stream, or the selected ones, with `XDEL`, 500 IDs a
//! command. A stream that loses its last entry stays, empty; consumer groups keep the entries they have pending.

use super::check::{Confirm, GuardCodes, Guarded, WriteInput, guard, write_plan};
use super::text::stream_text;
use super::types::{ValueType, Word, in_commands, text_of, text_word, write_step};
use datardo_shared::feature::{Answers, Context, Decided, Outcome};
use datardo_shared::json::Json;

/// The IDs of an answer: a list of texts.
#[must_use]
pub fn ids_of(value: Option<&Json>) -> Vec<String> {
    value.and_then(Json::as_array).map_or_else(Vec::new, |each| {
        each.iter().map(|one| text_of(Some(one), "")).filter(|id| !id.is_empty()).collect()
    })
}

/// What the notification says, from the number of entries the server deleted.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn deleted_text(ids: &[String], deleted: f64, key: &str) -> String {
    let asked = ids.len() as f64;
    if deleted < asked {
        return stream_text::deleted_some(deleted, asked, key);
    }
    match ids {
        [first] => stream_text::deleted_one(first, key),
        _ => stream_text::deleted_many(asked, key),
    }
}

/// Feature: value.delete-entries — `answers.ids` are the IDs. Then `TYPE`, and the plan `XDEL <key> <id> …`.
///
/// # Errors
/// When the feature is not started on a key.
#[allow(clippy::cast_precision_loss)]
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let codes = GuardCodes {
        read_only: "value.delete-entries/read-only",
        gone: Some("value.delete-entries/gone"),
        type_changed: "value.delete-entries/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Stream, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let ids = ids_of(answers.get("ids"));
    let asked = ids.len() as f64;
    let single = match ids.as_slice() {
        [first] => Some(first.clone()),
        _ => None,
    };
    let start = [text_word("XDEL"), Word::Bytes(at.key.clone())];
    let items: Vec<Word> = ids.iter().map(|id| Word::Text(id.clone())).collect();
    Ok(write_plan(WriteInput {
        name: match &single {
            Some(first) => stream_text::delete_title_one(first, &name),
            None => stream_text::delete_title_many(asked, &name),
        },
        steps: in_commands(&start, &items).iter().map(|words| write_step(&at, words)).collect(),
        done: deleted_text(&ids, asked, &name),
        confirm: Some(Confirm {
            question: match &single {
                Some(first) => stream_text::delete_one(first, &name),
                None => stream_text::delete_many(asked, &name),
            },
            detail: stream_text::DELETE_DETAIL.to_owned(),
            button: stream_text::DELETE_BUTTON.to_owned(),
        }),
        at,
    }))
}

#[cfg(test)]
mod tests {
    mod value_delete_entries {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, detail_of, key_context_with, plan_of, question_of, read_answers, step_texts, utf8, with,
        };
        use datardo_shared::feature::Danger;
        use serde_json::json;

        fn on() -> Context {
            key_context_with("value.delete-entries", &KeyContext { key: Some(utf8("events")), ..KeyContext::default() })
        }

        #[test]
        fn asks_delete_the_entry_1700000000000_0_from_events_and_sends_xdel_events_1700000000000_0() {
            let outcome =
                plan(&on(), &with(read_answers("stream", None), json!({ "ids": ["1700000000000-0"] }))).unwrap();
            let plan = plan_of(&outcome);
            assert_eq!(question_of(plan).as_deref(), Some("Delete the entry 1700000000000-0 from events?"));
            assert_eq!(
                detail_of(plan).as_deref(),
                Some("Consumer groups keep an entry they have pending in their lists, without its fields.")
            );
            let Danger::Confirm { button, .. } = &plan.danger else { panic!("a confirmation") };
            assert_eq!(button, "Delete");
            assert_eq!(step_texts(&outcome), vec!["XDEL events 1700000000000-0"]);
        }

        #[test]
        fn sends_one_xdel_with_three_ids_and_says_when_one_was_already_gone() {
            let ids = ["1-0", "2-0", "3-0"];
            let outcome = plan(&on(), &with(read_answers("stream", None), json!({ "ids": ids }))).unwrap();
            assert_eq!(step_texts(&outcome), vec!["XDEL events 1-0 2-0 3-0"]);
            let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
            assert_eq!(
                deleted_text(&ids, 2.0, "events"),
                "Deleted 2 of 3 entries from events: the others were already gone."
            );
        }
    }
}
