//! Ported from `src/features/value/refresh.ts`
//! Feature: value.refresh — reads the key and its value again, as they are now: the pages loaded are dropped and the
//! view reads the key's lines, the count and the first page again, with the same filter, order and range. With
//! changes typed and not saved, it asks first whether to discard them.

use super::text::copy_text;
use super::types::{key_of, name_text};
use datardo_shared::feature::{After, Answers, Context, Danger, Decided, NO_DANGER, Outcome, Plan, Undo, run};
use datardo_shared::json::Json;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

/// Whether the active tab is a key tab with changes typed and not saved.
fn has_unsaved_changes(context: &Context, answers: &Answers) -> bool {
    let tab = active_tab_of(&context.state.tabs);
    answers.get("unsaved") == Some(&Json::Bool(true))
        || tab.is_some_and(|tab| matches!(tab.shows, TabShows::Key { .. }) && tab.unsaved == Some(true))
}

/// Feature: value.refresh — no step on the deployment: the view reads the value again. With unsaved changes the
/// confirmation **Discard your changes to orders:42?** comes first, with the button **Discard**.
///
/// # Errors
/// When the feature is not started on a key.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let at = key_of(context)?;
    let name = name_text(&at.key);
    let unsaved = has_unsaved_changes(context, answers);
    Ok(run(Plan {
        title: if unsaved { copy_text::discard(&name) } else { copy_text::REFRESH_TITLE.to_owned() },
        steps: vec![],
        danger: if unsaved {
            Danger::Confirm { text: String::new(), button: copy_text::DISCARD_BUTTON.to_owned() }
        } else {
            NO_DANGER
        },
        touches: None,
        undo: Undo::Cannot { cannot: copy_text::NOTHING_TO_UNDO.to_owned() },
        publishes: false,
        after: vec![After::Refresh { connection: Some(at.connection) }],
    }))
}

#[cfg(test)]
mod tests {
    mod value_refresh {
        use super::super::*;
        use crate::value::testing::{KeyContext, answers, key_context, key_context_with, plan_of, utf8};
        use datardo_shared::json::to_json;
        use serde_json::json;

        #[test]
        fn reads_the_key_again_with_nothing_to_undo() {
            let outcome = plan(&key_context("value.refresh"), &answers(json!({}))).unwrap();
            let plan = plan_of(&outcome);
            assert!(plan.steps.is_empty());
            assert_eq!(to_json(&plan.danger), json!({ "kind": "none" }));
            assert_eq!(to_json(&plan.after), json!([{ "kind": "refresh", "connection": "c-cache" }]));
        }

        #[test]
        fn asks_discard_your_changes_to_orders_42_with_a_string_edited_and_not_saved() {
            let context = key_context_with(
                "value.refresh",
                &KeyContext { key: Some(utf8("orders:42")), ..KeyContext::default() },
            );
            let outcome = plan(&context, &answers(json!({ "unsaved": true }))).unwrap();
            let plan = plan_of(&outcome);
            assert_eq!(plan.title, "Discard your changes to orders:42?");
            assert_eq!(to_json(&plan.danger), json!({ "kind": "confirm", "text": "", "button": "Discard" }));
        }
    }
}
