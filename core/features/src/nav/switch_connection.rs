//! Ported from `src/features/nav/switch-connection.ts`
//! Feature: nav.switch-connection. The connection switcher lists every saved connection by folder; choosing one makes
//! it the current connection, makes its last active tab active or opens its Overview, and connects it when it is not
//! connected, without waiting.

use super::current_connection::current_of;
use super::text;
use super::types::{
    ConnectionStatus, NavInput, OpenTab, SavedConnection, app_plan, app_step, find_connection, nav_input, start_args,
};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, Answers, Context, Decided, OperationFeature, Outcome, ask, run};
use datardo_shared::ids::FeatureId;
use datardo_shared::js::{js_trim, locale_compare};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How the dot of a connection is drawn, from its state.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum Dot {
    Filled,
    Ring,
    Turning,
    TurningWarning,
    Error,
}

/// The dot of a connection in a given state.
#[must_use]
pub fn dot_of(status: &ConnectionStatus) -> Dot {
    match status {
        ConnectionStatus::Connected { .. } => Dot::Filled,
        ConnectionStatus::NotConnected => Dot::Ring,
        ConnectionStatus::Connecting => Dot::Turning,
        ConnectionStatus::Reconnecting { .. } => Dot::TurningWarning,
        ConnectionStatus::Failed { .. } => Dot::Error,
    }
}

/// The name of an engine, as the switcher writes it.
#[must_use]
pub fn engine_text(engine: EngineName) -> &'static str {
    match engine {
        EngineName::Mongodb => text::engines::MONGODB,
        EngineName::Redis => text::engines::REDIS,
    }
}

/// A row of the switcher.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SwitcherRow {
    /// The connection.
    pub connection: SavedConnection,
    /// Its engine, as the switcher writes it.
    pub engine: String,
    /// Its dot.
    pub dot: Dot,
    /// Whether it is the current connection.
    pub current: bool,
}

/// A group of rows: the connections in no folder have no heading.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SwitcherGroup {
    /// The folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The rows.
    pub rows: Vec<SwitcherRow>,
}

/// The button **Add connection** of the switcher.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct AddButton {
    /// *Add connection*.
    pub label: String,
    /// `connection.add@connection-switcher`.
    pub element: String,
}

/// The switcher with a filter typed: its groups, or the line that says why it lists nothing.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SwitcherView {
    /// The placeholder of the filter.
    pub placeholder: String,
    /// The groups.
    pub groups: Vec<SwitcherGroup>,
    /// Why it lists nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The button **Add connection**.
    pub add: AddButton,
}

fn matches(connection: &SavedConnection, filter: &str) -> bool {
    let typed = js_trim(filter).to_lowercase();
    let words = [connection.name.as_str(), connection.folder.as_deref().unwrap_or(""), engine_text(connection.engine)];
    typed.is_empty() || words.iter().any(|word| word.to_lowercase().contains(&typed))
}

/// The connections by folder: those in no folder first, then the folders by name, each in the order saved.
#[must_use]
pub fn switcher_groups(
    connections: &[SavedConnection],
    current: Option<&SavedConnection>,
    filter: &str,
) -> Vec<SwitcherGroup> {
    let row = |connection: &SavedConnection| SwitcherRow {
        connection: connection.clone(),
        engine: engine_text(connection.engine).to_owned(),
        dot: dot_of(&connection.status),
        current: current.is_some_and(|current| current.id == connection.id),
    };
    let kept: Vec<&SavedConnection> = connections.iter().filter(|connection| matches(connection, filter)).collect();
    let loose: Vec<SwitcherRow> =
        kept.iter().filter(|connection| connection.folder.is_none()).map(|connection| row(connection)).collect();
    let mut folders: Vec<&str> = Vec::new();
    for folder in kept.iter().filter_map(|connection| connection.folder.as_deref()) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders.sort_by(|one, other| locale_compare(one, other));
    let mut groups = if loose.is_empty() { Vec::new() } else { vec![SwitcherGroup { folder: None, rows: loose }] };
    for folder in folders {
        groups.push(SwitcherGroup {
            folder: Some(folder.to_owned()),
            rows: kept
                .iter()
                .filter(|connection| connection.folder.as_deref() == Some(folder))
                .map(|connection| row(connection))
                .collect(),
        });
    }
    groups
}

/// The connection switcher, with the filter typed.
#[must_use]
pub fn switcher_view(input: &NavInput, filter: &str) -> SwitcherView {
    let groups = switcher_groups(&input.connections, current_of(input), filter);
    let empty = if input.connections.is_empty() {
        Some(text::switcher::NONE.to_owned())
    } else if groups.is_empty() {
        Some(text::switcher::no_match(filter))
    } else {
        None
    };
    SwitcherView {
        placeholder: text::switcher::FILTER.to_owned(),
        groups,
        empty,
        add: AddButton {
            label: text::connection::ADD_CONNECTION.to_owned(),
            element: "connection.add@connection-switcher".to_owned(),
        },
    }
}

/// The connection asked for: `answers.connection`, else `args.connection`.
fn chosen<'a>(input: &'a NavInput, answers: &Answers) -> Option<&'a SavedConnection> {
    let args = start_args(answers);
    let asked = answers.get("connection").filter(|asked| !asked.is_null()).or_else(|| args.get("connection"));
    let asked = asked.and_then(Json::as_str)?;
    input.connections.iter().find(|connection| connection.id == asked)
}

/// The plan for the nav input given.
#[must_use]
pub fn plan_for(input: &NavInput, answers: &Answers) -> Outcome {
    let current = current_of(input);
    let Some(connection) = chosen(input, answers) else {
        let choices = switcher_groups(&input.connections, current, "")
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| Choice {
                value: row.connection.id.as_str().to_owned(),
                label: row.connection.name,
                description: Some(row.engine),
                color: None,
                element: None,
            })
            .collect();
        return ask(Question {
            title: text::switcher::QUESTION.to_owned(),
            text: None,
            button: text::switcher::BUTTON.to_owned(),
            fields: vec![Field::PickOne(PickOne {
                key: "connection".to_owned(),
                label: text::switcher::WHICH.to_owned(),
                choices,
                default: current.map(|current| current.id.as_str().to_owned()),
            })],
            element: None,
            about: None,
            key: None,
        });
    };
    let title = format!("Switch to {}", connection.name);
    if find_connection(&input.connections, current.map(|current| &current.id))
        .is_some_and(|found| found.id == connection.id)
    {
        return run(app_plan(&title, Vec::new(), Vec::new()));
    }
    let made = app_step(
        &format!("make {} the current connection", connection.name),
        "nav.make-current",
        json!({ "connection": connection.id }),
    );
    // The tab of the connection active last; the first of those active last together.
    let last = input.tabs.iter().filter(|tab| tab.connection.as_ref() == Some(&connection.id)).fold(
        None,
        |last: Option<&OpenTab>, tab| match last {
            Some(last) if tab.last_active <= last.last_active => Some(last),
            _ => Some(tab),
        },
    );
    let next = match last {
        None => app_step(
            &format!("open Overview of {}", connection.name),
            "connection.overview",
            json!({ "connection": connection.id }),
        ),
        Some(last) => {
            app_step(&format!("make the tab {} active", last.title), "tab.activate", json!({ "tab": last.id }))
        }
    };
    let after = if connection.status == ConnectionStatus::NotConnected {
        vec![After::Start {
            feature: FeatureId::from("connection.connect"),
            target: Target::Connection { connection: connection.id.clone() },
            args: None,
        }]
    } else {
        Vec::new()
    };
    run(app_plan(&title, vec![made, next], after))
}

/// Makes another connection current: `args.connection`, or the one the user picks when none is given.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    Ok(plan_for(&nav_input(&context.state), answers))
}

/// The feature, as the runner starts it.
pub const SWITCH_CONNECTION: OperationFeature = OperationFeature { id: "nav.switch-connection", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_switch_connection {
        use super::super::*;
        use crate::nav::testing::{cache_local, connection, input, local, nav_with, outcome_json, production, staging};
        use crate::nav::types::OpenTab;
        use datardo_shared::feature::first_answers;
        use datardo_shared::ids::{ConnectionId, TabId};
        use datardo_shared::state::nav::NavState;

        fn connections() -> Vec<SavedConnection> {
            vec![local(), staging(), production(), cache_local()]
        }

        fn current(connections: Vec<SavedConnection>, current: Option<ConnectionId>) -> NavInput {
            NavInput { connections, nav: NavState { current, ..nav_with() }, ..input() }
        }

        #[test]
        fn lists_local_and_staging_under_no_heading_then_the_heading_live_with_production() {
            let groups = switcher_groups(&[local(), staging(), production()], None, "");
            let found: Vec<(Option<String>, Vec<String>)> = groups
                .into_iter()
                .map(|group| (group.folder, group.rows.into_iter().map(|row| row.connection.name).collect()))
                .collect();
            assert_eq!(
                found,
                vec![
                    (None, vec!["Local".to_owned(), "Staging".to_owned()]),
                    (Some("Live".to_owned()), vec!["Production".to_owned()])
                ]
            );
        }

        #[test]
        fn shows_a_dot_that_turns_for_a_connection_that_is_reconnecting() {
            let reconnecting = SavedConnection {
                status: ConnectionStatus::Reconnecting { reason: "lost".to_owned() },
                ..connection("r", "R", EngineName::Mongodb)
            };
            assert_eq!(switcher_groups(&[reconnecting], None, "")[0].rows[0].dot, Dot::TurningWarning);
        }

        #[test]
        fn filters_by_name_folder_or_engine_whatever_the_case() {
            let names = |filter: &str| -> Vec<String> {
                switcher_groups(&connections(), None, filter)
                    .into_iter()
                    .flat_map(|group| group.rows.into_iter().map(|row| row.connection.name))
                    .collect()
            };
            assert_eq!(names("red"), vec!["Cache local".to_owned()]);
            assert_eq!(names("live"), vec!["Production".to_owned()]);
            let nav = NavInput { connections: connections(), ..input() };
            assert_eq!(switcher_view(&nav, "zz").empty.as_deref(), Some("No connection matches \"zz\"."));
        }

        #[test]
        fn with_no_saved_connection_reads_no_connections_yet_above_add_connection() {
            let view = switcher_view(&input(), "");
            assert_eq!(view.empty.as_deref(), Some("No connections yet."));
            assert_eq!(
                view.add,
                AddButton {
                    label: "Add connection".to_owned(),
                    element: "connection.add@connection-switcher".to_owned()
                }
            );
        }

        #[test]
        fn choosing_staging_whose_tab_orders_was_active_last_makes_orders_active_and_staging_current() {
            let tab = |id: &str, title: &str, last_active: f64| OpenTab {
                id: TabId::from(id),
                title: title.to_owned(),
                connection: Some(staging().id),
                last_active,
            };
            let nav = NavInput {
                tabs: vec![tab("t1", "users", 10.0), tab("t2", "orders", 20.0)],
                ..current(connections(), Some(local().id))
            };
            let outcome = outcome_json(&plan_for(&nav, &first_answers(json!({ "connection": "staging" }))));
            assert_eq!(outcome["kind"], "run");
            assert_eq!(
                outcome["plan"]["steps"],
                json!([
                    {
                        "kind": "app",
                        "text": "make Staging the current connection",
                        "action": "nav.make-current",
                        "args": { "connection": "staging" }
                    },
                    { "kind": "app", "text": "make the tab orders active", "action": "tab.activate", "args": { "tab": "t2" } }
                ])
            );
        }

        #[test]
        fn choosing_cache_local_with_no_tab_and_not_connected_opens_its_overview_and_connects_it() {
            let not_connected = SavedConnection { status: ConnectionStatus::NotConnected, ..cache_local() };
            let nav = NavInput { connections: vec![local(), not_connected], ..input() };
            let outcome = outcome_json(&plan_for(&nav, &first_answers(json!({ "connection": "cache-local" }))));
            assert_eq!(outcome["plan"]["steps"][0]["text"], "make Cache local the current connection");
            assert_eq!(outcome["plan"]["steps"][1]["text"], "open Overview of Cache local");
            assert_eq!(
                outcome["plan"]["after"],
                json!([{
                    "kind": "start",
                    "feature": "connection.connect",
                    "target": { "kind": "connection", "connection": "cache-local" }
                }])
            );
        }

        #[test]
        fn choosing_the_connection_already_current_only_closes_the_list() {
            let nav = current(connections(), Some(local().id));
            let outcome = outcome_json(&plan_for(&nav, &first_answers(json!({ "connection": "local" }))));
            assert_eq!(outcome["kind"], "run");
            assert_eq!(outcome["plan"]["steps"], json!([]));
        }

        #[test]
        fn asks_which_connection_when_none_is_given_with_the_current_one_selected() {
            let nav = current(connections(), Some(staging().id));
            let outcome = outcome_json(&plan_for(&nav, &first_answers(Json::Null)));
            assert_eq!(outcome["kind"], "ask");
            let field = &outcome["question"]["fields"][0];
            assert_eq!(field["kind"], "pick-one");
            assert_eq!(field["key"], "connection");
            assert_eq!(field["default"], "staging");
        }
    }
}
