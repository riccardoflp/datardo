//! Ported from `src/features/user/create-role.ts`
//! Feature: user.create-role
//!
//! Creates a custom role from the dialog **New role**: one step, `db.getSiblingDB("shop").runCommand({ createRole:
//! "reader", privileges: [{ resource: { db: "shop", collection: "orders" }, actions: ["find"] }], roles: ["read"] })`.
//! Empty **Privileges** are sent as `privileges: []`, no inherited roles as `roles: []`. Started with `{ connection,
//! database }`, the database chosen in the page (`null` with **All databases**). Ported from Mongoster's `saveRole` and
//! `openRoleForm`.

use crate::user::role_reference::role_arguments;
use crate::user::text;
use crate::user::types::{RoleRef, UserPlace, answer_text, connection_place, role_key, roles_of};
use crate::user::write::plan::{WritePlan, command_step, notify_success, refused_read_only, write_plan};
use crate::user::write::role_form::{PrivilegesProblem, RoleFormStart, TypedPrivileges, privileges_of, role_question};
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, ask, refuse, run};
use datardo_shared::json::Json;
use datardo_shared::text_units::js_trim;
use serde_json::json;

/// Feature: user.create-role — the dialog, then the plan of `createRole`.
///
/// # Errors
/// When it is started on no connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let page = connection_place(context, answers)?;
    if let Some(refused) = refused_read_only(&page, "user.create-role/read-only") {
        return Ok(refused);
    }
    let starting_database = if page.database.is_empty() { "admin".to_owned() } else { page.database.clone() };
    let Some(typed_name) = answer_text(answers, "name") else {
        return Ok(ask(role_question(RoleFormStart {
            connection: page.connection.clone(),
            title: text::create_role::TITLE.to_owned(),
            button: text::create_role::BUTTON.to_owned(),
            name: String::new(),
            database: starting_database,
            privileges: String::new(),
            inherits: String::new(),
        })));
    };
    let name = js_trim(typed_name);
    if name.is_empty() {
        return Ok(refuse("user.create-role/no-name", text::create_role::EMPTY_NAME));
    }
    let privileges = match privileges_of(answer_text(answers, "privileges").unwrap_or(""), context.now) {
        TypedPrivileges::Privileges(privileges) => privileges,
        TypedPrivileges::Problem { reason: PrivilegesProblem::Privileges, message } => {
            return Ok(refuse("user.create-role/privileges", message));
        }
        TypedPrivileges::Problem { reason: PrivilegesProblem::NotAList, message } => {
            return Ok(refuse("user.create-role/not-a-list", message));
        }
    };
    let typed_database = answer_text(answers, "database").map_or("", js_trim);
    let database = if typed_database.is_empty() { starting_database } else { typed_database.to_owned() };
    let place = UserPlace { database: database.clone(), ..page };
    let roles = roles_of(answers.get("inherits").unwrap_or(&Json::Null), &database);
    let role = role_key(&RoleRef::new(name, &database));
    Ok(run(write_plan(
        &place,
        WritePlan {
            title: text::create_role::plan(&role),
            steps: vec![command_step(
                &place,
                json!({ "createRole": name, "privileges": privileges, "roles": role_arguments(&roles, &database) }),
            )],
            danger: Danger::None,
            cannot_undo: text::create_role::UNDO.to_owned(),
            done: notify_success(text::create_role::created(&role), vec![]),
        },
    )))
}

/// The feature, as the runner starts it.
pub const CREATE_ROLE: OperationFeature = OperationFeature { id: "user.create-role", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_create_role {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::user::testing::{
            assert_typescript_outcomes, context_on, context_with, defaults_of, local_id, plan_of, production,
            question_of, refusal_of, sent_command, started, step_texts,
        };

        const ORDERS: &str = "[{ resource: { db: \"shop\", collection: \"orders\" }, actions: [\"find\"] }]";

        fn create_with(answers: Json) -> Decided<Outcome> {
            plan(
                &context_on("user.create-role"),
                &started(json!({ "connection": local_id(), "database": "shop" }), answers),
            )
        }

        #[test]
        fn starts_with_the_database_chosen_and_nothing_else() {
            let question = question_of(create_with(json!({})));
            assert_eq!(question.title, "New role");
            assert_eq!(
                defaults_of(&question),
                vec![
                    ("name".to_owned(), json!("")),
                    ("database".to_owned(), json!("shop")),
                    ("privileges".to_owned(), json!("")),
                    ("inherits".to_owned(), json!("")),
                ]
            );
        }

        #[test]
        fn sends_create_role_to_shop_with_the_privileges_typed_and_the_role_inherited() {
            let plan = plan_of(create_with(json!({
                "name": "reader",
                "database": "shop",
                "privileges": ORDERS,
                "inherits": [{ "role": "read", "db": "shop" }],
            })));
            assert_eq!(
                sent_command(&plan),
                json!({
                    "database": "shop",
                    "command": {
                        "createRole": "reader",
                        "privileges": [{ "resource": { "db": "shop", "collection": "orders" }, "actions": ["find"] }],
                        "roles": ["read"],
                    },
                })
            );
            assert_eq!(
                step_texts(&plan),
                vec![
                    "db.getSiblingDB(\"shop\").runCommand({ createRole: \"reader\", privileges: [{ resource: { db: \"shop\", collection: \"orders\" }, actions: [\"find\"] }], roles: [\"read\"] })",
                ]
            );
            assert_match(&plan.after[0], &json!({ "text": "Created the role reader@shop." }));
        }

        #[test]
        fn sends_privileges_when_the_field_is_empty() {
            let plan = plan_of(create_with(json!({ "name": "reader", "privileges": "  ", "inherits": "read" })));
            assert_eq!(
                sent_command(&plan)["command"],
                json!({ "createRole": "reader", "privileges": [], "roles": ["read"] })
            );
        }

        #[test]
        fn refuses_a_privilege_without_its_brackets_and_privileges_the_parser_cannot_read() {
            assert_eq!(
                refusal_of(create_with(json!({
                    "name": "reader",
                    "privileges": "{ resource: { db: \"shop\", collection: \"\" }, actions: [\"find\"] }",
                }))),
                (
                    "user.create-role/not-a-list".to_owned(),
                    "Privileges must be an array: [{ resource: { db: \"shop\", collection: \"\" }, actions: [\"find\"] }]"
                        .to_owned()
                )
            );
            let (code, message) = refusal_of(create_with(json!({ "name": "reader", "privileges": "[{ resource: " })));
            assert_eq!(code, "user.create-role/privileges");
            assert!(message.strip_prefix("Privileges: ").is_some_and(|rest| !rest.is_empty()), "{message}");
        }

        #[test]
        fn sends_a_role_inherited_from_admin_as_a_role_and_a_database() {
            let plan = plan_of(create_with(json!({ "name": "reader", "inherits": "clusterMonitor@admin" })));
            assert_match(
                &sent_command(&plan)["command"],
                &json!({ "roles": [{ "role": "clusterMonitor", "db": "admin" }] }),
            );
        }

        #[test]
        fn refuses_an_empty_name() {
            assert_eq!(refusal_of(create_with(json!({ "name": " " }))).0, "user.create-role/no-name");
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let outcome = plan(
                &context_with("user.create-role", production()),
                &started(json!({ "connection": local_id(), "database": "shop" }), json!({})),
            );
            assert_eq!(refusal_of(outcome).0, "user.create-role/read-only");
        }

        #[test]
        fn returns_what_typescript_returns() {
            assert_typescript_outcomes("user.create-role", plan);
        }
    }
}
