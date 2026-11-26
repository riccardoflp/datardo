//! Ported from `src/features/user/delete.ts`
//! Feature: user.delete
//!
//! Deletes a user after a confirmation: one step, `db.getSiblingDB("shop").runCommand({ dropUser: "app" })`.
//! `user.signed-in` is read first, so that the confirmation says when the connection signs in as that user; deleting
//! it does not disconnect the connection, the server decides when the session ends. Started with `{ connection,
//! database, user }`: `app@shop` and `app@crm` are two users. Ported from Mongoster's `dropUser`.

use crate::user::signed_in::signed_in_of;
use crate::user::text;
use crate::user::types::{UserRef, is_signed_in_as, required_place, required_text, user_key};
use crate::user::write::plan::{WritePlan, command_step, notify_success, refused_read_only, write_plan};
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, need_read, run};
use datardo_shared::json::Json;
use serde_json::json;

/// What the confirmation says under its question, with the warning when the connection signs in as the user.
#[must_use]
pub fn delete_detail(own: bool) -> String {
    if own {
        format!("{} {}", text::delete_user::OWN, text::delete_user::DETAIL)
    } else {
        text::delete_user::DETAIL.to_owned()
    }
}

/// Feature: user.delete — `user.signed-in`, then the confirmed plan of `dropUser`.
///
/// # Errors
/// When it is started on no database of a connection, or without the user.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_read_only(&place, "user.delete/read-only") {
        return Ok(refused);
    }
    let name = required_text(context, answers, "user")?;
    let Some(signed_in) = answers.get("signedIn") else {
        return Ok(need_read("signedIn", "user.signed-in", json!({ "connection": place.connection })));
    };
    let reference = UserRef { user: name.clone(), db: place.database.clone() };
    let own = is_signed_in_as(signed_in_of(signed_in).as_ref(), &reference);
    let user = user_key(&reference);
    Ok(run(write_plan(
        &place,
        WritePlan {
            title: text::delete_user::plan(&user),
            steps: vec![command_step(&place, json!({ "dropUser": Json::String(name) }))],
            danger: Danger::Confirm {
                text: format!("{}\n{}", text::delete_user::question(&user), delete_detail(own)),
                button: text::delete_user::BUTTON.to_owned(),
            },
            cannot_undo: text::delete_user::UNDO.to_owned(),
            done: notify_success(text::delete_user::deleted(&user), vec![]),
        },
    )))
}

/// The feature, as the runner starts it.
pub const DELETE: OperationFeature = OperationFeature { id: "user.delete", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_delete {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::user::testing::{
            assert_typescript_outcomes, context_on, context_with, local_id, not_signed_in, on_shop, plan_of,
            production, refusal_of, sent_command, signed_in_as_app, started,
        };
        use datardo_shared::json::to_json;

        #[test]
        fn asks_delete_the_user_app_shop_and_sends_drop_user_to_shop() {
            let answers = started(on_shop(json!({ "user": "app" })), json!({ "signedIn": not_signed_in() }));
            let plan = plan_of(plan(&context_on("user.delete"), &answers));
            assert_eq!(
                to_json(&plan.danger),
                json!({
                    "kind": "confirm",
                    "text": "Delete the user app@shop?\nApplications that use it can no longer sign in. This can't be undone.",
                    "button": "Delete",
                })
            );
            assert_eq!(sent_command(&plan), json!({ "database": "shop", "command": { "dropUser": "app" } }));
        }

        #[test]
        fn says_when_the_connection_signs_in_as_that_user() {
            let answers = started(on_shop(json!({ "user": "app" })), json!({ "signedIn": signed_in_as_app() }));
            let plan = plan_of(plan(&context_on("user.delete"), &answers));
            assert_match(
                &plan.danger,
                &json!({
                    "text": "Delete the user app@shop?\nThis connection signs in as that user. Applications that use it can no longer sign in. This can't be undone.",
                }),
            );
        }

        #[test]
        fn deletes_app_crm_on_crm_leaving_app_shop() {
            let args = json!({ "connection": local_id(), "database": "crm", "user": "app" });
            let plan =
                plan_of(plan(&context_on("user.delete"), &started(args, json!({ "signedIn": signed_in_as_app() }))));
            assert_eq!(sent_command(&plan), json!({ "database": "crm", "command": { "dropUser": "app" } }));
            assert!(!to_json(&plan.danger)["text"].as_str().unwrap().contains("This connection signs in"));
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let outcome = plan(
                &context_with("user.delete", production()),
                &started(json!({ "connection": local_id(), "database": "shop", "user": "app" }), json!({})),
            );
            assert_eq!(refusal_of(outcome).0, "user.delete/read-only");
        }

        #[test]
        fn returns_what_typescript_returns() {
            assert_typescript_outcomes("user.delete", plan);
        }
    }
}
