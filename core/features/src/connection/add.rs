//! Ported from `src/features/connection/add.ts`
//! Feature: connection.add — starts a new connection: opens the connection form, where its engine is chosen first.

use super::text::plan_text;
use super::types::{arguments_of, plan_that_cannot_undo};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::TabShows;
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
/// (`tab.open`). There is one form for a new connection: `tab.open` shows the open one, which takes the engine asked.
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

/// The form of a new connection open in a tab: its engine and its folder.
fn open_new_form(state: &AppState) -> Option<(EngineName, Option<String>)> {
    state.tabs.tabs.iter().find_map(|tab| match &tab.shows {
        TabShows::App { page, edits: None, engine: Some(engine), folder } if page == FORM_PAGE => {
            Some((*engine, folder.clone()))
        }
        _ => None,
    })
}

/// Feature: connection.add — `args` is `{ engine, folder }`, either left out, or the variant of a command
/// (`mongodb`, `redis`). It asks nothing: the engine is the first choice of the form, MongoDB unless the entry point
/// says another (`connection.add:redis`, the Home page filtered by one engine, **Add Redis connection…**). While the
/// form of a new connection is open, an entry point that says no engine shows it as it is. No step: nothing is saved
/// until `connection.save`.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = arguments_of(answers);
    let asked_folder = args.get("folder").and_then(Json::as_str).filter(|folder| !folder.is_empty());
    let open = open_new_form(&context.state);
    let (engine, folder) = match (engine_asked(answers), open) {
        (Some(engine), _) => (engine, asked_folder.map(str::to_owned)),
        (None, Some((engine, folder))) => (engine, asked_folder.map(str::to_owned).or(folder)),
        (None, None) => (EngineName::Mongodb, asked_folder.map(str::to_owned)),
    };
    let mut outcome = plan_that_cannot_undo(
        plan_text::ADD_TITLE,
        Vec::new(),
        NO_DANGER,
        "Nothing to undo: closing the form saves nothing.",
    );
    if let Outcome::Run { plan } = &mut outcome {
        plan.after.push(open_form(engine, folder.as_deref()));
    }
    Ok(outcome)
}

/// Feature: connection.add.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.add", plan };

#[cfg(test)]
mod connection_add {
    use super::*;
    use crate::connection::testing::{answers, app_context, assert_match, decided, state_of};
    use datardo_shared::ids::TabId;
    use datardo_shared::state::tabs::Tab;
    use serde_json::json;

    fn added(given: Json) -> Json {
        decided(plan(&app_context("connection.add", state_of(&[])), &answers(given)))
    }

    /// The state with the form of a new connection open, of an engine.
    fn with_new_form(engine: EngineName) -> AppState {
        let mut state = state_of(&[]);
        state.tabs.tabs.push(Tab {
            id: TabId::from("t-form"),
            shows: TabShows::App { page: FORM_PAGE.to_owned(), edits: None, engine: Some(engine), folder: None },
            section: None,
            memory: None,
            last_active: 0.0,
            loaded: true,
            unsaved: None,
            draft: None,
        });
        state
    }

    fn added_with_form_open(open: EngineName, given: Json) -> Json {
        decided(plan(&app_context("connection.add", with_new_form(open)), &answers(given)))
    }

    #[test]
    fn add_connection_on_home_with_no_filter_asks_nothing_and_opens_the_form_with_mongodb_chosen() {
        assert_match(
            &added(json!({ "args": null })),
            &json!({
                "kind": "run",
                "plan": {
                    "steps": [],
                    "after": [{
                        "kind": "start",
                        "feature": "tab.open",
                        "args": { "shows": { "kind": "app", "page": "connection-form", "engine": "mongodb" } },
                    }],
                },
            }),
        );
    }

    #[test]
    fn opens_the_form_of_the_engine_the_entry_point_says_with_no_step() {
        assert_match(
            &added(json!({ "args": { "engine": "redis" } })),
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

    #[test]
    fn while_the_form_of_a_new_connection_is_open_adding_with_no_engine_shows_it_as_it_is() {
        let outcome = added_with_form_open(EngineName::Redis, json!({ "args": null }));
        assert_match(
            &outcome,
            &json!({
                "kind": "run",
                "plan": { "after": [{ "feature": "tab.open", "args": { "shows": { "page": "connection-form", "engine": "redis" } } }] },
            }),
        );
        assert!(outcome["plan"]["after"][0]["args"]["shows"].get("folder").is_none());
    }

    #[test]
    fn while_the_form_of_a_new_connection_is_open_connection_add_redis_asks_for_redis_there() {
        assert_match(
            &added_with_form_open(EngineName::Mongodb, json!({ "args": "redis" })),
            &json!({
                "kind": "run",
                "plan": { "after": [{ "feature": "tab.open", "args": { "shows": { "page": "connection-form", "engine": "redis" } } }] },
            }),
        );
    }
}
