//! Ported from `src/features/nav/types.ts`
//! What the nav area decides from: the app's state, with the saved connections and their states (connection.md) and the
//! open tabs (tab.md) as the nav area shows them. The features and their tests take a [`NavInput`].

use crate::connection::server_info::server_text;
use crate::settings::read::setting;
use crate::settings::types::SettingValue;
use crate::tab::title::{no_names, titled_tabs};
use datardo_shared::color::ConnectionColor;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, Answers, AppStep, NO_DANGER, Plan, Step, Undo};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::{ConnectionsState, LiveConnection};
use datardo_shared::state::nav::NavState;
use datardo_shared::state::runner::Work;
use datardo_shared::state::tabs::{TabShows, active_tab_of, connection_of_shows, tab_connection_of};
use serde::{Deserialize, Serialize};

/// What the server said it is when the connection connected.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ServerFacts {
    /// `8.0`, `7.2`.
    pub version: String,
    /// `standalone`, the name of the replica set (`rs0`), `sharded cluster`; for Redis `standalone` or `replica`.
    pub topology: String,
}

/// The state of a connection, as `connection.state` keeps it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ConnectionStatus {
    /// Not connected.
    NotConnected,
    /// Connecting.
    Connecting,
    /// Connected, to this server.
    Connected {
        /// What the server is.
        server: ServerFacts,
    },
    /// Reconnecting, for this reason.
    Reconnecting {
        /// Why.
        reason: String,
    },
    /// Failed, for this reason.
    Failed {
        /// Why.
        reason: String,
    },
}

/// A saved connection, as the nav area shows it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedConnection {
    /// Its identifier.
    pub id: ConnectionId,
    /// Its name.
    pub name: String,
    /// Its engine.
    pub engine: EngineName,
    /// Whether it is read-only.
    pub read_only: bool,
    /// Its state.
    pub status: ConnectionStatus,
    /// The folder it is shown in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Its color (`connection.set-color`), on the connection island and in the connection switcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// The Redis connection this MongoDB connection publishes its writes to (`connection.link-redis`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publishes_to: Option<ConnectionId>,
    /// `Some(false)` when the connection does not keep its undo history (`undo.per-connection`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeps_undo: Option<bool>,
}

/// What the page of the active tab has selected, for the inspector island (`nav.inspector`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspection {
    /// How many rows are selected.
    pub selected: u32,
    /// What the first row of the island says of one selected row: `orders · 65f1…a2c`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The line under **Nothing selected**: *Select a document to see it here.*
    pub empty_line: String,
    /// Since when the selected thing is being read, in milliseconds since 1970.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub loading_since: Option<f64>,
    /// The message of the read that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The active tab: what it shows, its section, what its page counts and what it has selected.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ActiveTab {
    /// What it shows (`tab.same-target`), as the scope bar, the path and Copy path need it.
    #[serde(flatten)]
    pub shows: TabShows,
    /// The tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<TabId>,
    /// The section shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// What the page counts, in the words of its feature: `2 of 1,204 documents · 38 ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<String>,
    /// What the inspector island shows, for a page that has something to inspect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspection: Option<Inspection>,
}

impl ActiveTab {
    /// An active tab that shows this, and nothing more.
    #[must_use]
    pub fn of(shows: TabShows) -> Self {
        Self { shows, tab: None, section: None, count: None, inspection: None }
    }
}

/// An open tab of a connection, for the connection switcher's plan.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenTab {
    /// The tab.
    pub id: TabId,
    /// Its title.
    pub title: String,
    /// Its connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
    /// When it was last active, in milliseconds since 1970.
    pub last_active: f64,
}

/// Everything the nav area decides from.
#[derive(Clone, PartialEq, Debug)]
pub struct NavInput {
    /// The nav part of the app's state.
    pub nav: NavState,
    /// The saved connections.
    pub connections: Vec<SavedConnection>,
    /// The open tabs.
    pub tabs: Vec<OpenTab>,
    /// The active tab.
    pub active_tab: ActiveTab,
    /// The work in progress.
    pub work: Vec<Work>,
    /// The zoom of the window, in percent (`window.zoom`).
    pub zoom: f64,
    /// How many scheduled tasks are running now (`task.show`).
    pub tasks_running: Option<usize>,
}

/// What the server is, as the nav area shows it: the first two numbers of the version and the topology.
fn server_facts(server: Option<&datardo_shared::connection::ServerInfo>) -> ServerFacts {
    let Some(server) = server else {
        return ServerFacts { version: String::new(), topology: String::new() };
    };
    let text = server_text(server);
    let mut parts = text.split(" · ");
    let version = parts.next().unwrap_or("");
    let topology = parts.next().unwrap_or("");
    ServerFacts { version: version.split(' ').skip(1).collect::<Vec<_>>().join(" "), topology: topology.to_owned() }
}

/// The state of a connection, as `connection.state` keeps it in the app's state.
#[must_use]
pub fn status_of(live: Option<&LiveConnection>) -> ConnectionStatus {
    let reason = || live.and_then(|live| live.reason.clone()).unwrap_or_default();
    match live.map_or(ConnectionStateName::NotConnected, |live| live.state) {
        ConnectionStateName::NotConnected => ConnectionStatus::NotConnected,
        ConnectionStateName::Connecting => ConnectionStatus::Connecting,
        ConnectionStateName::Connected => {
            ConnectionStatus::Connected { server: server_facts(live.and_then(|live| live.server.as_ref())) }
        }
        ConnectionStateName::Reconnecting => ConnectionStatus::Reconnecting { reason: reason() },
        ConnectionStateName::Failed => ConnectionStatus::Failed { reason: reason() },
    }
}

/// The saved connections as the nav area shows them, in the order they were saved, with their states.
#[must_use]
pub fn nav_connections(connections: &ConnectionsState) -> Vec<SavedConnection> {
    connections
        .saved
        .iter()
        .map(|view| {
            let saved = &view.saved;
            SavedConnection {
                id: saved.id.clone(),
                name: saved.name.clone(),
                engine: saved.engine,
                read_only: saved.read_only,
                status: status_of(connections.live.get(saved.id.as_str())),
                folder: saved.folder.clone(),
                color: saved.color.clone(),
                publishes_to: saved.publishes_to.clone(),
                keeps_undo: if saved.keeps_undo { None } else { Some(false) },
            }
        })
        .collect()
}

/// The zoom of the window, in percent, as the settings say it.
fn zoom_of(state: &AppState) -> f64 {
    match setting(&state.settings, "datardo.window.zoom") {
        Ok(SettingValue::Number(zoom)) => zoom,
        _ => 100.0,
    }
}

/// What the nav area decides from, in the app's state as it is now: the saved connections and their states
/// (connection.md), the open tabs and the active one (tab.md). With no tab open, the main island stands for Home.
#[must_use]
pub fn nav_input(state: &AppState) -> NavInput {
    let titles = titled_tabs(&state.tabs.tabs, &no_names);
    let title_of = |id: &TabId| titles.iter().find(|(tab, _)| tab == id).map(|(_, title)| title.clone());
    let active_tab = match active_tab_of(&state.tabs) {
        None => ActiveTab::of(TabShows::App { page: "home".to_owned(), edits: None, engine: None, folder: None }),
        Some(active) => ActiveTab {
            shows: active.shows.clone(),
            tab: Some(active.id.clone()),
            section: active.section.clone(),
            count: None,
            inspection: None,
        },
    };
    NavInput {
        nav: state.nav.clone(),
        connections: nav_connections(&state.connections),
        tabs: state
            .tabs
            .tabs
            .iter()
            .map(|tab| OpenTab {
                id: tab.id.clone(),
                title: title_of(&tab.id).unwrap_or_default(),
                connection: tab_connection_of(tab).cloned(),
                last_active: tab.last_active,
            })
            .collect(),
        active_tab,
        work: state.runner.work.clone(),
        zoom: zoom_of(state),
        tasks_running: Some(state.tasks.running.len()),
    }
}

/// Why the plans of this area cannot be undone, as their cards say.
pub const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";

/// A plan of app steps that runs at once and writes nothing to a deployment, as every Operation of this area.
#[must_use]
pub fn app_plan(title: &str, steps: Vec<Step>, after: Vec<After>) -> Plan {
    Plan {
        title: title.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: NOTHING_RECORDED.to_owned() },
        publishes: false,
        after,
    }
}

/// One app step: its text, as the plan shows it, the action the main process carries out, and its arguments.
#[must_use]
pub fn app_step(step_text: &str, action: &str, args: Json) -> Step {
    Step::App(AppStep { text: step_text.to_owned(), on_failure: None, group: None, action: action.to_owned(), args })
}

/// The arguments an Operation was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> JsonObject {
    match answers.get("args") {
        Some(Json::Object(args)) => args.clone(),
        _ => JsonObject::new(),
    }
}

/// The text a field of a Read's arguments holds, when the arguments are an object and the field a text.
#[must_use]
pub fn text_arg<'a>(args: &'a Json, name: &str) -> Option<&'a str> {
    args.as_object()?.get(name)?.as_str()
}

/// The connection a tab belongs to, or none for a tab of the app.
#[must_use]
pub fn tab_connection(tab: &TabShows) -> Option<&ConnectionId> {
    connection_of_shows(tab)
}

/// A saved connection by its identifier, when it is still saved.
#[must_use]
pub fn find_connection<'a>(
    connections: &'a [SavedConnection],
    id: Option<&ConnectionId>,
) -> Option<&'a SavedConnection> {
    let id = id?;
    connections.iter().find(|connection| &connection.id == id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_active_tab_crosses_as_the_object_typescript_spreads() {
        let tab = ActiveTab {
            section: Some("Indexes".to_owned()),
            ..ActiveTab::of(TabShows::Collection {
                connection: ConnectionId::from("local"),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                view: None,
            })
        };
        assert_eq!(
            serde_json::to_value(&tab).unwrap(),
            json!({ "kind": "collection", "connection": "local", "database": "shop", "collection": "orders", "section": "Indexes" })
        );
    }
}
