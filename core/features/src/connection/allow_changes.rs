//! Ported from `src/features/connection/allow-changes.ts`
//! Feature: connection.allow-changes — turns the read-only safeguard off, after a confirmation.

use super::text::plan_text;
use super::types::{app_step, nothing_to_do, plan_that_cannot_undo, target_connection};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, Step};
use serde_json::json;

/// The confirmation: what can then be modified, for the engine of the connection, and the button **Allow changes**.
#[must_use]
pub fn allow_changes_danger(connection: &ConnectionView) -> Danger {
    Danger::Confirm {
        text: if connection.saved.engine == EngineName::Mongodb {
            plan_text::ALLOW_CHANGES_MONGO
        } else {
            plan_text::ALLOW_CHANGES_REDIS
        }
        .to_owned(),
        button: plan_text::ALLOW_CHANGES_BUTTON.to_owned(),
    }
}

/// Feature: connection.allow-changes — `allow changes through <name>`, confirmed, on a read-only connection.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_connection(context) else {
        return Ok(nothing_to_do("Allow changes", plan_text::CANNOT_UNDO_ALLOW_CHANGES));
    };
    let title = plan_text::allow_changes_question(&connection.saved.name);
    if !connection.saved.read_only {
        return Ok(nothing_to_do(&title, plan_text::CANNOT_UNDO_ALLOW_CHANGES));
    }
    let step = app_step(
        "connection.set-read-only",
        json!({ "connection": connection.saved.id, "readOnly": false }),
        plan_text::allow_changes(&connection.saved.name),
    );
    Ok(plan_that_cannot_undo(
        title,
        vec![Step::App(step)],
        allow_changes_danger(connection),
        plan_text::CANNOT_UNDO_ALLOW_CHANGES,
    ))
}

/// Feature: connection.allow-changes.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.allow-changes", plan };

#[cfg(test)]
mod connection_allow_changes {
    use super::*;
    use crate::connection::testing::{
        answers, assert_match, context_of, decided, mongo_connection, on, redis_connection, state_of,
    };
    use serde_json::json;

    #[test]
    fn confirms_what_can_then_be_modified_for_each_engine_with_the_button_allow_changes() {
        let local = mongo_connection(&json!({ "readOnly": true }));
        let context = context_of("connection.allow-changes", state_of(std::slice::from_ref(&local)), on(&local));
        assert_match(
            &decided(plan(&context, &answers(json!({})))),
            &json!({
                "kind": "run",
                "plan": {
                    "title": "Allow changes through Local?",
                    "steps": [{ "args": { "connection": "c-local", "readOnly": false }, "text": "allow changes through Local" }],
                    "danger": {
                        "kind": "confirm",
                        "text": "Documents, indexes, collections and databases can then be modified from Datardo.",
                        "button": "Allow changes",
                    },
                },
            }),
        );
        let cache = redis_connection(&json!({ "readOnly": true }));
        let context = context_of("connection.allow-changes", state_of(std::slice::from_ref(&cache)), on(&cache));
        assert_match(
            &decided(plan(&context, &answers(json!({})))),
            &json!({ "plan": { "danger": { "text": "Keys and their values can then be modified from Datardo." } } }),
        );
    }

    #[test]
    fn does_nothing_on_a_connection_that_is_not_read_only() {
        let local = mongo_connection(&json!({}));
        let context = context_of("connection.allow-changes", state_of(std::slice::from_ref(&local)), on(&local));
        let outcome = decided(plan(&context, &answers(json!({}))));
        assert_eq!(outcome["plan"]["steps"], json!([]));
    }
}
