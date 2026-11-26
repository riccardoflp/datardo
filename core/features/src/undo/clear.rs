//! Ported from `src/features/undo/clear.ts`
//! Feature: undo.clear — deletes every recorded operation and its file.

use super::state::history::undo_of;
use super::text::remove_text;
use super::types::app_step;
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Undo, refuse, run};
use datardo_shared::json::Json;

/// Feature: undo.clear — the confirmation **Clear the undo history?**, then `delete the 12 operations of the undo
/// history`: their files are deleted and the empty list is written. The number counts the operations already undone.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    #[allow(clippy::cast_precision_loss)]
    let count = undo_of(&context.state).entries.len() as f64;
    if count == 0.0 {
        return Ok(refuse("undo.clear/empty", remove_text::ALREADY_EMPTY));
    }
    Ok(run(Plan {
        title: remove_text::CLEAR_QUESTION.to_owned(),
        steps: vec![app_step("undo.clear", Json::Null, remove_text::clear_step(count))],
        danger: Danger::Confirm { text: remove_text::clear_text(count), button: remove_text::CLEAR_BUTTON.to_owned() },
        touches: None,
        undo: Undo::Cannot { cannot: remove_text::CANNOT_UNDO_CLEAR.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// Feature: undo.clear.
pub const CLEAR: OperationFeature = OperationFeature { id: "undo.clear", plan };

/// Whether **Clear history…** is enabled: the history holds an operation.
#[must_use]
pub fn is_clear_offered(entries: usize) -> bool {
    entries > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::testing::{
        NOW, app_state_with, assert_json, cache, context_of, entry, local, outcome_of, plan_of, step_texts, undo_with,
    };
    use datardo_shared::state::undo::initial_undo_state;
    use datardo_shared::target::Target;
    use serde_json::json;

    fn context_with(entries: Vec<datardo_shared::state::undo::UndoEntry>) -> Context {
        context_of("undo.clear", app_state_with(undo_with(entries), &[local(), cache()]), NOW, Target::App)
    }

    mod undo_clear {
        use super::*;

        #[test]
        fn counts_the_operations_already_undone_in_its_confirmation() {
            let entries = vec![entry(&json!({})), entry(&json!({ "id": "op-2", "undone": 1, "size": 0 }))];
            let result = plan_of(plan(&context_with(entries.clone()), &Answers::new()));
            assert_eq!(result.title, "Clear the undo history?");
            assert_json(
                &result.danger,
                &json!({
                    "kind": "confirm",
                    "text": "2 operations can then no longer be undone.",
                    "button": "Clear history",
                }),
            );
            assert_eq!(
                step_texts(&plan(&context_with(entries), &Answers::new())),
                ["delete the 2 operations of the undo history"]
            );
        }

        #[test]
        fn says_1_operation_in_the_singular() {
            let result = plan_of(plan(&context_with(vec![entry(&json!({}))]), &Answers::new()));
            assert_json(
                &result.danger,
                &json!({ "kind": "confirm", "text": "1 operation can then no longer be undone.", "button": "Clear history" }),
            );
        }

        #[test]
        fn works_from_go_to_whatever_tab_is_active_it_needs_no_target() {
            let outcome = outcome_of(plan(&context_with(vec![entry(&json!({}))]), &Answers::new()));
            assert!(matches!(outcome, Outcome::Run { .. }));
        }

        #[test]
        fn has_nothing_to_clear_in_an_empty_history() {
            let context = context_of("undo.clear", app_state_with(initial_undo_state(), &[local()]), NOW, Target::App);
            assert_json(
                &outcome_of(plan(&context, &Answers::new())),
                &json!({ "kind": "refuse", "code": "undo.clear/empty", "message": "The undo history is already empty." }),
            );
        }
    }
}
