//! Ported from `src/features/user/edit-role.ts`
//! Feature: user.edit-role
//!
//! Replaces the privileges and the inherited roles of a custom role from the dialog **Edit reader@shop**: one step,
//! `db.getSiblingDB("shop").runCommand({ updateRole: "reader", privileges: […], roles: [] })`. Both lists are always
//! sent and each replaces the role's. The role is read first (`user.list-roles` of its database), so that the dialog
//! starts with its own privileges as the server reports them, one per line, and the roles it inherits; its name and
//! database cannot be changed. A built-in role is refused before anything is sent. Started with `{ connection,
//! database, role, builtIn }`. Ported from Mongoster's `saveRole` and `openRoleForm`.

use crate::user::role_reference::{is_built_in_role, role_arguments};
use crate::user::text;
use crate::user::types::{
    Role, RoleRef, UserPlace, answer_text, is_record, required_place, required_text, role_key, roles_of, roles_text,
    start_args,
};
use crate::user::write::plan::{WritePlan, command_step, notify_success, refused_read_only, write_plan};
use crate::user::write::role_form::{
    PrivilegesProblem, RoleFormStart, TypedPrivileges, privileges_of, privileges_text, role_question,
};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, OperationFeature, Outcome, ask, need_read, refuse, run,
};
use datardo_shared::json::Json;
use serde_json::json;

/// The role named, among the roles read (`user.list-roles`'s `{ kind: "roles", roles }`); `None` when it is not there.
#[must_use]
pub fn role_read(read: &Json, name: &str, database: &str) -> Option<Role> {
    if !is_record(read) || read.get("kind").and_then(Json::as_str) != Some("roles") {
        return None;
    }
    read.get("roles")?
        .as_array()?
        .iter()
        .find(|role| {
            role.get("role").and_then(Json::as_str) == Some(name)
                && role.get("db").and_then(Json::as_str) == Some(database)
        })
        .and_then(|role| serde_json::from_value(role.clone()).ok())
}

/// Feature: user.edit-role — the role read, the dialog with what it has, then the plan of `updateRole`.
///
/// # Errors
/// When it is started on no database of a connection, or without the role.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_read_only(&place, "user.edit-role/read-only") {
        return Ok(refused);
    }
    let name = required_text(context, answers, "role")?;
    let whole = role_key(&RoleRef::new(&name, &place.database));
    if start_args(answers).get("builtIn") == Some(&Json::Bool(true))
        || is_built_in_role(&RoleRef::new(&name, &place.database))
    {
        return Ok(refuse("user.edit-role/built-in", text::edit_role::BUILT_IN));
    }
    let Some(read) = answers.get("roles") else {
        return Ok(need_read(
            "roles",
            "user.list-roles",
            json!({ "connection": place.connection, "database": place.database, "builtIn": false, "known": [] }),
        ));
    };
    let Some(role) = role_read(read, &name, &place.database) else {
        return Ok(refuse("user.edit-role/gone", text::edit_role::gone(&whole)));
    };
    if role.is_builtin {
        return Ok(refuse("user.edit-role/built-in", text::edit_role::BUILT_IN));
    }
    if answer_text(answers, "privileges").is_none() {
        return Ok(ask(role_question(RoleFormStart {
            connection: place.connection.clone(),
            title: text::edit_role::title(&whole),
            button: text::edit_role::BUTTON.to_owned(),
            name,
            database: place.database.clone(),
            privileges: privileges_text(&role.privileges),
            inherits: roles_text(&role.roles),
        })));
    }
    Ok(update_plan(context, answers, &place, &name))
}

/// The plan of `updateRole` from what the dialog answered.
fn update_plan(context: &Context, answers: &Answers, place: &UserPlace, name: &str) -> Outcome {
    let whole = role_key(&RoleRef::new(name, &place.database));
    let privileges = match privileges_of(answer_text(answers, "privileges").unwrap_or(""), context.now) {
        TypedPrivileges::Privileges(privileges) => privileges,
        TypedPrivileges::Problem { reason: PrivilegesProblem::Privileges, message } => {
            return refuse("user.edit-role/privileges", message);
        }
        TypedPrivileges::Problem { reason: PrivilegesProblem::NotAList, message } => {
            return refuse("user.edit-role/not-a-list", message);
        }
    };
    let roles = roles_of(answers.get("inherits").unwrap_or(&Json::Null), &place.database);
    run(write_plan(
        place,
        WritePlan {
            title: text::edit_role::plan(&whole),
            steps: vec![command_step(
                place,
                json!({
                    "updateRole": name,
                    "privileges": privileges,
                    "roles": role_arguments(&roles, &place.database),
                }),
            )],
            danger: Danger::None,
            cannot_undo: text::edit_role::UNDO.to_owned(),
            done: notify_success(text::edit_role::updated(&whole), vec![]),
        },
    ))
}

/// The feature, as the runner starts it.
pub const EDIT_ROLE: OperationFeature = OperationFeature { id: "user.edit-role", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_edit_role {
        use super::super::*;
        use crate::user::list_roles::roles_read;
        use crate::user::testing::{
            assert_typescript_outcomes, context_on, context_with, defaults_of, local_id, on_shop, plan_of, production,
            question_of, recorded, refusal_of, sent_command, started,
        };
        use datardo_shared::json::to_json;

        fn shop_roles() -> Json {
            to_json(&roles_read(
                &[recorded("rolesInfo-shop")],
                &json!({ "connection": local_id(), "database": "shop" }),
            ))
        }

        fn edit_with(answers: Json, role: &str) -> Decided<Outcome> {
            plan(&context_on("user.edit-role"), &started(on_shop(json!({ "role": role })), answers))
        }

        #[test]
        fn reads_the_roles_of_its_database_first() {
            assert_eq!(
                to_json(&edit_with(json!({}), "reader").unwrap()),
                json!({
                    "kind": "read",
                    "need": {
                        "key": "roles",
                        "read": "user.list-roles",
                        "args": { "connection": local_id(), "database": "shop", "builtIn": false, "known": [] },
                    },
                })
            );
        }

        #[test]
        fn opens_the_dialog_with_its_privileges_as_text_and_its_inherited_roles_as_rows() {
            let question = question_of(edit_with(json!({ "roles": shop_roles() }), "reader"));
            assert_eq!(question.title, "Edit reader@shop");
            assert_eq!(
                defaults_of(&question),
                vec![
                    ("name".to_owned(), json!("reader")),
                    ("database".to_owned(), json!("shop")),
                    (
                        "privileges".to_owned(),
                        json!("[\n  { resource: { db: \"shop\", collection: \"orders\" }, actions: [\"find\"] }\n]")
                    ),
                    ("inherits".to_owned(), json!("read@shop")),
                ]
            );
        }

        #[test]
        fn sends_update_role_with_the_same_privileges_and_roles_when_saved_without_a_change() {
            let question = question_of(edit_with(json!({ "roles": shop_roles() }), "reader"));
            let mut answers = json!({ "roles": shop_roles() });
            for (key, default) in defaults_of(&question) {
                answers[key] = if default.is_null() { json!("") } else { default };
            }
            let plan = plan_of(edit_with(answers, "reader"));
            let reader = role_read(&shop_roles(), "reader", "shop").unwrap();
            let privileges: Vec<Json> = reader.privileges.iter().map(|privilege| privilege.document.clone()).collect();
            assert_eq!(
                sent_command(&plan),
                json!({
                    "database": "shop",
                    "command": { "updateRole": "reader", "privileges": privileges, "roles": ["read"] },
                })
            );
        }

        #[test]
        fn sends_roles_and_privileges_once_both_are_emptied() {
            let plan = plan_of(edit_with(json!({ "roles": shop_roles(), "privileges": "", "inherits": [] }), "reader"));
            assert_eq!(
                sent_command(&plan)["command"],
                json!({ "updateRole": "reader", "privileges": [], "roles": [] })
            );
        }

        #[test]
        fn writes_a_privilege_on_the_cluster_as_it_was_read_and_sends_it_back_the_same() {
            let cluster = json!({ "resource": { "cluster": true }, "actions": ["serverStatus"] });
            let roles = json!({
                "kind": "roles",
                "roles": [{
                    "role": "ops",
                    "db": "shop",
                    "isBuiltin": false,
                    "privileges": [{ "resource": "cluster", "actions": ["serverStatus"], "document": cluster }],
                    "roles": [],
                    "document": {},
                }],
            });
            let question = question_of(edit_with(json!({ "roles": roles }), "ops"));
            let typed = defaults_of(&question)
                .into_iter()
                .find(|(key, _)| key == "privileges")
                .and_then(|(_, default)| default.as_str().map(str::to_owned))
                .unwrap_or_default();
            assert_eq!(typed, "[\n  { resource: { cluster: true }, actions: [\"serverStatus\"] }\n]");
            let plan = plan_of(edit_with(json!({ "roles": roles, "privileges": typed, "inherits": "" }), "ops"));
            assert_eq!(
                sent_command(&plan)["command"],
                json!({ "updateRole": "ops", "privileges": [cluster], "roles": [] })
            );
        }

        #[test]
        fn refuses_a_built_in_role_before_anything_is_read() {
            assert_eq!(
                refusal_of(edit_with(json!({}), "readWrite")),
                ("user.edit-role/built-in".to_owned(), "Built-in roles can't be changed.".to_owned())
            );
            let outcome = plan(
                &context_on("user.edit-role"),
                &started(on_shop(json!({ "role": "x", "builtIn": true })), json!({})),
            );
            assert_eq!(refusal_of(outcome).0, "user.edit-role/built-in");
        }

        #[test]
        fn refuses_a_role_that_is_no_longer_there() {
            assert_eq!(
                refusal_of(edit_with(json!({ "roles": { "kind": "roles", "roles": [] } }), "reader")),
                ("user.edit-role/gone".to_owned(), "The role reader@shop no longer exists.".to_owned())
            );
        }

        #[test]
        fn refuses_privileges_that_cannot_be_read_with_the_codes_of_this_card() {
            assert_eq!(
                refusal_of(edit_with(json!({ "roles": shop_roles(), "privileges": "{}" }), "reader")).0,
                "user.edit-role/not-a-list"
            );
            assert_eq!(
                refusal_of(edit_with(json!({ "roles": shop_roles(), "privileges": "[" }), "reader")).0,
                "user.edit-role/privileges"
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let outcome = plan(
                &context_with("user.edit-role", production()),
                &started(json!({ "connection": local_id(), "database": "shop", "role": "reader" }), json!({})),
            );
            assert_eq!(refusal_of(outcome).0, "user.edit-role/read-only");
        }

        #[test]
        fn returns_what_typescript_returns() {
            assert_typescript_outcomes("user.edit-role", plan);
        }
    }
}
