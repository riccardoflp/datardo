//! Ported from `src/features/connection/duplicate.ts`
//! Feature: connection.duplicate — saves a copy of a connection, with everything it has, under a new name. The main
//! process copies the secrets inside the secret storage: the window never receives them.

use super::save::new_connection_id;
use super::text::{organize_text, plan_text};
use super::types::{app_step, connections_of, nothing_to_do, numbered_name, plan_that_cannot_undo, target_or_current};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, NotificationAction, OperationFeature, Outcome, Step,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::HashSet;

/// Feature: connection.duplicate — `save the connection <name> (2)`, then a notification with **Edit connection…**.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_or_current(context) else {
        return Ok(nothing_to_do("Duplicate connection", organize_text::CANNOT_UNDO_DUPLICATE));
    };
    let saved = &connections_of(&context.state).saved;
    let names: HashSet<String> = saved.iter().map(|each| each.saved.name.clone()).collect();
    let name = numbered_name(&connection.saved.name, &names);
    let taken: Vec<&str> = saved.iter().map(|each| each.saved.id.as_str()).collect();
    let id = new_connection_id(context.now, &taken);
    let step = app_step(
        "connection.duplicate",
        json!({ "connection": connection.saved.id, "copy": id, "name": name }),
        plan_text::save_connection(&name),
    );
    let mut outcome = plan_that_cannot_undo(
        organize_text::duplicate_title(&connection.saved.name),
        vec![Step::App(step)],
        NO_DANGER,
        organize_text::CANNOT_UNDO_DUPLICATE,
    );
    if let Outcome::Run { plan } = &mut outcome {
        plan.after.push(After::Notify {
            level: Level::Success,
            text: organize_text::added(&name),
            actions: Some(vec![NotificationAction {
                label: organize_text::EDIT.to_owned(),
                element: None,
                feature: FeatureId::from("connection.edit"),
                target: Target::Connection { connection: id },
                args: None,
            }]),
            details: None,
            element: None,
        });
    }
    Ok(outcome)
}

/// Feature: connection.duplicate.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.duplicate", plan };

#[cfg(test)]
mod connection_duplicate {
    use super::*;
    use crate::connection::testing::{
        answers, assert_match, context_of, decided, mongo_connection, on, plan_of, state_of,
    };
    use datardo_shared::connection::ConnectionView;
    use serde_json::json;

    fn planned(saved: &[ConnectionView]) -> serde_json::Value {
        let local = mongo_connection(&json!({}));
        plan_of(&decided(plan(&context_of("connection.duplicate", state_of(saved), on(&local)), &answers(json!({})))))
    }

    #[test]
    fn saves_local_2_then_local_3_when_that_name_is_taken() {
        let local = mongo_connection(&json!({}));
        let first = planned(std::slice::from_ref(&local));
        assert_match(
            &first["steps"][0],
            &json!({ "action": "connection.duplicate", "args": { "connection": "c-local", "name": "Local (2)" } }),
        );
        let taken = mongo_connection(&json!({ "id": "c-two", "name": "Local (2)" }));
        let second = planned(&[local, taken]);
        assert_match(&second["steps"][0], &json!({ "args": { "name": "Local (3)" } }));
    }

    #[test]
    fn gives_the_copy_a_new_id_and_offers_to_edit_it() {
        let plan = planned(&[mongo_connection(&json!({}))]);
        let copy = plan["steps"][0]["args"]["copy"].clone();
        assert_ne!(copy, "c-local");
        assert_match(
            &plan["after"][0],
            &json!({
                "kind": "notify",
                "text": "Connection Local (2) added",
                "actions": [{ "label": "Edit connection…", "feature": "connection.edit", "target": { "connection": copy } }],
            }),
        );
    }
}
