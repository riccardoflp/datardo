//! Ported from `src/features/value/remove-fields.ts`
//! Feature: value.remove-fields — removes one field of a hash, or the selected ones, with `HDEL`, 500 names a command,
//! after a confirmation that says when they are all the fields of the key, which is then deleted with them. The
//! removal of members of a set or of a sorted set is planned the same way.

use super::check::{Confirm, GuardCodes, Guarded, WriteInput, current_replies, guard, read_current, write_plan};
use super::text::{check_text, counted, removal_text};
use super::types::{KeyAt, ValueType, Word, bytes_of, in_commands, name_text, reply_number, text_word, write_step};
use datardo_shared::feature::{Answers, Context, Decided, Outcome};
use datardo_shared::json::Json;

/// A removal of items of a key: the command that removes them, the items, and how many the key has.
#[derive(Clone, PartialEq, Debug)]
pub struct Removal {
    /// The key.
    pub at: KeyAt,
    /// Its name as the messages write it.
    pub name: String,
    /// `HDEL`, `SREM` or `ZREM`.
    pub command: &'static str,
    /// The items.
    pub items: Vec<Vec<u8>>,
    /// How many items the key has now: `HLEN`, `SCARD` or `ZCARD`.
    pub count: f64,
    /// The item in the singular and the plural: `field`, `fields`.
    pub words: (&'static str, &'static str),
}

/// The items of an answer: a list of bytes, each as bytes or `{ hex }`.
#[must_use]
pub fn items_of(value: Option<&Json>) -> Vec<Vec<u8>> {
    value
        .and_then(Json::as_array)
        .map_or_else(Vec::new, |each| each.iter().filter_map(|one| bytes_of(Some(one))).collect())
}

/// What the notification says, from what the server answered: how many it removed of those asked.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn removed_text(removal: &Removal, removed: f64) -> String {
    let (one, many) = removal.words;
    let asked = removal.items.len() as f64;
    if removed < asked {
        return removal_text::removed_some(removed, &counted(asked, one, many), &removal.name);
    }
    if asked >= removal.count {
        return check_text::none_left(&removal.name, many);
    }
    match removal.items.as_slice() {
        [first] => removal_text::removed_one(one, &name_text(first), &removal.name),
        _ => removal_text::removed_many(&counted(asked, one, many), &removal.name),
    }
}

/// The plan of a removal: the confirmation, the commands of 500 items, and the undo of the whole key.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn removal_plan(removal: &Removal) -> Outcome {
    let (one, many) = removal.words;
    let name = &removal.name;
    let asked = removal.items.len() as f64;
    let single = match removal.items.as_slice() {
        [first] => Some(name_text(first)),
        _ => None,
    };
    let all = asked >= removal.count;
    let start = [text_word(removal.command), Word::Bytes(removal.at.key.clone())];
    let items: Vec<Word> = removal.items.iter().map(|item| Word::Bytes(item.clone())).collect();
    write_plan(WriteInput {
        at: removal.at.clone(),
        name: match &single {
            Some(first) => removal_text::title_one(one, first, name),
            None => removal_text::title_many(&counted(asked, one, many), name),
        },
        steps: in_commands(&start, &items).iter().map(|words| write_step(&removal.at, words)).collect(),
        done: removed_text(removal, asked),
        confirm: Some(Confirm {
            question: match &single {
                Some(first) => removal_text::remove_one(one, first, name),
                None => removal_text::remove_many(&counted(asked, one, many), name),
            },
            detail: if all { check_text::all_items(name, many) } else { String::new() },
            button: removal_text::REMOVE_BUTTON.to_owned(),
        }),
    })
}

/// Feature: value.remove-fields — `answers.fields` are the names of the fields, as bytes. Then `TYPE`, `HLEN`, and
/// the plan `HDEL <key> <field> …`.
///
/// # Errors
/// When the feature is not started on a key.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let codes = GuardCodes {
        read_only: "value.remove-fields/read-only",
        gone: Some("value.remove-fields/gone"),
        type_changed: "value.remove-fields/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Hash, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("HLEN"), Word::Bytes(at.key.clone())]]));
    };
    let items = items_of(answers.get("fields"));
    let count = reply_number(current.first()).unwrap_or(0.0);
    Ok(removal_plan(&Removal { at, name, command: "HDEL", items, count, words: ("field", "fields") }))
}

#[cfg(test)]
mod tests {
    mod value_remove_fields {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, hex, key_context, key_context_with, plan_of, read_answers, refusal_of, step_texts,
            with,
        };
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn given(fields: Json, count: f64) -> Answers {
            with(read_answers("hash", Some(vec![json!(count)])), json!({ "fields": fields }))
        }

        #[test]
        fn asks_remove_the_field_nickname_from_user_7_and_sends_hdel_user_7_nickname() {
            let outcome = plan(&key_context("value.remove-fields"), &given(json!([hex("nickname")]), 2.0)).unwrap();
            let plan = plan_of(&outcome);
            assert_eq!(plan.title, "Remove field nickname from user:7");
            assert_eq!(
                to_json(&plan.danger),
                json!({ "kind": "confirm", "text": "Remove the field nickname from user:7?", "button": "Remove" })
            );
            assert_eq!(step_texts(&outcome), vec!["HDEL user:7 nickname"]);
        }

        #[test]
        fn sends_one_hdel_with_the_three_names() {
            let fields = json!([hex("a"), hex("b"), hex("c")]);
            assert_eq!(
                step_texts(&plan(&key_context("value.remove-fields"), &given(fields, 12.0)).unwrap()),
                vec!["HDEL user:7 a b c"]
            );
        }

        #[test]
        fn says_the_key_is_deleted_with_all_its_fields() {
            let outcome = plan(&key_context("value.remove-fields"), &given(json!([hex("a"), hex("b")]), 2.0)).unwrap();
            assert_eq!(
                to_json(&plan_of(&outcome).danger),
                json!({ "kind": "confirm",
                        "text": "Remove 2 fields from user:7?\nThey are all the fields of user:7: the key is deleted with them.",
                        "button": "Remove" })
            );
        }

        #[test]
        fn does_nothing_on_a_read_only_connection() {
            let read_only =
                key_context_with("value.remove-fields", &KeyContext { read_only: true, ..KeyContext::default() });
            let outcome = plan(&read_only, &answers(json!({ "fields": [hex("a")] }))).unwrap();
            assert_eq!(refusal_of(&outcome)["code"], json!("value.remove-fields/read-only"));
        }
    }
}
