//! Ported from `src/features/console/show.ts`
//! Feature: console.show
//!
//! The console tab of a Redis connection: the toolbar with the console's database as a menu, **Clear output** and the
//! notice that commands run here are not recorded in the undo history; the output; the input. One tab per connection,
//! on a connection of its own to the server. `view` says what the tab shows; `plan` is what **Console** of the tree
//! island and Go to start: it opens the tab, connecting the connection first when it is not connected.

use super::output::duration_text;
use super::session::prompt_of;
use super::text;
use super::types::{ConsoleState, Protocol, console_connection};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Undo, run};
use datardo_shared::ids::FeatureId;
use datardo_shared::state::AppState;
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::state::consoles::ConsoleStatus;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The status line shows a command as work in progress once it has run for 400 ms (Datardo's choice).
pub const WORK_SHOWN_AFTER_MS: u64 = 400;

/// One database of the menu: `db3`, and the line it runs, `SELECT 3`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DatabaseChoice {
    /// `db3`.
    pub label: String,
    /// `SELECT 3`.
    pub line: String,
    /// Whether it is the console's database.
    pub chosen: bool,
}

/// The database menu of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct DatabaseMenu {
    /// **Database**.
    pub label: String,
    /// `db0`.
    pub value: String,
    /// The databases.
    pub choices: Vec<DatabaseChoice>,
    /// `console.run`.
    pub feature: &'static str,
    /// `console.run@toolbar`.
    pub element: &'static str,
}

/// **Clear output** of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ClearButton {
    /// **Clear output**.
    pub label: String,
    /// `console.clear`.
    pub feature: &'static str,
    /// `console.clear@toolbar`.
    pub element: &'static str,
}

/// The toolbar of the console tab.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ConsoleToolbar {
    /// The database menu.
    pub database: DatabaseMenu,
    /// **Clear output**.
    pub clear: ClearButton,
    /// The notice.
    pub notice: String,
}

/// Where the console is, as the tab shows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ConsoleViewState {
    Connecting,
    Empty,
    Running,
    Ready,
    Closed,
}

/// What the console tab shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleView {
    /// **Console**.
    pub title: String,
    /// The toolbar.
    pub toolbar: ConsoleToolbar,
    /// Where the console is.
    pub state: ConsoleViewState,
    /// The prompt.
    pub prompt: String,
    /// **Read-only** on the status line, for a read-only connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<String>,
    /// *db0 · RESP3 · 12 ms*
    pub status: String,
}

/// What the tab is drawn from: its console, the connection's read-only, the databases the tree island shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleShowInput {
    /// The console.
    pub console: ConsoleState,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// The databases the tree island shows.
    pub databases: Vec<u32>,
}

fn state_of(console: &ConsoleState) -> ConsoleViewState {
    match console.status {
        ConsoleStatus::Connecting => ConsoleViewState::Connecting,
        ConsoleStatus::Running => ConsoleViewState::Running,
        ConsoleStatus::Closed => ConsoleViewState::Closed,
        ConsoleStatus::Ready if console.entries.is_empty() => ConsoleViewState::Empty,
        ConsoleStatus::Ready => ConsoleViewState::Ready,
    }
}

/// Feature: console.show — what the console tab shows.
#[must_use]
pub fn view(input: &ConsoleShowInput) -> ConsoleView {
    let console = &input.console;
    let database = console.session.database;
    let mut databases = input.databases.clone();
    if !databases.contains(&database) {
        databases.push(database);
    }
    databases.sort_unstable();
    let protocol = match console.session.protocol {
        Protocol::Resp2 => 2,
        Protocol::Resp3 => 3,
    };
    let took = console.last_reply_ms.map(duration_text);
    ConsoleView {
        title: text::show::TITLE.to_owned(),
        toolbar: ConsoleToolbar {
            database: DatabaseMenu {
                label: text::show::DATABASE.to_owned(),
                value: format!("db{database}"),
                choices: databases
                    .iter()
                    .map(|each| DatabaseChoice {
                        label: format!("db{each}"),
                        line: format!("SELECT {each}"),
                        chosen: *each == database,
                    })
                    .collect(),
                feature: "console.run",
                element: "console.run@toolbar",
            },
            clear: ClearButton {
                label: text::show::CLEAR_OUTPUT.to_owned(),
                feature: "console.clear",
                element: "console.clear@toolbar",
            },
            notice: if input.read_only {
                format!("{} {}", text::show::NOTICE, text::show::READ_ONLY_NOTICE)
            } else {
                text::show::NOTICE.to_owned()
            },
        },
        state: state_of(console),
        prompt: prompt_of(&console.session),
        read_only: input.read_only.then(|| text::show::READ_ONLY.to_owned()),
        status: text::show::status(database, protocol, took.as_deref()),
    }
}

/// Whether **Console** is offered: the connection is a Redis connection.
#[must_use]
pub fn is_offered(state: &AppState, connection: &str) -> bool {
    state.connections.saved.iter().any(|each| each.saved.id == connection && each.saved.engine == EngineName::Redis)
}

/// Feature: console.show — opens the console tab of the Redis connection, connecting it first when it is not.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let id = console_connection(context).or_else(|| context.state.nav.current.clone());
    let connection = id.and_then(|id| saved_connection(&context.state.connections, &id));
    let mut after = vec![];
    if let Some(connection) = connection.filter(|connection| connection.saved.engine == EngineName::Redis) {
        let target = Target::Connection { connection: connection.saved.id.clone() };
        if connection_state(&context.state.connections, &connection.saved.id) != ConnectionStateName::Connected {
            after.push(After::Start {
                feature: FeatureId::from("connection.connect"),
                target: target.clone(),
                args: None,
            });
        }
        after.push(After::Start {
            feature: FeatureId::from("tab.open"),
            target,
            args: Some(json!({ "shows": { "kind": "console", "connection": connection.saved.id } })),
        });
    }
    Ok(run(Plan {
        title: text::show::TITLE.to_owned(),
        steps: vec![],
        danger: Danger::None,
        touches: None,
        undo: Undo::Cannot { cannot: text::connect::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after,
    }))
}

/// Feature: console.show.
pub const SHOW: OperationFeature = OperationFeature { id: "console.show", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::testing::{
        cache_local, cache_production, console_context, console_on, console_state, mongo_connection, plan_of,
    };
    use crate::console::types::{ConsoleSession, OutputEntry};
    use datardo_shared::json::to_json;
    use datardo_shared::state::record::Record;

    fn shown(console: ConsoleState, read_only: bool, databases: Vec<u32>) -> ConsoleView {
        view(&ConsoleShowInput { console, read_only, databases })
    }

    mod console_show {
        use super::*;

        #[test]
        fn opens_the_tab_console_of_cache_local_connecting_it_first_when_it_is_not() {
            let context = console_context("console.show", console_state(vec![], "7.2.4"), &cache_local());
            let opened = plan_of(plan(&context, &Answers::new()));
            assert!(opened.steps.is_empty());
            assert_eq!(
                to_json(&opened.after),
                json!([{
                    "kind": "start",
                    "feature": "tab.open",
                    "target": { "kind": "connection", "connection": "c-cache" },
                    "args": { "shows": { "kind": "console", "connection": "c-cache" } },
                }])
            );
            let mut disconnected = console_state(vec![], "7.2.4");
            disconnected.connections.live = Record::new();
            let context = console_context("console.show", disconnected, &cache_local());
            let kinds: Vec<_> = to_json(&plan_of(plan(&context, &Answers::new())).after)
                .as_array()
                .unwrap()
                .iter()
                .map(|each| each["kind"].clone())
                .collect();
            assert_eq!(kinds, [json!("start"), json!("start")]);
        }

        #[test]
        fn is_not_offered_with_a_mongodb_connection_current() {
            let orders = mongo_connection(json!({ "id": "c-orders" }));
            let mut state = console_state(vec![], "7.2.4");
            state.connections.saved = vec![cache_local(), orders];
            assert!(!is_offered(&state, "c-orders"));
            assert!(is_offered(&state, "c-cache"));
        }

        #[test]
        fn reads_the_notice_and_on_cache_production_the_notice_that_it_is_read_only() {
            let local = shown(console_on(&cache_local()), false, vec![0]);
            assert_eq!(local.toolbar.notice, "Commands run here are not recorded in the undo history.");
            let production = shown(console_on(&cache_production()), true, vec![0]);
            assert_eq!(
                production.toolbar.notice,
                "Commands run here are not recorded in the undo history. This connection is read-only: commands that write are refused."
            );
            assert_eq!(production.read_only.as_deref(), Some("Read-only"));
        }

        #[test]
        fn shows_the_prompt_db0_on_the_database_0_and_db2_on_the_database_2() {
            assert_eq!(shown(console_on(&cache_local()), false, vec![0]).prompt, "db0>");
            let on_two = ConsoleState {
                session: ConsoleSession { database: 2, ..console_on(&cache_local()).session },
                ..console_on(&cache_local())
            };
            assert_eq!(shown(on_two, false, vec![0]).prompt, "db2>");
        }

        #[test]
        fn offers_db3_in_the_database_menu_which_runs_select_3_and_says_db0_resp3_12_ms() {
            let ping = OutputEntry {
                id: 1,
                prompt: "db0>".into(),
                line: "PING".into(),
                sent_at: 0.0,
                took_ms: Some(0.4),
                reply: None,
                protocol: Protocol::Resp3,
                refusal: None,
                failure: None,
                notes: vec![],
            };
            let console = ConsoleState { last_reply_ms: Some(12.0), entries: vec![ping], ..console_on(&cache_local()) };
            let shown = shown(console, false, vec![3, 0]);
            assert_eq!(shown.toolbar.database.value, "db0");
            assert_eq!(shown.toolbar.database.element, "console.run@toolbar");
            assert_eq!(
                to_json(&shown.toolbar.database.choices),
                json!([
                    { "label": "db0", "line": "SELECT 0", "chosen": true },
                    { "label": "db3", "line": "SELECT 3", "chosen": false },
                ])
            );
            assert_eq!(shown.status, "db0 · RESP3 · 12 ms");
            assert_eq!(shown.state, ConsoleViewState::Ready);
            assert_eq!(shown.title, "Console");
        }
    }
}
