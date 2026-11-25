//! The app's state and the one function that changes it (architecture, "State"; R3.3). The core holds the state and
//! changes it only through [`reduce`]; it sends each event to the window, which reduces the same events into its
//! mirror of the state in TypeScript. The state and the events therefore cross as exactly the JSON of
//! `src/shared/state/*.ts`.
//!
//! The state is made of parts, one per area that needs one, in a module of their own. Each part has its state, its
//! initial value, its events (each tagged with its `slice` in [`AppEvent`]) and its reducer. Ported from
//! `src/shared/state/index.ts`.

pub mod app;
pub mod connections;
pub mod consoles;
mod js;
pub mod mcp;
pub mod nav;
pub mod oplog;
pub mod palette;
pub mod playgrounds;
pub mod pubsub;
pub mod record;
pub mod relation;
pub mod runner;
pub mod saved_query;
pub mod schema;
pub mod search;
pub mod settings;
pub mod table;
pub mod tabs;
pub mod tasks;
pub mod undo;
pub mod watch;
pub mod window;

pub use js::JsNumber;
pub use record::Record;

use serde::{Deserialize, Serialize};

/// Everything the window shows and the features decide from, apart from the results of reads.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct AppState {
    pub app: app::AppInfoState,
    pub settings: settings::SettingsState,
    pub runner: runner::RunnerState,
    pub window: window::WindowState,
    pub nav: nav::NavState,
    pub connections: connections::ConnectionsState,
    pub tabs: tabs::TabsState,
    pub palette: palette::PaletteState,
    pub undo: undo::UndoState,
    pub oplog: oplog::OplogState,
    pub table: table::TableState,
    pub playgrounds: playgrounds::PlaygroundsState,
    pub consoles: consoles::ConsolesState,
    pub saved_query: saved_query::SavedQueryState,
    pub mcp: mcp::McpState,
    pub watch: watch::WatchPages,
    pub pubsub_pages: pubsub::PubSubPages,
    pub search: search::SearchState,
    pub relation: relation::RelationState,
    pub tasks: tasks::TasksState,
    pub schema: schema::SchemaState,
}

/// Every change to the app's state: tagged by `slice`, then by the part's own tag (`type`, or `kind` for `watch`):
/// `{ "slice": "tabs", "type": "activated", "tab": "tab-2", "at": 1000 }`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "slice", rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum AppEvent {
    App(app::AppInfoEvent),
    Settings(settings::SettingsEvent),
    Runner(runner::RunnerEvent),
    Window(window::WindowEvent),
    Nav(nav::NavEvent),
    Connections(connections::ConnectionsEvent),
    Tabs(tabs::TabsEvent),
    Palette(palette::PaletteEvent),
    Undo(undo::UndoEvent),
    Oplog(oplog::OplogStateEvent),
    Table(table::TableEvent),
    Playgrounds(playgrounds::PlaygroundsEvent),
    Consoles(consoles::ConsolesEvent),
    SavedQuery(saved_query::SavedQueryEvent),
    Mcp(mcp::McpEvent),
    Watch(watch::WatchStateEvent),
    #[serde(rename = "pubsub")]
    PubSub(pubsub::PubSubEvent),
    Search(search::SearchStateEvent),
    Relation(relation::RelationStateEvent),
    Tasks(tasks::TasksEvent),
    Schema(schema::SchemaEvent),
}

/// The state at start, before anything is loaded.
#[must_use]
pub fn initial_state() -> AppState {
    AppState {
        app: app::initial_app_info(),
        settings: settings::initial_settings_state(),
        runner: runner::initial_runner_state(),
        window: window::initial_window_state(),
        nav: nav::initial_nav_state(),
        connections: connections::initial_connections_state(),
        tabs: tabs::initial_tabs_state(),
        palette: palette::initial_palette_state(),
        undo: undo::initial_undo_state(),
        oplog: oplog::initial_oplog_state(),
        table: table::initial_table_state(),
        playgrounds: playgrounds::initial_playgrounds_state(),
        consoles: consoles::initial_consoles_state(),
        saved_query: saved_query::initial_saved_query_state(),
        mcp: mcp::initial_mcp_state(),
        watch: watch::initial_watch_state(),
        pubsub_pages: pubsub::initial_pubsub_pages(),
        search: search::initial_search_state(),
        relation: relation::initial_relation_state(),
        tasks: tasks::initial_tasks_state(),
        schema: schema::initial_schema_state(),
    }
}

/// The one function that changes the app's state. It takes the state and gives it back with the part of the event
/// changed; the other parts are moved, not copied. To keep the state before, clone it first.
#[must_use]
pub fn reduce(mut state: AppState, event: &AppEvent) -> AppState {
    reduce_in_place(&mut state, event);
    state
}

/// Changes the app's state where it is: [`reduce`] for a state held behind a reference (`Arc::make_mut`).
pub fn reduce_in_place(state: &mut AppState, event: &AppEvent) {
    use std::mem::take;
    match event {
        AppEvent::App(event) => state.app = app::reduce_app_info(take(&mut state.app), event),
        AppEvent::Settings(event) => state.settings = settings::reduce_settings(take(&mut state.settings), event),
        AppEvent::Runner(event) => state.runner = runner::reduce_runner(take(&mut state.runner), event),
        AppEvent::Window(event) => state.window = window::reduce_window(take(&mut state.window), event),
        AppEvent::Nav(event) => state.nav = nav::reduce_nav(take(&mut state.nav), event),
        AppEvent::Connections(event) => {
            state.connections = connections::reduce_connections(take(&mut state.connections), event);
        }
        AppEvent::Tabs(event) => state.tabs = tabs::reduce_tabs(take(&mut state.tabs), event),
        AppEvent::Palette(event) => state.palette = palette::reduce_palette(take(&mut state.palette), event),
        AppEvent::Undo(event) => state.undo = undo::reduce_undo(take(&mut state.undo), event),
        AppEvent::Oplog(event) => state.oplog = oplog::reduce_oplog(take(&mut state.oplog), event),
        AppEvent::Table(event) => state.table = table::reduce_table(take(&mut state.table), event),
        AppEvent::Playgrounds(event) => {
            state.playgrounds = playgrounds::reduce_playgrounds(take(&mut state.playgrounds), event);
        }
        AppEvent::Consoles(event) => state.consoles = consoles::reduce_consoles(take(&mut state.consoles), event),
        AppEvent::SavedQuery(event) => {
            state.saved_query = saved_query::reduce_saved_query(take(&mut state.saved_query), event);
        }
        AppEvent::Mcp(event) => state.mcp = mcp::reduce_mcp(take(&mut state.mcp), event),
        AppEvent::Watch(event) => state.watch = watch::reduce_watch(take(&mut state.watch), event),
        AppEvent::PubSub(event) => state.pubsub_pages = pubsub::reduce_pubsub(take(&mut state.pubsub_pages), event),
        AppEvent::Search(event) => state.search = search::reduce_search(take(&mut state.search), event),
        AppEvent::Relation(event) => state.relation = relation::reduce_relation(take(&mut state.relation), event),
        AppEvent::Tasks(event) => state.tasks = tasks::reduce_tasks(take(&mut state.tasks), event),
        AppEvent::Schema(event) => state.schema = schema::reduce_schema(take(&mut state.schema), event),
    }
}
