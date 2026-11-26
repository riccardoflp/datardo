//! Ported from `src/features/user/create.ts`
//! Feature: user.create
//!
//! Creates a user from the dialog **New user**: one step, `db.getSiblingDB("shop").runCommand({ createUser: "app",
//! pwd: "***", roles: ["readWrite", { role: "clusterMonitor", db: "admin" }], customData: { team: "billing" } })`, sent
//! with the password and written everywhere with `***` (T21, D41). Started with `{ connection, database }`, the database
//! chosen in the page (`null` with **All databases**).
//!
//! The dialog answers `name`, `database`, `password`, `roles` and `customData`. Its **Roles** are rows of a role and a
//! database; they answer as `[{ role, db }]`, or as a text of roles written whole separated by commas, which is also
//! how the question gives the rows it starts with (`readWrite@shop`). Ported from Mongoster's `createUser`,
//! `openUserForm`, `rolePicker` and `passwordField`.

use crate::user::role_reference::role_arguments;
use crate::user::text;
use crate::user::types::{
    RoleRef, UserPlace, UserRef, answer_text, connection_place, role_key, roles_of, roles_text, start_args, text_of,
    user_key,
};
use crate::user::write::parsed::{is_document, value_of_text};
use crate::user::write::password::{
    copy_password_action, copy_password_plan, password_answer, password_question_field, password_to_copy,
};
use crate::user::write::plan::{WritePlan, command_step, notify_success, refused_read_only, write_plan};
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, ask, refuse, run};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::question::{Field, Question, TextField, TextRule};
use datardo_shared::text_units::js_trim;

/// The database the dialog starts with: the one chosen in the page, or `admin` with **All databases**.
#[must_use]
pub fn starting_database(place: &UserPlace) -> String {
    if place.database.is_empty() { "admin".to_owned() } else { place.database.clone() }
}

/// The roles the dialog starts with: `readWrite` in the database chosen in the page, none with **All databases**.
#[must_use]
pub fn starting_roles(place: &UserPlace) -> Vec<RoleRef> {
    if place.database.is_empty() { vec![] } else { vec![RoleRef::new("readWrite", &place.database)] }
}

/// What the dialog is opened again with after the server refused the user (`args.retry`, `args.failure`): the answers
/// as they were, but the password, which the window kept, and the server's error.
struct Retry {
    name: String,
    database: String,
    roles: String,
    custom_data: String,
    failure: String,
}

fn retry_of(answers: &Answers) -> Option<Retry> {
    let args = start_args(answers);
    let retry = args.get("retry").and_then(Json::as_object)?;
    let database = text_of(retry, "database").unwrap_or("");
    Some(Retry {
        name: text_of(retry, "name").unwrap_or("").to_owned(),
        database: database.to_owned(),
        roles: roles_text(&roles_of(retry.get("roles").unwrap_or(&Json::Null), database)),
        custom_data: text_of(retry, "customData").unwrap_or("").to_owned(),
        failure: text_of(&args, "failure").unwrap_or("").to_owned(),
    })
}

fn text_field(key: &str, label: &str) -> TextField {
    TextField {
        key: key.to_owned(),
        label: label.to_owned(),
        default: None,
        placeholder: None,
        secret: None,
        selection: None,
        rules: None,
    }
}

fn user_form(place: &UserPlace, retry: Option<&Retry>) -> Outcome {
    let mut about = JsonObject::new();
    about.insert("connection".to_owned(), Json::String(place.connection.0.clone()));
    if let Some(retry) = retry.filter(|retry| !retry.failure.is_empty()) {
        about.insert("failure".to_owned(), Json::String(retry.failure.clone()));
    }
    ask(Question {
        title: text::create::TITLE.to_owned(),
        text: None,
        button: text::create::BUTTON.to_owned(),
        fields: vec![
            Field::Text(TextField {
                placeholder: Some(text::create::NAME_PLACEHOLDER.to_owned()),
                default: retry.map(|retry| retry.name.clone()),
                rules: Some(vec![TextRule::NotEmpty { message: text::create::EMPTY_NAME.to_owned() }]),
                ..text_field("name", text::create::NAME)
            }),
            Field::Text(TextField {
                default: Some(retry.map_or_else(|| starting_database(place), |retry| retry.database.clone())),
                ..text_field("database", text::create::DATABASE)
            }),
            password_question_field(),
            Field::Text(TextField {
                default: Some(retry.map_or_else(|| roles_text(&starting_roles(place)), |retry| retry.roles.clone())),
                ..text_field("roles", text::create::ROLES)
            }),
            Field::Text(TextField {
                placeholder: Some(text::create::CUSTOM_DATA_PLACEHOLDER.to_owned()),
                default: retry.map(|retry| retry.custom_data.clone()),
                ..text_field("customData", text::create::CUSTOM_DATA)
            }),
        ],
        element: None,
        about: Some(Json::Object(about)),
        key: None,
    })
}

/// The custom data typed: none when the field is empty, or the document.
///
/// # Errors
/// The message of `/custom-data`: the text cannot be read, or it is not a document.
pub fn custom_data_of(typed: &str, now: f64) -> Result<Option<Json>, String> {
    if js_trim(typed).is_empty() {
        return Ok(None);
    }
    match value_of_text(typed, now) {
        Err(error) => Err(text::create::custom_data_error(&error.message)),
        Ok(value) if is_document(&value) => Ok(Some(value)),
        Ok(_) => Err(text::create::CUSTOM_DATA_NOT_OBJECT.to_owned()),
    }
}

/// What the command `createUser` is made of.
#[derive(Clone, PartialEq, Debug)]
pub struct NewUser {
    /// Its name.
    pub name: String,
    /// Its password, as typed.
    pub password: String,
    /// Its roles.
    pub roles: Vec<RoleRef>,
    /// The database where it is defined.
    pub database: String,
    /// Its custom data, when some was given.
    pub custom_data: Option<Json>,
}

/// The command `createUser`, with `customData` only when some was given.
#[must_use]
pub fn create_user_command(user: &NewUser) -> Json {
    let mut command = JsonObject::new();
    command.insert("createUser".to_owned(), Json::String(user.name.clone()));
    command.insert("pwd".to_owned(), Json::String(user.password.clone()));
    command.insert("roles".to_owned(), role_arguments(&user.roles, &user.database));
    if let Some(custom_data) = &user.custom_data {
        command.insert("customData".to_owned(), custom_data.clone());
    }
    Json::Object(command)
}

/// Feature: user.create — the dialog, then the plan of `createUser`.
///
/// # Errors
/// When it is started on no connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(copied) = password_to_copy(answers) {
        return Ok(run(copy_password_plan(&copied)));
    }
    let page = connection_place(context, answers)?;
    if let Some(refused) = refused_read_only(&page, "user.create/read-only") {
        return Ok(refused);
    }
    let Some(typed_name) = answer_text(answers, "name") else {
        return Ok(user_form(&page, retry_of(answers).as_ref()));
    };
    let name = js_trim(typed_name);
    if name.is_empty() {
        return Ok(refuse("user.create/no-name", text::create::EMPTY_NAME));
    }
    let password = password_answer(answers).unwrap_or("");
    if password.is_empty() {
        return Ok(refuse("user.create/no-password", text::password::EMPTY));
    }
    let custom_data = match custom_data_of(answer_text(answers, "customData").unwrap_or(""), context.now) {
        Ok(custom_data) => custom_data,
        Err(problem) => return Ok(refuse("user.create/custom-data", problem)),
    };
    let typed_database = answer_text(answers, "database").map_or("", js_trim);
    let database = if typed_database.is_empty() { starting_database(&page) } else { typed_database.to_owned() };
    let place = UserPlace { database: database.clone(), ..page };
    let roles = roles_of(answers.get("roles").unwrap_or(&Json::Null), &database);
    let user = user_key(&UserRef { user: name.to_owned(), db: database.clone() });
    let done = if roles.is_empty() {
        text::create::created_without(&user)
    } else {
        text::create::created_with(&user, &roles.iter().map(role_key).collect::<Vec<_>>().join(", "))
    };
    let command = create_user_command(&NewUser {
        name: name.to_owned(),
        password: password.to_owned(),
        roles,
        database,
        custom_data,
    });
    Ok(run(write_plan(
        &place,
        WritePlan {
            title: text::create::plan(&user),
            steps: vec![command_step(&place, command)],
            danger: Danger::None,
            cannot_undo: text::create::UNDO.to_owned(),
            done: notify_success(done, vec![copy_password_action("user.create", &place, password)]),
        },
    )))
}

/// The feature, as the runner starts it.
pub const CREATE: OperationFeature = OperationFeature { id: "user.create", plan };

#[cfg(test)]
mod tests {
    mod user_create {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::user::testing::{
            assert_typescript_outcomes, context_on, context_with, defaults_of, local_id, plan_of, production,
            question_of, readable, refusal_of, sent_command, started, step_texts,
        };
        use datardo_shared::feature::{After, first_answers};
        use datardo_shared::json::to_json;
        use serde_json::json;

        const SECRET: &str = "Tr0ub4dor&3-not-logged";

        fn create_with(answers: Json) -> Decided<Outcome> {
            plan(&context_on("user.create"), &started(json!({ "connection": local_id(), "database": "shop" }), answers))
        }

        fn default_of(question: &Question, key: &str) -> Json {
            defaults_of(question).into_iter().find(|(each, _)| each == key).map(|(_, default)| default).unwrap()
        }

        /// From `test/unit/user/window.test.ts`.
        #[test]
        fn is_started_from_the_page_on_the_connection_so_that_the_log_names_the_database_of_the_step_whole() {
            use crate::runner::step_text::{StepToWrite, step_text};
            use crate::user::show::tests::page_state;
            use crate::user::show::view;
            use crate::user::types::UserControl;
            use datardo_shared::feature::Step;
            use datardo_shared::ids::ConnectionId;
            use datardo_shared::target::Target;
            let shown = view(&page_state());
            let Some(UserControl::Start { target, args, .. }) = shown.users.create else {
                panic!("Expected the button that creates a user")
            };
            assert_eq!(target, Target::Connection { connection: ConnectionId::from(local_id()) });
            let mut context = context_on("user.create");
            context.target = target.clone();
            let answers =
                json!({ "name": "app", "database": "shop", "password": SECRET, "roles": [], "customData": "" });
            let plan = plan_of(plan(&context, &started(args, answers)));
            let written = plan.steps.iter().find_map(|step| match step {
                Step::Engine(step) => Some(step_text(StepToWrite::Engine(&step.request), Some(&target))),
                _ => None,
            });
            assert_eq!(
                written.as_deref(),
                Some(r#"db.getSiblingDB("shop").runCommand({ createUser: "app", pwd: "***", roles: [] })"#)
            );
        }

        #[test]
        fn starts_with_shop_and_read_write_in_shop_or_with_admin_and_no_role_for_all_databases() {
            let shop = question_of(create_with(json!({})));
            assert_eq!(default_of(&shop, "database"), json!("shop"));
            assert_eq!(default_of(&shop, "roles"), json!("readWrite@shop"));
            let all = question_of(plan(
                &context_on("user.create"),
                &started(json!({ "connection": local_id(), "database": null }), json!({})),
            ));
            assert_eq!(default_of(&all, "database"), json!("admin"));
            assert_eq!(default_of(&all, "roles"), json!(""));
            let password = all.fields.iter().find(|field| to_json(field)["key"] == json!("password")).unwrap();
            assert_match(password, &json!({ "secret": true }));
        }

        #[test]
        fn sends_create_user_to_shop_with_the_roles_and_the_password_as_typed_and_writes_it_in_the_log() {
            let roles = json!([{ "role": "readWrite", "db": "shop" }, { "role": "clusterMonitor", "db": "admin" }]);
            let plan = plan_of(create_with(
                json!({ "name": "app", "database": "shop", "password": SECRET, "roles": roles, "customData": "" }),
            ));
            assert_eq!(
                sent_command(&plan),
                json!({
                    "database": "shop",
                    "command": {
                        "createUser": "app",
                        "pwd": SECRET,
                        "roles": ["readWrite", { "role": "clusterMonitor", "db": "admin" }],
                    },
                })
            );
            assert_eq!(
                step_texts(&plan).iter().map(|line| format!("[user.create] {line}")).collect::<Vec<_>>(),
                vec![
                    "[user.create] db.getSiblingDB(\"shop\").runCommand({ createUser: \"app\", pwd: \"***\", roles: [\"readWrite\", { role: \"clusterMonitor\", db: \"admin\" }] })",
                ]
            );
            assert!(!readable(&plan).contains(SECRET));
        }

        #[test]
        fn reads_the_roles_written_whole_as_the_dialog_starts_them() {
            let plan = plan_of(create_with(
                json!({ "name": "app", "password": SECRET, "roles": "readWrite@shop, clusterMonitor@admin" }),
            ));
            assert_match(
                &sent_command(&plan)["command"],
                &json!({ "roles": ["readWrite", { "role": "clusterMonitor", "db": "admin" }] }),
            );
        }

        #[test]
        fn sends_custom_data_only_when_some_is_typed_and_refuses_custom_data_that_is_not_an_object() {
            let without =
                plan_of(create_with(json!({ "name": "app", "password": SECRET, "roles": [], "customData": "" })));
            assert!(sent_command(&without)["command"].get("customData").is_none());
            let billing = plan_of(create_with(
                json!({ "name": "app", "password": SECRET, "customData": "{ team: \"billing\" }" }),
            ));
            assert_match(&sent_command(&billing)["command"], &json!({ "customData": { "team": "billing" } }));
            assert_eq!(
                refusal_of(create_with(json!({ "name": "app", "password": SECRET, "customData": "[1, 2]" }))),
                ("user.create/custom-data".to_owned(), "Custom data must be an object".to_owned())
            );
            let (_, message) =
                refusal_of(create_with(json!({ "name": "app", "password": SECRET, "customData": "{ team: " })));
            assert!(message.starts_with("Custom data: "), "{message}");
        }

        #[test]
        fn refuses_a_name_of_spaces_only_and_sends_the_name_without_the_spaces_around_it() {
            assert_eq!(
                refusal_of(create_with(json!({ "name": "   ", "password": SECRET }))),
                ("user.create/no-name".to_owned(), "Enter the name of the user.".to_owned())
            );
            let plan = plan_of(create_with(json!({ "name": "  app ", "password": SECRET })));
            assert_match(&sent_command(&plan)["command"], &json!({ "createUser": "app" }));
        }

        #[test]
        fn refuses_an_empty_password() {
            assert_eq!(
                refusal_of(create_with(json!({ "name": "app", "password": "" }))),
                ("user.create/no-password".to_owned(), "Enter a password, or generate one.".to_owned())
            );
        }

        #[test]
        fn says_a_user_was_created_without_roles_and_copy_password_copies_it_and_sends_nothing() {
            let plan = plan_of(create_with(json!({ "name": "app", "password": SECRET, "roles": [] })));
            let notify = &plan.after[0];
            assert_match(
                notify,
                &json!({ "kind": "notify", "level": "success", "text": "Created the user app@shop without roles." }),
            );
            let After::Notify { actions: Some(actions), .. } = notify else { panic!("Expected a notification") };
            assert_match(&actions[0], &json!({ "label": "Copy password", "feature": "user.create" }));
            let copy = plan_of(super::super::plan(
                &context_on("user.create"),
                &first_answers(actions[0].args.clone().unwrap()),
            ));
            assert!(copy.steps.is_empty());
            assert_eq!(to_json(&copy.after), json!([{ "kind": "copy", "text": SECRET }]));
            assert!(plan.after.contains(&After::Refresh { connection: Some(local_id().into()) }));
            assert!(!plan.publishes);
            assert!(to_json(&plan.undo).get("cannot").is_some());
        }

        #[test]
        fn is_refused_on_a_read_only_connection_before_anything_is_asked() {
            let outcome = plan(
                &context_with("user.create", production()),
                &started(json!({ "connection": local_id(), "database": "shop" }), json!({})),
            );
            assert_eq!(refusal_of(outcome).0, "user.create/read-only");
        }

        #[test]
        fn opens_again_after_a_name_the_server_already_has_with_the_dialog_s_answers_as_they_were_and_the_server_s_error()
         {
            let retry = json!({
                "name": "app",
                "database": "shop",
                "roles": [{ "role": "clusterMonitor", "db": "admin" }],
                "customData": "{ team: \"billing\" }",
            });
            let failure = "User \"app@shop\" already exists";
            let question = question_of(plan(
                &context_on("user.create"),
                &started(
                    json!({ "connection": local_id(), "database": "shop", "retry": retry, "failure": failure }),
                    json!({}),
                ),
            ));
            assert_eq!(
                defaults_of(&question),
                vec![
                    ("name".to_owned(), json!("app")),
                    ("database".to_owned(), json!("shop")),
                    ("password".to_owned(), Json::Null),
                    ("roles".to_owned(), json!("clusterMonitor@admin")),
                    ("customData".to_owned(), json!("{ team: \"billing\" }")),
                ]
            );
            assert_eq!(question.about, Some(json!({ "connection": local_id(), "failure": failure })));
        }

        #[test]
        fn returns_what_typescript_returns() {
            assert_typescript_outcomes("user.create", plan);
        }
    }
}
