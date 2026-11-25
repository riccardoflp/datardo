//! Ported from `src/features/playground/target.ts`
//! Feature: playground.target — chooses the connection a playground runs on and its default database, used until the
//! script calls `use("…")`. The questions are asked again by `playground.open`, `playground.open-file` and
//! `playground.run` when the playground has no connection they can use ([`chosen_target`]). The connection of a
//! playground never changes by itself. Ported from Mongoster's `src/playground/playground.ts` (`Playgrounds.change`,
//! `setTarget`, `label`).

use super::plans::common::{app_plan, app_step, mongo_connection, mongo_connections};
use super::text::{open as text_open, target as text_target};
use super::types::{json_object, playground_of, start_args, started_tab};
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{
    Answers, Context, Decided, Failure, Outcome, ReadFeature, ReadRequest, ReadStart, Reply, ask, need_read, refuse,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::connection_state;
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cmp::Ordering;

/// The identifier of the read of the databases of the connection picked, connecting it when it is not connected.
pub const DATABASES_READ_ID: &str = "playground.target:databases";

/// The value of **Other database…** among the databases: no database has an empty name.
const OTHER_DATABASE: &str = "";

/// How long the list of databases may take, in ms (Datardo's choice, as the other lists of names).
pub const DATABASES_TIME_LIMIT_MS: u64 = 10_000;

/// `db.adminCommand({ listDatabases: 1, nameOnly: true })`, which the core sends once connected.
#[must_use]
pub fn databases_request() -> EngineRequest {
    EngineRequest::Mongodb(MongoRequest {
        database: "admin".to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![json!({ "listDatabases": 1, "nameOnly": true })],
        limit: None,
        time_limit_ms: Some(DATABASES_TIME_LIMIT_MS),
        session: None,
    })
}

/// What the read of the databases answers: the names, sorted, or why the connection could not be reached.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DatabasesFound {
    /// Why the connection could not be reached.
    Error {
        /// The error.
        error: String,
    },
    /// The names.
    Databases {
        /// The names, sorted.
        databases: Vec<String>,
    },
}

/// Two texts compared as JavaScript's `<` compares them: by their UTF-16 code units.
fn js_text_order(first: &str, second: &str) -> Ordering {
    first.encode_utf16().cmp(second.encode_utf16())
}

/// The databases of a `listDatabases` reply, by name.
#[must_use]
pub fn database_names(reply: &Json) -> Vec<String> {
    let mut names: Vec<String> = json_object(Some(reply))
        .and_then(|reply| reply.get("databases"))
        .and_then(Json::as_array)
        .map(|list| {
            list.iter().filter_map(|each| json_object(Some(each))?.get("name")?.as_str().map(str::to_owned)).collect()
        })
        .unwrap_or_default();
    names.sort_by(|first, second| js_text_order(first, second));
    names
}

fn databases_request_of(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.list-databases".to_owned(), args: args.clone() }))
}

/// What the read answers, from its one reply.
#[must_use]
pub fn databases_found(replies: &[Reply]) -> DatabasesFound {
    let reply = replies.first().map_or(Json::Null, Reply::to_json);
    match json_object(Some(&reply)).and_then(|object| object.get("error")).and_then(Json::as_str) {
        Some(error) => DatabasesFound::Error { error: error.to_owned() },
        None => DatabasesFound::Databases { databases: database_names(&reply) },
    }
}

fn parse_databases(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(serde_json::to_value(databases_found(replies))?)
}

/// `playground.target:databases`: an app read, which connects the connection when it is not, then lists.
pub const DATABASES_READ: ReadFeature =
    ReadFeature { id: DATABASES_READ_ID, request: databases_request_of, parse: parse_databases, after: None };

fn connection_choice(state: &AppState, connection: &ConnectionView, current: Option<&str>) -> Choice {
    let mut notes = Vec::new();
    if current.is_some_and(|current| connection.saved.id == current) {
        notes.push(text_target::CURRENT);
    }
    if connection_state(&state.connections, &connection.saved.id) == ConnectionStateName::Connected {
        notes.push(text_target::CONNECTED);
    }
    if connection.saved.read_only {
        notes.push(text_target::READ_ONLY);
    }
    Choice {
        value: connection.saved.id.as_str().to_owned(),
        label: connection.saved.name.clone(),
        description: (!notes.is_empty()).then(|| notes.join(" · ")),
        color: None,
        element: None,
    }
}

fn connection_question(state: &AppState, current: Option<&str>) -> Outcome {
    ask(Question {
        title: text_target::CONNECTION.to_owned(),
        text: Some(text_target::CONNECTION_LINE.to_owned()),
        button: text_target::CHOOSE.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "connection".to_owned(),
            label: text_target::CONNECTION.to_owned(),
            choices: mongo_connections(state).into_iter().map(|each| connection_choice(state, each, current)).collect(),
            default: current.map(str::to_owned),
        })],
        element: None,
        about: None,
        key: None,
    })
}

fn database_question(connection: &ConnectionView, databases: &[String]) -> Outcome {
    let mut choices: Vec<Choice> = databases
        .iter()
        .map(|name| Choice { value: name.clone(), label: name.clone(), description: None, color: None, element: None })
        .collect();
    choices.push(Choice {
        value: OTHER_DATABASE.to_owned(),
        label: text_target::OTHER_DATABASE.to_owned(),
        description: None,
        color: None,
        element: None,
    });
    ask(Question {
        title: text_target::database(&connection.saved.name),
        text: Some(text_target::DATABASE_LINE.to_owned()),
        button: text_target::CHOOSE.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "database".to_owned(),
            label: text_target::database(&connection.saved.name),
            choices,
            default: None,
        })],
        element: None,
        about: None,
        key: None,
    })
}

fn name_question() -> Outcome {
    ask(Question {
        title: text_target::DEFAULT_DATABASE.to_owned(),
        text: None,
        button: text_target::CHOOSE.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "name".to_owned(),
            label: text_target::DATABASE_NAME.to_owned(),
            default: None,
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![TextRule::NotEmpty { message: text_target::REQUIRED.to_owned() }]),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// The features that ask for a playground's target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetFeature {
    /// `playground.target`.
    Target,
    /// `playground.open`.
    Open,
    /// `playground.open-file`.
    OpenFile,
    /// `playground.run`.
    Run,
}

/// The connection and the database chosen, or what is asked, read or refused before they are.
#[derive(Clone, PartialEq, Debug)]
pub enum TargetChoice<'a> {
    /// Chosen.
    Chosen {
        /// The connection.
        connection: &'a ConnectionView,
        /// The default database.
        database: String,
    },
    /// What comes first.
    Outcome(Outcome),
}

/// The questions of the card, in order, with the code of the feature that asks them: the connection (the current one
/// picked first), the read of its databases, the database, and a name after **Other database…**.
///
/// # Errors
/// When the answer of the read of the databases is not what the read gives.
pub fn chosen_target<'a>(
    state: &'a AppState,
    answers: &Answers,
    current: Option<&str>,
    feature: TargetFeature,
) -> Decided<TargetChoice<'a>> {
    if mongo_connections(state).is_empty() {
        return Ok(TargetChoice::Outcome(refuse_no_connection(feature)));
    }
    let picked = answers.get("connection").and_then(Json::as_str).unwrap_or("");
    let Some(connection) = mongo_connection(state, Some(picked)) else {
        return Ok(TargetChoice::Outcome(connection_question(state, current)));
    };
    let Some(found) = answers.get("databases") else {
        return Ok(TargetChoice::Outcome(need_read(
            "databases",
            DATABASES_READ_ID,
            json!({ "connection": connection.saved.id }),
        )));
    };
    let found: DatabasesFound =
        serde_json::from_value(found.clone()).map_err(|error| Failure::new(error.to_string()))?;
    let databases = match found {
        DatabasesFound::Error { error } => {
            return Ok(TargetChoice::Outcome(refuse_not_connected(feature, &connection.saved.name, &error)));
        }
        DatabasesFound::Databases { databases } => databases,
    };
    let Some(picked) = answers.get("database").and_then(Json::as_str) else {
        return Ok(TargetChoice::Outcome(database_question(connection, &databases)));
    };
    let name = if picked == OTHER_DATABASE { answers.get("name").and_then(Json::as_str) } else { Some(picked) };
    Ok(match name.map(js_trim).filter(|name| !name.is_empty()) {
        Some(name) => TargetChoice::Chosen { connection, database: name.to_owned() },
        None => TargetChoice::Outcome(name_question()),
    })
}

/// *Add a MongoDB connection first.*, with the code of the feature that refuses.
#[must_use]
pub fn refuse_no_connection(feature: TargetFeature) -> Outcome {
    match feature {
        TargetFeature::Target => refuse("playground.target/no-connection", text_open::NO_CONNECTION),
        TargetFeature::Open => refuse("playground.open/no-connection", text_open::NO_CONNECTION),
        TargetFeature::OpenFile => refuse("playground.open-file/no-connection", text_open::NO_CONNECTION),
        TargetFeature::Run => refuse("playground.run/no-connection", text_open::NO_CONNECTION),
    }
}

fn refuse_not_connected(feature: TargetFeature, connection: &str, error: &str) -> Outcome {
    let message = text_target::not_connected(connection, error);
    match feature {
        TargetFeature::Target => refuse("playground.target/not-connected", message),
        TargetFeature::Open => refuse("playground.open/not-connected", message),
        TargetFeature::OpenFile => refuse("playground.open-file/not-connected", message),
        TargetFeature::Run => refuse("playground.run/not-connected", message),
    }
}

/// Feature: playground.target — the connection and the default database of the active playground (or of `args.tab`):
/// `set the playground <title> to <connection> › <database>`. Nothing while a run of it is in progress.
///
/// # Errors
/// When the answer of the read of the databases is not what the read gives.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let tab = started_tab(context, &start_args(answers));
    let playground = tab.and_then(|tab| playground_of(&context.state, tab.id()));
    let Some(tab) = tab.filter(|_| playground.is_none_or(|playground| playground.run.is_none())) else {
        return Ok(app_plan(text_target::TITLE, Vec::new(), text_target::CANNOT_UNDO, Vec::new()));
    };
    let (connection, database) =
        match chosen_target(&context.state, answers, Some(tab.connection.as_str()), TargetFeature::Target)? {
            TargetChoice::Outcome(outcome) => return Ok(outcome),
            TargetChoice::Chosen { connection, database } => (connection, database),
        };
    let step = app_step(
        text_target::step(tab.title, &connection.saved.name, &database),
        "playground.set-target",
        json!({ "tab": tab.id(), "connection": connection.saved.id, "database": database }),
    );
    Ok(app_plan(text_target::TITLE, vec![step], text_target::CANNOT_UNDO, Vec::new()))
}

/// playground.target.
pub const TARGET: datardo_shared::feature::OperationFeature =
    datardo_shared::feature::OperationFeature { id: "playground.target", plan };

#[cfg(test)]
mod tests {
    mod playground_target {
        use super::super::*;
        use crate::playground::testing::{
            Setup, answers, args_of, cache, context_of, first_tab, local, plan_of, playground_of, production,
            question_of, with_playground, with_playground_state,
        };
        use crate::playground::types::target_label;
        use datardo_shared::feature::{ReadNeed, Step};
        use datardo_shared::ids::{ConnectionId, FeatureId};
        use datardo_shared::state::playgrounds::PlaygroundRun;

        fn found() -> Json {
            json!({ "databases": ["admin", "shop"] })
        }

        fn planned(state: AppState, given: Json) -> Outcome {
            plan(&context_of("playground.target", state), &answers(given))
                .unwrap_or_else(|failure| refuse("failure", failure.message))
        }

        fn choices(question: &Question) -> Vec<Choice> {
            match question.fields.first() {
                Some(Field::PickOne(field)) => field.choices.clone(),
                _ => Vec::new(),
            }
        }

        #[test]
        fn asks_for_the_connection_listing_the_mongodb_ones_with_current_connected_and_read_only() {
            let state = with_playground_state(
                playground_of("a = 1"),
                Setup { saved: vec![local(), production(), cache()], ..Setup::default() },
            );
            let question = question_of(planned(state, json!({})));
            assert_eq!(question.title, "Playground connection");
            assert_eq!(question.text.as_deref(), Some("Connection the playground runs on"));
            assert_eq!(
                serde_json::to_value(choices(&question)).ok(),
                Some(json!([
                    { "value": "c-local", "label": "Local", "description": "current · connected" },
                    { "value": "c-prod", "label": "Production", "description": "read-only" },
                ]))
            );
        }

        #[test]
        fn reads_the_databases_of_the_connection_picked_then_asks_for_one_with_other_database() {
            let state = with_playground("a = 1");
            assert_eq!(
                planned(state.clone(), json!({ "connection": "c-local" })),
                Outcome::Read {
                    need: ReadNeed {
                        key: "databases".into(),
                        read: FeatureId::from("playground.target:databases"),
                        args: json!({ "connection": "c-local" }),
                    }
                }
            );
            let question = question_of(planned(state, json!({ "connection": "c-local", "databases": found() })));
            assert_eq!(question.title, "Default database on Local");
            assert_eq!(question.text.as_deref(), Some("Used until the script calls use(\"…\")"));
            let labels: Vec<String> = choices(&question).into_iter().map(|each| each.label).collect();
            assert_eq!(labels, vec!["admin", "shop", "Other database…"]);
        }

        #[test]
        fn asks_for_a_name_after_other_database_which_may_not_be_empty() {
            let state = with_playground("a = 1");
            let question = question_of(planned(
                state.clone(),
                json!({ "connection": "c-local", "databases": found(), "database": "" }),
            ));
            assert_eq!(question.title, "Default database");
            let field = serde_json::to_value(question.fields.first()).unwrap_or_default();
            assert_eq!(field.get("kind"), Some(&json!("text")));
            assert_eq!(field.get("label"), Some(&json!("Database name")));
            assert_eq!(field.get("rules"), Some(&json!([{ "kind": "not-empty", "message": "Required" }])));
            let chosen = plan_of(planned(
                state,
                json!({ "connection": "c-local", "databases": found(), "database": "", "name": "reports" }),
            ));
            assert_eq!(
                chosen.steps.first().map(Step::text),
                Some("set the playground Playground 1 to Local › reports")
            );
        }

        #[test]
        fn sets_the_playground_to_production_and_shop_labelled_read_only() {
            let chosen = plan_of(planned(
                with_playground("a = 1"),
                json!({ "connection": "c-prod", "databases": found(), "database": "shop" }),
            ));
            assert_eq!(
                args_of(&chosen, "playground.set-target"),
                json!({ "tab": "t1", "connection": "c-prod", "database": "shop" })
            );
            assert_eq!(target_label("Production", "shop", true), "Production › shop (read-only)");
        }

        #[test]
        fn refuses_a_connection_that_cannot_be_reached_and_one_with_no_mongodb_connection() {
            assert_eq!(
                planned(
                    with_playground("a = 1"),
                    json!({ "connection": "c-local", "databases": { "error": "timed out" } })
                ),
                refuse("playground.target/not-connected", "Could not connect to Local: timed out")
            );
            let state = with_playground_state(
                playground_of("a"),
                Setup { saved: vec![cache()], connected: Vec::new(), ..Setup::default() },
            );
            assert!(matches!(
                planned(state, json!({})),
                Outcome::Refuse { code, .. } if code == "playground.target/no-connection"
            ));
        }

        #[test]
        fn changes_nothing_while_a_run_of_the_playground_is_in_progress() {
            let mut playground = playground_of("a = 1");
            playground.run = Some(PlaygroundRun {
                tab: first_tab(),
                title: "Playground 1".into(),
                connection: ConnectionId::from("c-local"),
                connection_name: "Local".into(),
                database: "shop".into(),
                started_at: 0.0,
                first_line: 1,
                waiting_for_drop: None,
            });
            let state = with_playground_state(playground, Setup::default());
            assert_eq!(plan_of(planned(state, json!({}))).steps.len(), 0);
        }

        #[test]
        fn reads_the_names_of_list_databases_sorted_or_the_error() {
            assert_eq!(
                database_names(&json!({ "databases": [{ "name": "shop" }, { "name": "admin" }] })),
                vec!["admin", "shop"]
            );
            assert_eq!(
                (DATABASES_READ.parse)(&[Reply::App(json!({ "error": "refused" }))], &Json::Null).ok(),
                Some(json!({ "error": "refused" }))
            );
        }
    }
}
