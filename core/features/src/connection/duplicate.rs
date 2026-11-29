//! Ported from `src/features/connection/duplicate.ts`
//! Feature: connection.duplicate — saves a copy of a connection, with everything it has, under a new name, in its own
//! folder: what **Copy** then **Paste** on the connection do (`connection.paste`), without touching the clipboard. The
//! core copies the secrets inside the secret storage: the window never receives them.

use super::paste::{copy_step, new_copy};
use super::text::organize_text;
use super::types::{nothing_to_do, plan_that_cannot_undo, target_or_current};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, NotificationAction, OperationFeature, Outcome,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::target::Target;

/// Feature: connection.duplicate — `save the connection <name> copy`, then a notification with **Edit connection…**.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_or_current(context) else {
        return Ok(nothing_to_do("Duplicate connection", organize_text::CANNOT_UNDO_DUPLICATE));
    };
    let (name, id) = new_copy(context, connection);
    let step = copy_step(connection, &id, &name, connection.saved.folder.as_deref());
    let mut outcome = plan_that_cannot_undo(
        organize_text::duplicate_title(&connection.saved.name),
        vec![step],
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
    fn saves_local_copy_then_local_copy_2_then_local_copy_3_the_names_paste_gives() {
        let local = mongo_connection(&json!({ "folder": "Work" }));
        let first = planned(std::slice::from_ref(&local));
        assert_match(
            &first["steps"][0],
            &json!({
                "action": "connection.duplicate",
                "text": "save the connection Local copy",
                "args": { "connection": "c-local", "name": "Local copy", "folder": "Work" },
            }),
        );
        let taken = mongo_connection(&json!({ "id": "c-two", "name": "Local copy" }));
        let second = planned(&[local.clone(), taken.clone()]);
        assert_match(&second["steps"][0], &json!({ "args": { "name": "Local copy 2" } }));
        let more = mongo_connection(&json!({ "id": "c-three", "name": "Local copy 2" }));
        let third = planned(&[local, taken, more]);
        assert_match(&third["steps"][0], &json!({ "args": { "name": "Local copy 3" } }));
    }

    #[test]
    fn leaves_the_clipboard_as_it_was() {
        let plan = planned(&[mongo_connection(&json!({}))]);
        assert!(!plan.to_string().contains("clipboard"));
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
                "text": "Connection Local copy added",
                "actions": [{ "label": "Edit connection…", "feature": "connection.edit", "target": { "connection": copy } }],
            }),
        );
    }
}
