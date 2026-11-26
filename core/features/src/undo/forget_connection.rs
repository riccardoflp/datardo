//! Ported from `src/features/undo/forget-connection.ts`
//! Feature: undo.forget-connection — when a connection is removed, its recorded operations are deleted with it, since
//! they could no longer be undone.

use super::state::history::undo_of;
use super::text::remove_text;
use super::types::app_step;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use serde_json::json;

/// How many operations of the undo history are on the connection: what `connection.remove` counts.
#[must_use]
pub fn operation_count(state: &AppState, connection: &ConnectionId) -> usize {
    undo_of(state).entries.iter().filter(|each| &each.connection == connection).count()
}

/// The step `connection.remove` puts in its own plan: `delete the 12 operations of Local from the undo history`; none
/// when the connection has no operation.
#[must_use]
pub fn forget_step(state: &AppState, connection: &ConnectionId, name: &str) -> Option<Step> {
    let count = operation_count(state, connection);
    #[allow(clippy::cast_precision_loss)]
    (count > 0).then(|| {
        app_step(
            "undo.forget-connection",
            json!({ "connection": connection }),
            remove_text::forget_step(count as f64, name),
        )
    })
}

/// Feature: undo.forget-connection — on the connection of the target; no step when it has no operation.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let id = context.target.connection();
    let name = id
        .and_then(|id| saved_connection(&context.state.connections, id))
        .map(|connection| connection.saved.name.clone())
        .unwrap_or_default();
    let step = id.and_then(|id| forget_step(&context.state, id, &name));
    Ok(run(Plan {
        title: remove_text::forget_title(&name),
        steps: step.into_iter().collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: remove_text::CANNOT_UNDO_CLEAR.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// Feature: undo.forget-connection.
pub const FORGET_CONNECTION: OperationFeature = OperationFeature { id: "undo.forget-connection", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::state::history::reduce_undo;
    use crate::undo::testing::{
        NOW, app_state_with, assert_json, cache, context_of, entry, key_entry, local, step_texts, undo_with,
    };
    use datardo_shared::state::undo::{UndoEntry, UndoEvent, initial_undo_state};
    use datardo_shared::target::Target;

    fn twelve() -> Vec<UndoEntry> {
        (0..12).map(|index| entry(&json!({ "id": format!("op-{index}") }))).collect()
    }

    fn all() -> Vec<UndoEntry> {
        let mut entries = twelve();
        entries.push(key_entry(&json!({})));
        entries
    }

    fn state() -> AppState {
        app_state_with(undo_with(all()), &[local(), cache()])
    }

    mod undo_forget_connection {
        use super::*;

        #[test]
        fn deletes_every_operation_of_the_removed_connection_and_keeps_those_of_the_others() {
            let step = forget_step(&state(), &"c-local".into(), "Local");
            assert_json(
                &step,
                &json!({
                    "kind": "app",
                    "action": "undo.forget-connection",
                    "args": { "connection": "c-local" },
                    "text": "delete the 12 operations of Local from the undo history",
                }),
            );
            let left = reduce_undo(
                undo_with(all()),
                &UndoEvent::Removed { operations: twelve().into_iter().map(|each| each.id).collect() },
            );
            assert_eq!(left.entries, vec![key_entry(&json!({}))]);
        }

        #[test]
        fn shows_the_step_in_the_confirmation_of_the_removal() {
            let target = Target::Connection { connection: "c-local".into() };
            let context = context_of("undo.forget-connection", state(), NOW, target);
            assert_eq!(
                step_texts(&plan(&context, &Answers::new())),
                ["delete the 12 operations of Local from the undo history"]
            );
        }

        #[test]
        fn deletes_the_operations_on_the_keys_of_a_linked_redis_connection_not_those_on_the_documents() {
            assert_eq!(operation_count(&state(), &"c-cache".into()), 1);
            assert_eq!(
                forget_step(&state(), &"c-cache".into(), "Cache local").map(|step| step.text().to_owned()).as_deref(),
                Some("delete the 1 operation of Cache local from the undo history")
            );
        }

        #[test]
        fn has_no_step_for_a_connection_with_no_operation() {
            let empty = app_state_with(initial_undo_state(), &[local(), cache()]);
            assert_eq!(forget_step(&empty, &"c-local".into(), "Local"), None);
        }
    }
}
