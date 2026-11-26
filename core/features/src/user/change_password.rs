//! Ported from `src/features/user/change-password.ts`
//! Feature: user.change-password
//!
//! Sets a new password for a user: one step, `db.getSiblingDB("shop").runCommand({ updateUser: "app", pwd: "***" })`,
//! sent with the password and written with `***` (T21, D41). Nothing else of the user is in the command, so its roles
//! and custom data stay. Started with `{ connection, database, user }`.
//!
//! `user.signed-in` is read first: for the user the connection signs in as, the dialog has a note and the notification
//! offers **Save in the connection** (D49), which starts this feature again with `args.saveInConnection`: one app step
//! that keeps the new password in the connection's secrets (`connection.secrets`), and nothing sent to the server.
//! Ported from Mongoster's `setPassword` and `openUserForm`.

use crate::connection::string_secrets::{SecretsMode, StringSecrets, with_secrets, without_secrets};
use crate::nav::types::{app_plan, app_step};
use crate::user::signed_in::signed_in_of;
use crate::user::text;
use crate::user::types::{
    UserPlace, UserRef, is_signed_in_as, required_place, required_text, start_args, text_of, user_key,
};
use crate::user::write::password::{
    copy_password_action, copy_password_plan, password_answer, password_question_field, password_to_copy, place_target,
};
use crate::user::write::plan::{WritePlan, command_step, notify_success, refused_read_only, write_plan};
use datardo_shared::feature::{
    Answers, Context, Decided, NO_DANGER, NotificationAction, OperationFeature, Outcome, ask, need_read, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::js::encode_uri_component;
use datardo_shared::json::Json;
use datardo_shared::question::Question;
use serde_json::json;

/// The action of the main process that keeps a new password in a connection's secrets (D49).
pub const SAVE_PASSWORD_ACTION: &str = "connection.save-password";

/// The connection string a connection signs in with once **Save in the connection** kept the new password: the saved
/// one with its password replaced, percent-encoded as a connection string writes it, and everything else as it was.
#[must_use]
pub fn connection_string_with_password(saved: &str, password: &str) -> String {
    let taken = without_secrets(saved, SecretsMode::Shown);
    let secrets = StringSecrets { password: Some(encode_uri_component(password)), ..taken.secrets };
    with_secrets(&taken.connection_string, &secrets)
}

/// **Save in the connection**, which starts this feature again to keep the password in the connection.
fn save_action(place: &UserPlace, user: &str, password: &str) -> NotificationAction {
    NotificationAction {
        label: text::change_password::SAVE_IN_CONNECTION.to_owned(),
        element: None,
        feature: FeatureId::from("user.change-password"),
        target: place_target(place),
        args: Some(json!({
            "connection": place.connection,
            "database": place.database,
            "user": user,
            "saveInConnection": password,
        })),
    }
}

/// The plan of **Save in the connection**: one app step, written without the password.
fn save_plan(place: &UserPlace, password: &str) -> Outcome {
    let step = app_step(
        &text::change_password::save_step(&place.connection_name),
        SAVE_PASSWORD_ACTION,
        json!({ "connection": place.connection, "password": password }),
    );
    run(app_plan(
        &text::change_password::save_plan(&place.connection_name),
        vec![step],
        vec![notify_success(text::change_password::saved(&place.connection_name), vec![])],
    ))
}

fn password_form(user: &str, own: bool) -> Outcome {
    ask(Question {
        title: text::change_password::title(user),
        text: own.then(|| text::change_password::OWN_NOTE.to_owned()),
        button: text::change_password::BUTTON.to_owned(),
        fields: vec![password_question_field()],
        element: None,
        about: None,
        key: None,
    })
}

/// Feature: user.change-password — `user.signed-in`, the dialog, then the plan of `updateUser`.
///
/// # Errors
/// When it is started on no database of a connection, or without the user.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(copied) = password_to_copy(answers) {
        return Ok(run(copy_password_plan(&copied)));
    }
    let place = required_place(context, answers)?;
    let name = required_text(context, answers, "user")?;
    if let Some(saved) = text_of(&start_args(answers), "saveInConnection") {
        return Ok(save_plan(&place, saved));
    }
    if let Some(refused) = refused_read_only(&place, "user.change-password/read-only") {
        return Ok(refused);
    }
    let Some(signed_in) = answers.get("signedIn") else {
        return Ok(need_read("signedIn", "user.signed-in", json!({ "connection": place.connection })));
    };
    let reference = UserRef { user: name.clone(), db: place.database.clone() };
    let own = is_signed_in_as(signed_in_of(signed_in).as_ref(), &reference);
    let user = user_key(&reference);
    let Some(password) = password_answer(answers) else {
        return Ok(password_form(&user, own));
    };
    if password.is_empty() {
        return Ok(refuse("user.change-password/no-password", text::password::EMPTY));
    }
    let mut actions = vec![copy_password_action("user.change-password", &place, password)];
    if own {
        actions.push(save_action(&place, &name, password));
    }
    let done = if own { text::change_password::changed_own(&user) } else { text::change_password::changed(&user) };
    Ok(run(write_plan(
        &place,
        WritePlan {
            title: text::change_password::plan(&user),
            steps: vec![command_step(&place, json!({ "updateUser": Json::String(name), "pwd": password }))],
            danger: NO_DANGER,
            cannot_undo: text::change_password::UNDO.to_owned(),
            done: notify_success(done, actions),
        },
    )))
}

/// The feature, as the runner starts it.
pub const CHANGE_PASSWORD: OperationFeature = OperationFeature { id: "user.change-password", plan };

#[cfg(test)]
mod tests {
    mod user_change_password {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::user::testing::{
            context_on, context_with, local_id, not_signed_in, on_shop, plan_of, production, question_of, readable,
            refusal_of, sent_command, signed_in_as_app, started, step_texts,
        };
        use datardo_shared::feature::{After, Step, first_answers};
        use datardo_shared::json::to_json;

        const SECRET: &str = "Tr0ub4dor&3-not-logged";

        fn change_with(more: Json) -> Decided<Outcome> {
            plan(&context_on("user.change-password"), &started(on_shop(json!({ "user": "app" })), more))
        }

        fn action_labels(plan: &datardo_shared::feature::Plan) -> Vec<String> {
            match plan.after.first() {
                Some(After::Notify { actions, .. }) => {
                    actions.iter().flatten().map(|action| action.label.clone()).collect()
                }
                _ => vec![],
            }
        }

        #[test]
        fn reads_who_the_connection_is_signed_in_as_first() {
            assert_eq!(
                to_json(&change_with(json!({})).unwrap()),
                json!({
                    "kind": "read",
                    "need": { "key": "signedIn", "read": "user.signed-in", "args": { "connection": local_id() } },
                })
            );
        }

        #[test]
        fn sends_update_user_with_the_password_only_written_in_the_log() {
            let plan = plan_of(change_with(json!({ "signedIn": not_signed_in(), "password": SECRET })));
            assert_eq!(
                sent_command(&plan),
                json!({ "database": "shop", "command": { "updateUser": "app", "pwd": SECRET } })
            );
            assert_eq!(
                step_texts(&plan),
                vec![r#"db.getSiblingDB("shop").runCommand({ updateUser: "app", pwd: "***" })"#]
            );
            assert!(!readable(&plan).contains(SECRET));
        }

        #[test]
        fn has_the_note_and_save_in_the_connection_for_the_user_the_connection_signs_in_as() {
            assert_eq!(
                question_of(change_with(json!({ "signedIn": signed_in_as_app() }))).text.as_deref(),
                Some(
                    "This connection signs in as this user: Datardo offers to save the new password in it afterwards."
                )
            );
            let plan = plan_of(change_with(json!({ "signedIn": signed_in_as_app(), "password": SECRET })));
            assert_eq!(action_labels(&plan), vec!["Copy password", "Save in the connection"]);
            let Some(After::Notify { actions: Some(actions), .. }) = plan.after.first() else {
                panic!("Expected a notification with actions")
            };
            let args = actions.get(1).and_then(|action| action.args.clone()).unwrap_or(Json::Null);
            let save = plan_of(super::super::plan(&context_on("user.change-password"), &first_answers(args)));
            assert_eq!(
                to_json(&save.steps),
                json!([{
                    "kind": "app",
                    "action": "connection.save-password",
                    "args": { "connection": local_id(), "password": SECRET },
                    "text": "save the new password in the connection Local",
                }])
            );
            assert!(!readable(&save).contains(SECRET));
        }

        #[test]
        fn has_no_save_in_the_connection_for_another_user_nor_when_who_signs_in_is_unknown() {
            for signed_in in [not_signed_in(), json!({ "message": "not authorized" })] {
                let plan = plan_of(change_with(json!({ "signedIn": signed_in, "password": SECRET })));
                assert_eq!(action_labels(&plan), vec!["Copy password"]);
            }
        }

        #[test]
        fn refuses_an_empty_password() {
            assert_eq!(
                refusal_of(change_with(json!({ "signedIn": not_signed_in(), "password": "" }))),
                ("user.change-password/no-password".to_owned(), "Enter a password, or generate one.".to_owned())
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let outcome = plan(
                &context_with("user.change-password", production()),
                &started(json!({ "connection": local_id(), "database": "shop", "user": "app" }), json!({})),
            );
            assert_eq!(refusal_of(outcome).0, "user.change-password/read-only");
        }

        #[test]
        fn save_in_the_connection_replaces_the_password_of_the_saved_string_percent_encoded_and_keeps_the_rest() {
            assert_eq!(
                connection_string_with_password(
                    "mongodb://app:old@db1:27017/?authSource=shop&tls=true",
                    "n3w:p@ss/word"
                ),
                "mongodb://app:n3w%3Ap%40ss%2Fword@db1:27017/?authSource=shop&tls=true"
            );
        }

        #[test]
        fn save_in_the_connection_is_one_app_step_whose_text_has_no_password() {
            let plan = plan_of(plan(
                &context_on("user.change-password"),
                &started(on_shop(json!({ "user": "app", "saveInConnection": SECRET })), json!({})),
            ));
            assert_eq!(plan.steps.len(), 1);
            assert!(matches!(plan.steps.first(), Some(Step::App(_))));
            assert_match(&plan.steps[0], &json!({ "kind": "app", "action": "connection.save-password" }));
            assert!(!json!([plan.title, step_texts(&plan), plan.after]).to_string().contains(SECRET));
        }
    }
}
