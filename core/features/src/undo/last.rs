//! Ported from `src/features/undo/last.ts`
//! Feature: undo.last — undoes the newest operation that isn't undone yet, without opening the page.

use super::revert::plan as revert;
use super::state::history::{UndoState, undo_of};
use super::text::revert_text;
use super::types::UndoEntry;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse};
use serde_json::json;

/// The newest operation of any connection and engine that isn't undone, which may be an `Undo: …` (a redo).
#[must_use]
pub fn last_operation(undo: &UndoState) -> Option<&UndoEntry> {
    undo.entries.iter().find(|each| each.undone.is_none())
}

/// Feature: undo.last — the plan, questions and refusals of `undo.revert` for that operation; with none left,
/// *Nothing to undo: the undo history is empty.*
///
/// # Errors
/// Those of `undo.revert`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(last) = last_operation(undo_of(&context.state)) else {
        return Ok(refuse("undo.last/empty", revert_text::EMPTY));
    };
    let mut answers = answers.clone();
    answers.insert("args".to_owned(), json!({ "operation": last.id }));
    revert(context, &answers)
}

/// Feature: undo.last.
pub const LAST: OperationFeature = OperationFeature { id: "undo.last", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::reads::operation::OPERATION_READ;
    use crate::undo::testing::{
        NOW, app_state_with, assert_json, assert_match, cache, changed, context_of, entry, key_entry, local,
        outcome_of, undo_with,
    };
    use datardo_shared::state::undo::initial_undo_state;
    use datardo_shared::target::Target;

    fn context(undo: UndoState) -> Context {
        context_of("undo.last", app_state_with(undo, &[local(), cache()]), NOW, Target::App)
    }

    mod undo_last {
        use super::*;

        #[test]
        fn undoes_the_newest_operation_of_any_connection_and_engine_that_is_not_undone_which_may_be_an_undo() {
            let redo = key_entry(&json!({ "id": "op-3", "title": "Undo: Delete the key orders:42" }));
            let undone = entry(&json!({ "id": "op-2", "undone": 1, "size": 0 }));
            let undo = undo_with(vec![undone, redo.clone(), entry(&json!({}))]);
            assert_eq!(last_operation(&undo), Some(&redo));
            assert_match(
                &outcome_of(plan(&context(undo), &Answers::new())),
                &json!({
                    "kind": "read",
                    "need": { "key": "operation", "read": OPERATION_READ, "args": { "operation": "op-3" } },
                }),
            );
        }

        #[test]
        fn works_from_go_to_whatever_tab_is_active() {
            let state = app_state_with(undo_with(vec![entry(&json!({}))]), &[local(), cache()]);
            let context = context_of("undo.last", state, NOW, Target::Connection { connection: "c-cache".into() });
            assert!(matches!(outcome_of(plan(&context, &Answers::new())), Outcome::Read { .. }));
        }

        #[test]
        fn says_there_is_nothing_to_undo_when_every_operation_is_undone_or_none() {
            let empty = json!({
                "kind": "refuse",
                "code": "undo.last/empty",
                "message": "Nothing to undo: the undo history is empty.",
            });
            assert_json(&outcome_of(plan(&context(initial_undo_state()), &Answers::new())), &empty);
            let undone = undo_with(vec![entry(&json!({ "undone": 1 }))]);
            assert_json(&outcome_of(plan(&context(undone), &Answers::new())), &empty);
        }

        #[test]
        fn says_the_read_only_message_and_undoes_nothing_on_a_connection_made_read_only_since_also_the_next_time() {
            let connections = [changed(&local(), &json!({ "readOnly": true })), cache()];
            let state = app_state_with(undo_with(vec![entry(&json!({}))]), &connections);
            let context = context_of("undo.last", state, NOW, Target::App);
            let refusal = json!({
                "kind": "refuse",
                "code": "undo.revert/read-only",
                "message": "The connection Local is read-only: nothing can be undone through it.",
            });
            assert_json(&outcome_of(plan(&context, &Answers::new())), &refusal);
            assert_json(&outcome_of(plan(&context, &Answers::new())), &refusal);
        }
    }
}
