//! Ported from `src/features/key/copy-name.ts`
//! Feature: key.copy-name
//!
//! Puts the name of a key, or of the selected keys, on the clipboard: as text when it is valid UTF-8 without control
//! characters, and as `value.quote` writes it otherwise; several names one a line, in the order of the table.

use super::text;
use super::types::{KeyName, args_of, name_text, names_of_hex, place_of};
use datardo_shared::feature::{After, Answers, Context, Decided, NO_DANGER, Outcome, Plan, Undo, run};

/// The text put on the clipboard: one name a line.
#[must_use]
pub fn copied_text(names: &[KeyName]) -> String {
    names.iter().map(|name| name_text(name.as_slice())).collect::<Vec<_>>().join("\n")
}

/// Feature: key.copy-name — no step: what follows copies the key of the target, or `args.keys` in table order.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let selected = names_of_hex(args_of(answers).get("keys"));
    let names = if selected.is_empty() {
        place_of(context, answers).and_then(|place| place.key).into_iter().collect()
    } else {
        selected
    };
    Ok(run(Plan {
        title: text::copy_name::TITLE.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::undo::NOTHING.to_owned() },
        publishes: false,
        after: if names.is_empty() { vec![] } else { vec![After::Copy { text: copied_text(&names) }] },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::key::testing::{
        answers, cache_read_only, connected, key_context, key_context_in, name, on_database, on_key, on_key_of, plan_of,
    };
    use crate::key::types::hex_of;
    use datardo_shared::json::Bytes;
    use serde_json::json;

    fn copied(outcome: &Outcome) -> Vec<After> {
        plan_of(outcome).after
    }

    mod key_copy_name {
        use super::*;

        #[test]
        fn puts_orders_42_on_the_clipboard() {
            let outcome = plan(&key_context("key.copy-name", on_key(name("orders:42"))), &Answers::new()).unwrap();
            assert_json(&copied(&outcome), &json!([{ "kind": "copy", "text": "orders:42" }]));
        }

        #[test]
        fn copies_my_key_without_quotes() {
            let outcome = plan(&key_context("key.copy-name", on_key(name("my key"))), &Answers::new()).unwrap();
            assert_json(&copied(&outcome), &json!([{ "kind": "copy", "text": "my key" }]));
        }

        #[test]
        fn copies_the_bytes_75_73_65_72_3a_ff_as_user_xff() {
            let bytes = Bytes(vec![0x75, 0x73, 0x65, 0x72, 0x3a, 0xff]);
            let outcome = plan(&key_context("key.copy-name", on_key(bytes)), &Answers::new()).unwrap();
            assert_json(&copied(&outcome), &json!([{ "kind": "copy", "text": "\"user:\\xff\"" }]));
        }

        #[test]
        fn copies_three_selected_names_as_three_lines_in_the_order_of_the_table() {
            let keys: Vec<String> = ["c", "a", "b"].iter().map(|each| hex_of(name(each).as_slice())).collect();
            let outcome =
                plan(&key_context("key.copy-name", on_database(0)), &answers(json!({ "args": { "keys": keys } })))
                    .unwrap();
            assert_json(&copied(&outcome), &json!([{ "kind": "copy", "text": "c\na\nb" }]));
        }

        #[test]
        fn works_on_a_read_only_connection_and_writes_nothing() {
            let read_only = cache_read_only();
            let context = key_context_in(
                "key.copy-name",
                on_key_of(name("orders:42"), &read_only, 0),
                connected(&read_only, "7.4.1", vec![]),
            );
            let copied_plan = plan_of(&plan(&context, &Answers::new()).unwrap());
            assert!(copied_plan.steps.is_empty());
            assert_json(&copied_plan.after, &json!([{ "kind": "copy", "text": "orders:42" }]));
        }
    }
}
