//! Ported from `src/features/user/delete-role.ts`
//! Feature: user.delete-role
//!
//! Deletes a custom role after a confirmation: one step, `db.getSiblingDB("shop").runCommand({ dropRole: "reader" })`.
//! The users and roles that had it lose its privileges, and the server forgets who had it. A built-in role is refused
//! before anything is asked. Started with `{ connection, database, role, builtIn }`. Ported from Mongoster's
//! `dropRole`.

use crate::user::role_reference::is_built_in_role;
use crate::user::text;
use crate::user::types::{RoleRef, required_place, required_text, role_key, start_args};
use crate::user::write::plan::{WritePlan, command_step, notify_success, refused_read_only, write_plan};
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::json::Json;
use serde_json::json;

/// Feature: user.delete-role — the confirmed plan of `dropRole`.
///
/// # Errors
/// When it is started on no database of a connection, or without the role.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_read_only(&place, "user.delete-role/read-only") {
        return Ok(refused);
    }
    let name = required_text(context, answers, "role")?;
    let reference = RoleRef::new(&name, &place.database);
    if start_args(answers).get("builtIn") == Some(&Json::Bool(true)) || is_built_in_role(&reference) {
        return Ok(refuse("user.delete-role/built-in", text::edit_role::BUILT_IN));
    }
    let role = role_key(&reference);
    Ok(run(write_plan(
        &place,
        WritePlan {
            title: text::delete_role::plan(&role),
            steps: vec![command_step(&place, json!({ "dropRole": name }))],
            danger: Danger::Confirm {
                text: format!("{}\n{}", text::delete_role::question(&role), text::delete_role::DETAIL),
                button: text::delete_role::BUTTON.to_owned(),
            },
            cannot_undo: text::delete_role::UNDO.to_owned(),
            done: notify_success(text::delete_role::deleted(&role), vec![]),
        },
    )))
}

/// The feature, as the runner starts it.
pub const DELETE_ROLE: OperationFeature = OperationFeature { id: "user.delete-role", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_delete_role {
        use super::super::*;
        use crate::user::testing::{
            assert_typescript_outcomes, context_on, context_with, local_id, on_shop, plan_of, production, refusal_of,
            sent_command, started,
        };
        use datardo_shared::feature::After;
        use datardo_shared::json::to_json;

        #[test]
        fn asks_delete_the_role_reader_shop_and_sends_drop_role_to_shop() {
            let plan = plan_of(plan(
                &context_on("user.delete-role"),
                &started(on_shop(json!({ "role": "reader" })), json!({})),
            ));
            assert_eq!(
                to_json(&plan.danger),
                json!({
                    "kind": "confirm",
                    "text": "Delete the role reader@shop?\nThe users and roles that have it lose its privileges. This can't be undone.",
                    "button": "Delete",
                })
            );
            assert_eq!(sent_command(&plan), json!({ "database": "shop", "command": { "dropRole": "reader" } }));
            assert!(plan.after.contains(&After::Refresh { connection: Some(local_id().into()) }));
        }

        #[test]
        fn refuses_a_built_in_role() {
            let args = json!({ "connection": local_id(), "database": "admin", "role": "root" });
            assert_eq!(
                refusal_of(plan(&context_on("user.delete-role"), &started(args, json!({})))),
                ("user.delete-role/built-in".to_owned(), "Built-in roles can't be changed.".to_owned())
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let outcome = plan(
                &context_with("user.delete-role", production()),
                &started(json!({ "connection": local_id(), "database": "shop", "role": "reader" }), json!({})),
            );
            assert_eq!(refusal_of(outcome).0, "user.delete-role/read-only");
        }

        #[test]
        fn returns_what_typescript_returns() {
            assert_typescript_outcomes("user.delete-role", plan);
        }
    }
}
