//! Ported from `src/features/connection/add.ts`
//! Feature: connection.add — starts a new connection: asks which engine it is for, and opens the connection form for
//! that engine.

use super::text::plan_text;
use super::types::{arguments_of, plan_that_cannot_undo};
use datardo_shared::connection::{ConnectionForm, FormOplog, FormSsh, FormTls, RedisMode, SshAuthentication};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, ask};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::target::Target;
use serde_json::json;

/// The page of the app that is the connection form.
pub const FORM_PAGE: &str = "connection-form";

fn engine_of(value: Option<&Json>) -> Option<EngineName> {
    match value.and_then(Json::as_str) {
        Some("mongodb") => Some(EngineName::Mongodb),
        Some("redis") => Some(EngineName::Redis),
        _ => None,
    }
}

fn engine_choice(value: &str, label: &str, description: &str) -> Choice {
    Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description: Some(description.to_owned()),
        color: None,
        element: None,
    }
}

/// The question **Which engine?**, MongoDB first.
fn which_engine() -> Outcome {
    ask(Question {
        title: plan_text::ADD_TITLE.to_owned(),
        text: Some(plan_text::WHICH_ENGINE.to_owned()),
        button: plan_text::OPEN.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "engine".to_owned(),
            label: plan_text::WHICH_ENGINE.to_owned(),
            choices: vec![
                engine_choice("mongodb", plan_text::MONGO_CHOICE, plan_text::MONGO_DESCRIPTION),
                engine_choice("redis", plan_text::REDIS_CHOICE, plan_text::REDIS_DESCRIPTION),
            ],
            default: None,
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// What the tab of the connection form is opened on: a saved connection, or a new one of an engine.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FormOpened {
    /// A new connection of an engine, in a folder.
    New {
        /// The engine.
        engine: EngineName,
        /// The folder it was started on.
        folder: Option<String>,
    },
    /// A saved connection.
    Edits(ConnectionId),
}

/// What the tab of the connection form shows: the form of a saved connection, or of a new one of an engine.
#[must_use]
pub fn form_shows(opened: &FormOpened) -> Json {
    match opened {
        FormOpened::Edits(edits) => json!({ "kind": "app", "page": FORM_PAGE, "edits": edits }),
        FormOpened::New { engine, folder } => {
            let mut shows = JsonObject::new();
            shows.insert("kind".to_owned(), json!("app"));
            shows.insert("page".to_owned(), json!(FORM_PAGE));
            shows.insert("engine".to_owned(), json!(engine));
            if let Some(folder) = folder {
                shows.insert("folder".to_owned(), json!(folder));
            }
            Json::Object(shows)
        }
    }
}

/// What follows: the connection form for a new connection of the engine, in the folder it was started on, in its tab
/// (`tab.open`), which shows the open one when there is one.
#[must_use]
pub fn open_form(engine: EngineName, folder: Option<&str>) -> After {
    After::Start {
        feature: FeatureId::from("tab.open"),
        target: Target::App,
        args: Some(json!({ "shows": form_shows(&FormOpened::New { engine, folder: folder.map(str::to_owned) }) })),
    }
}

/// The engine the entry point says: the variant of the command (`connection.add:redis`), or `args.engine`.
fn engine_asked(answers: &Answers) -> Option<EngineName> {
    engine_of(answers.get("args"))
        .or_else(|| engine_of(arguments_of(answers).get("engine")))
        .or_else(|| engine_of(answers.get("engine")))
}

/// Feature: connection.add — `args` is `{ engine, folder }`, either left out, or the variant of a command
/// (`mongodb`, `redis`): the engine is asked when the entry point does not say it (`connection.add:mongodb`,
/// `connection.add:redis`, the Home page filtered by one engine). No step: nothing is saved until `connection.save`.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = arguments_of(answers);
    let Some(engine) = engine_asked(answers) else {
        return Ok(which_engine());
    };
    let folder = args.get("folder").and_then(Json::as_str).filter(|folder| !folder.is_empty());
    let mut outcome = plan_that_cannot_undo(
        plan_text::ADD_TITLE,
        Vec::new(),
        NO_DANGER,
        "Nothing to undo: closing the form saves nothing.",
    );
    if let Outcome::Run { plan } = &mut outcome {
        plan.after.push(open_form(engine, folder));
    }
    Ok(outcome)
}

/// The TLS section of a new connection: off and empty.
#[must_use]
pub fn empty_tls() -> FormTls {
    FormTls::default()
}

/// The SSH section of a new connection: off, port 22, password authentication.
#[must_use]
pub fn empty_ssh() -> FormSsh {
    FormSsh {
        on: false,
        host: String::new(),
        port: "22".to_owned(),
        username: String::new(),
        authentication: SshAuthentication::Password,
        password: String::new(),
        private_key_file: String::new(),
        passphrase: String::new(),
    }
}

/// The form of a new connection of an engine: `mongodb://localhost:27017`, or `localhost` and `6379` for Redis.
#[must_use]
pub fn new_form(engine: EngineName, folder: &str) -> ConnectionForm {
    ConnectionForm {
        engine,
        name: String::new(),
        connection_string: if engine == EngineName::Mongodb {
            "mongodb://localhost:27017".to_owned()
        } else {
            String::new()
        },
        password: String::new(),
        redis_mode: RedisMode::Fields,
        host: "localhost".to_owned(),
        port: "6379".to_owned(),
        username: String::new(),
        database: "0".to_owned(),
        folder: folder.to_owned(),
        color: None,
        read_only: false,
        queries_folder: String::new(),
        tls: empty_tls(),
        ssh: empty_ssh(),
        oplog: FormOplog { on: false, connection: String::new(), settings: None },
    }
}

/// Feature: connection.add.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.add", plan };

#[cfg(test)]
mod connection_add {
    use super::*;
    use crate::connection::testing::{answers, app_context, assert_match, decided, state_of};
    use serde_json::json;

    fn added(given: Json) -> Json {
        decided(plan(&app_context("connection.add", state_of(&[])), &answers(given)))
    }

    #[test]
    fn asks_which_engine_mongodb_first() {
        assert_match(
            &added(json!({ "args": null })),
            &json!({
                "kind": "ask",
                "question": {
                    "title": "Add connection",
                    "fields": [{
                        "kind": "pick-one",
                        "key": "engine",
                        "choices": [
                            {
                                "value": "mongodb",
                                "label": "MongoDB",
                                "description": "4.2 or later: standalone, replica set, sharded cluster, Atlas",
                            },
                            { "value": "redis", "label": "Redis", "description": "6.2 or later: standalone or one replica" },
                        ],
                    }],
                },
            }),
        );
    }

    #[test]
    fn opens_the_form_of_the_engine_chosen_with_no_step() {
        assert_match(
            &added(json!({ "args": null, "engine": "redis" })),
            &json!({
                "kind": "run",
                "plan": {
                    "steps": [],
                    "after": [{
                        "kind": "start",
                        "feature": "tab.open",
                        "args": { "shows": { "kind": "app", "page": "connection-form", "engine": "redis" } },
                    }],
                },
            }),
        );
    }

    #[test]
    fn connection_add_mongodb_and_connection_add_redis_open_the_form_of_their_engine_without_asking() {
        for engine in ["mongodb", "redis"] {
            assert_match(
                &added(json!({ "args": engine })),
                &json!({
                    "kind": "run",
                    "plan": { "after": [{ "feature": "tab.open", "args": { "shows": { "page": "connection-form", "engine": engine } } }] },
                }),
            );
        }
    }

    #[test]
    fn does_not_ask_when_the_entry_point_says_the_engine_and_keeps_the_folder_it_was_started_on() {
        assert_match(
            &added(json!({ "args": { "engine": "mongodb", "folder": "Work" } })),
            &json!({
                "kind": "run",
                "plan": {
                    "after": [{
                        "kind": "start",
                        "feature": "tab.open",
                        "args": { "shows": { "kind": "app", "page": "connection-form", "engine": "mongodb", "folder": "Work" } },
                    }],
                },
            }),
        );
    }
}
