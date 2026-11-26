//! Ported from `src/features/user/grant-role.ts`
//! Feature: user.grant-role
//!
//! Grants a role to a user from the inspector's **Grant**: one step, `db.getSiblingDB("shop").runCommand({
//! grantRolesToUser: "app", roles: ["read"] })`, or `roles: [{ role: "read", db: "reporting" }]` for a role of another
//! database (`user.role-reference`). Started with `{ connection, database, user, role, roleDatabase }`: the role is the
//! text of the inspector's field (or `{ role, db }`), and `roleDatabase` the database beside it, the user's when absent.
//! Ported from Mongoster's `grantRoles`.

use crate::user::role_reference::role_argument;
use crate::user::text;
use crate::user::types::{UserRef, required_place, required_text, role_key, role_of, start_args, text_of, user_key};
use crate::user::write::plan::{WritePlan, command_step, notify_success, refused_read_only, write_plan};
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::json::Json;
use datardo_shared::text_units::js_trim;
use serde_json::json;

/// Feature: user.grant-role — the plan of `grantRolesToUser`; an empty field sends nothing.
///
/// # Errors
/// When it is started on no database of a connection, or without the user.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_read_only(&place, "user.grant-role/read-only") {
        return Ok(refused);
    }
    let name = required_text(context, answers, "user")?;
    let args = start_args(answers);
    let typed_database = text_of(&args, "roleDatabase").map_or("", js_trim);
    let role_database = if typed_database.is_empty() { place.database.as_str() } else { typed_database };
    let Some(role) = role_of(args.get("role").unwrap_or(&Json::Null), role_database) else {
        return Ok(refuse("user.grant-role/no-role", text::grant::NO_ROLE));
    };
    let user = user_key(&UserRef { user: name.clone(), db: place.database.clone() });
    let whole = role_key(&role);
    Ok(run(write_plan(
        &place,
        WritePlan {
            title: text::grant::plan(&whole, &user),
            steps: vec![command_step(
                &place,
                json!({ "grantRolesToUser": name, "roles": [role_argument(&role, &place.database)] }),
            )],
            danger: Danger::None,
            cannot_undo: text::grant::UNDO.to_owned(),
            done: notify_success(text::grant::granted(&whole, &user), vec![]),
        },
    )))
}

/// The feature, as the runner starts it.
pub const GRANT_ROLE: OperationFeature = OperationFeature { id: "user.grant-role", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_grant_role {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::user::testing::{
            assert_typescript_outcomes, context_on, context_with, local_id, on_shop, plan_of, production, refusal_of,
            sent_command, started,
        };

        fn grant(role: &str, role_database: Option<&str>) -> Decided<Outcome> {
            let mut args = on_shop(json!({ "user": "app", "role": role }));
            if let Some(role_database) = role_database {
                args["roleDatabase"] = json!(role_database);
            }
            plan(&context_on("user.grant-role"), &started(args, json!({})))
        }

        #[test]
        fn sends_read_in_shop_as_its_name_and_read_in_reporting_as_a_role_and_a_database() {
            assert_eq!(
                sent_command(&plan_of(grant("read", Some("shop")))),
                json!({ "database": "shop", "command": { "grantRolesToUser": "app", "roles": ["read"] } })
            );
            let plan = plan_of(grant("read", Some("reporting")));
            assert_eq!(
                sent_command(&plan)["command"],
                json!({ "grantRolesToUser": "app", "roles": [{ "role": "read", "db": "reporting" }] })
            );
            assert_match(&plan.after[0], &json!({ "text": "Granted read@reporting to app@shop." }));
        }

        #[test]
        fn sends_nothing_with_an_empty_field() {
            assert_eq!(refusal_of(grant("  ", None)).0, "user.grant-role/no-role");
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let args = json!({ "connection": local_id(), "database": "shop", "user": "app", "role": "read" });
            let outcome = plan(&context_with("user.grant-role", production()), &started(args, json!({})));
            assert_eq!(refusal_of(outcome).0, "user.grant-role/read-only");
        }

        #[test]
        fn returns_what_typescript_returns() {
            assert_typescript_outcomes("user.grant-role", plan);
        }
    }
}
