//! Ported from `src/features/connection/read-only.ts`
//! Feature: connection.read-only — turns on the safeguard that makes Datardo refuse every write through the
//! connection.

use super::text::plan_text;
use super::types::{app_step, nothing_to_do, plan_that_cannot_undo, target_connection};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Step};
use serde_json::json;

/// Feature: connection.read-only — `make <name> read-only`, with no confirmation: it only takes rights away.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_connection(context) else {
        return Ok(nothing_to_do("Make read-only", plan_text::CANNOT_UNDO_READ_ONLY));
    };
    let title = format!("Make {} read-only", connection.saved.name);
    if connection.saved.read_only {
        return Ok(nothing_to_do(&title, plan_text::CANNOT_UNDO_READ_ONLY));
    }
    let step = app_step(
        "connection.set-read-only",
        json!({ "connection": connection.saved.id, "readOnly": true }),
        plan_text::make_read_only(&connection.saved.name),
    );
    Ok(plan_that_cannot_undo(title, vec![Step::App(step)], NO_DANGER, plan_text::CANNOT_UNDO_READ_ONLY))
}

/// Feature: connection.read-only.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.read-only", plan };

#[cfg(test)]
mod connection_read_only {
    use super::*;
    use crate::connection::testing::{answers, assert_match, context_of, decided, mongo_connection, on, state_of};
    use serde_json::json;

    #[test]
    fn plans_make_name_read_only_with_no_confirmation() {
        let local = mongo_connection(&json!({}));
        let context = context_of("connection.read-only", state_of(std::slice::from_ref(&local)), on(&local));
        assert_match(
            &decided(plan(&context, &answers(json!({})))),
            &json!({
                "kind": "run",
                "plan": {
                    "steps": [{
                        "kind": "app",
                        "action": "connection.set-read-only",
                        "args": { "connection": "c-local", "readOnly": true },
                        "text": "make Local read-only",
                    }],
                    "danger": { "kind": "none" },
                },
            }),
        );
    }

    #[test]
    fn does_nothing_on_a_connection_that_is_read_only_already() {
        let local = mongo_connection(&json!({ "readOnly": true }));
        let context = context_of("connection.read-only", state_of(std::slice::from_ref(&local)), on(&local));
        let outcome = decided(plan(&context, &answers(json!({}))));
        assert_eq!(outcome["plan"]["steps"], json!([]));
    }
}
