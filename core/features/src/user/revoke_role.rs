//! Ported from `src/features/user/revoke-role.ts`
//! Feature: user.revoke-role
//!
//! Revokes a role from a user, from `✕` on its chip in the inspector, after a confirmation: one step,
//! `db.getSiblingDB("shop").runCommand({ revokeRolesFromUser: "app", roles: [{ role: "read", db: "reporting" }] })`.
//! `user.signed-in` is read first, so that the confirmation warns when the connection signs in as that user. Started
//! with `{ connection, database, user, role }`, the role as `{ role, db }` or written whole. Ported from Mongoster's
//! `revokeRole`.

use crate::user::role_reference::role_argument;
use crate::user::signed_in::signed_in_of;
use crate::user::text;
use crate::user::types::{
    UserRef, is_signed_in_as, required_place, required_text, role_key, role_of, start_args, user_key,
};
use crate::user::write::plan::{WritePlan, command_step, notify_success, refused_read_only, write_plan};
use datardo_shared::feature::{Answers, Context, Danger, Decided, Failure, OperationFeature, Outcome, need_read, run};
use datardo_shared::json::Json;
use serde_json::json;

/// Feature: user.revoke-role — `user.signed-in`, then the confirmed plan of `revokeRolesFromUser`.
///
/// # Errors
/// When it is started on no database of a connection, without the user, or without the role of a chip.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_read_only(&place, "user.revoke-role/read-only") {
        return Ok(refused);
    }
    let name = required_text(context, answers, "user")?;
    let Some(role) = role_of(start_args(answers).get("role").unwrap_or(&Json::Null), &place.database) else {
        return Err(Failure::new("user.revoke-role is started with the role of a chip."));
    };
    let Some(signed_in) = answers.get("signedIn") else {
        return Ok(need_read("signedIn", "user.signed-in", json!({ "connection": place.connection })));
    };
    let reference = UserRef { user: name.clone(), db: place.database.clone() };
    let own = is_signed_in_as(signed_in_of(signed_in).as_ref(), &reference);
    let user = user_key(&reference);
    let whole = role_key(&role);
    let loses = if own { text::revoke::OWN_LOSES } else { text::revoke::LOSES };
    Ok(run(write_plan(
        &place,
        WritePlan {
            title: text::revoke::plan(&whole, &user),
            steps: vec![command_step(
                &place,
                json!({ "revokeRolesFromUser": name, "roles": [role_argument(&role, &place.database)] }),
            )],
            danger: Danger::Confirm {
                text: format!("{}\n{loses}", text::revoke::question(&whole, &user)),
                button: text::revoke::BUTTON.to_owned(),
            },
            cannot_undo: text::revoke::UNDO.to_owned(),
            done: notify_success(text::revoke::revoked(&whole, &user), vec![]),
        },
    )))
}

/// The feature, as the runner starts it.
pub const REVOKE_ROLE: OperationFeature = OperationFeature { id: "user.revoke-role", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_revoke_role {
        use super::super::*;
        use crate::user::testing::{
            assert_typescript_outcomes, context_on, context_with, not_signed_in, on_shop, plan_of, production,
            refusal_of, sent_command, signed_in_as_app, started,
        };
        use datardo_shared::json::to_json;

        fn args() -> Json {
            on_shop(json!({ "user": "app", "role": { "role": "read", "db": "reporting" } }))
        }

        #[test]
        fn asks_revoke_read_reporting_from_app_shop_and_sends_revoke_roles_from_user_to_shop() {
            let plan = plan_of(plan(
                &context_on("user.revoke-role"),
                &started(args(), json!({ "signedIn": not_signed_in() })),
            ));
            assert_eq!(
                to_json(&plan.danger),
                json!({
                    "kind": "confirm",
                    "text": "Revoke read@reporting from app@shop?\nThe user loses the privileges of the role.",
                    "button": "Revoke",
                })
            );
            assert_eq!(
                sent_command(&plan),
                json!({
                    "database": "shop",
                    "command": { "revokeRolesFromUser": "app", "roles": [{ "role": "read", "db": "reporting" }] },
                })
            );
            let undo = to_json(&plan.undo);
            assert!(undo["cannot"].as_str().unwrap().starts_with("It cannot be undone from the undo history"));
            assert_eq!(undo.as_object().unwrap().len(), 1);
        }

        #[test]
        fn warns_when_the_connection_signs_in_as_that_user() {
            let plan = plan_of(plan(
                &context_on("user.revoke-role"),
                &started(args(), json!({ "signedIn": signed_in_as_app() })),
            ));
            assert!(to_json(&plan.danger)["text"].as_str().unwrap().contains("it may lose access."));
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let outcome = plan(&context_with("user.revoke-role", production()), &started(args(), json!({})));
            assert_eq!(refusal_of(outcome).0, "user.revoke-role/read-only");
        }

        #[test]
        fn returns_what_typescript_returns() {
            assert_typescript_outcomes("user.revoke-role", plan);
        }
    }
}
