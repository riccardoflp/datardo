//! Ported from `src/features/undo/remove.ts`
//! Feature: undo.remove — deletes one operation from the undo history, so that its file no longer takes space.

use super::revert::argument_operation;
use super::state::history::{entry_by_id, undo_of};
use super::text::remove_text;
use super::types::{app_step, nothing_to_do};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run};
use serde_json::json;

/// Feature: undo.remove — `args.operation` is the operation: `delete the operation "<title>" from the undo history`,
/// at once and without asking. An undone operation has no file: only its row goes.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let id = argument_operation(answers);
    let Some(entry) = id.as_ref().and_then(|id| entry_by_id(undo_of(&context.state), id)) else {
        return Ok(nothing_to_do(remove_text::remove_title(""), remove_text::CANNOT_UNDO_REMOVE.to_owned()));
    };
    Ok(run(Plan {
        title: remove_text::remove_title(&entry.title),
        steps: vec![app_step("undo.remove", json!({ "operation": entry.id }), remove_text::remove_step(&entry.title))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: remove_text::CANNOT_UNDO_REMOVE.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// Feature: undo.remove.
pub const REMOVE: OperationFeature = OperationFeature { id: "undo.remove", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::testing::{ROME, at};
    use crate::undo::show::{ShowState, view};
    use crate::undo::state::history::{UndoEvent, UndoState, reduce_undo};
    use crate::undo::testing::{
        NOW, app_state_with, assert_json, cache, context_of, entry, local, plan_of, step_texts, steps_of, undo_with,
        with_args,
    };
    use datardo_shared::state::undo::OperationId;
    use datardo_shared::target::Target;

    fn context(undo: UndoState) -> Context {
        context_of("undo.remove", app_state_with(undo, &[local(), cache()]), NOW, Target::App)
    }

    mod undo_remove {
        use super::*;

        #[test]
        fn removes_the_row_and_its_file_at_once_without_asking() {
            let result = plan_of(plan(
                &context(undo_with(vec![entry(&json!({}))])),
                &with_args(json!({ "operation": "op-1" }), &json!({})),
            ));
            assert_json(&result.danger, &json!({ "kind": "none" }));
            assert_json(
                &result.steps,
                &json!([{
                    "kind": "app",
                    "action": "undo.remove",
                    "args": { "operation": "op-1" },
                    "text": "delete the operation \"Update many in shop.orders\" from the undo history",
                }]),
            );
        }

        #[test]
        fn removes_the_row_of_an_undone_operation_the_same_way_the_app_finds_no_file_to_delete() {
            let undone = entry(&json!({ "undone": 1, "size": 0 }));
            let outcome =
                plan(&context(undo_with(vec![undone])), &with_args(json!({ "operation": "op-1" }), &json!({})));
            assert_eq!(steps_of(&outcome).len(), 1);
        }

        #[test]
        fn closes_the_details_of_the_expanded_row_it_removes() {
            let undo = UndoState { expanded: Some(OperationId::from("op-1")), ..undo_with(vec![entry(&json!({}))]) };
            let after = reduce_undo(undo, &UndoEvent::Removed { operations: vec![OperationId::from("op-1")] });
            assert_eq!(after.expanded, None);
            assert!(after.entries.is_empty());
        }

        #[test]
        fn counts_one_operation_less_and_the_space_of_its_file_less_in_the_summary() {
            let entries = vec![entry(&json!({})), entry(&json!({ "id": "op-2", "size": 1024 }))];
            let settings = app_state_with(undo_with(vec![]), &[]).settings;
            let now = at(&[2026, 11, 19, 14]);
            let summary = |undo: &UndoState| {
                view(&ShowState { undo, connections: &[], settings: &settings, now, zone: ROME })
                    .unwrap()
                    .toolbar
                    .summary
                    .text
            };
            let before = summary(&undo_with(entries.clone()));
            let undo =
                reduce_undo(undo_with(entries), &UndoEvent::Removed { operations: vec![OperationId::from("op-1")] });
            assert_eq!(before, "2 operations · 3.0 KB of 100 MB");
            assert_eq!(summary(&undo), "1 operation · 1.0 KB of 100 MB");
        }

        #[test]
        fn does_nothing_for_an_operation_no_longer_in_the_history() {
            let outcome = plan(&context(undo_with(vec![])), &with_args(json!({ "operation": "op-9" }), &json!({})));
            assert!(step_texts(&outcome).is_empty());
        }
    }
}
