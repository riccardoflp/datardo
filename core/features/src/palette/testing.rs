//! What the tests of Go to and Home start from (`test/unit/palette/harness.ts`): the tab area's harness (the
//! connections Local, Cache local and Staging, the tabs opened by the tab area's own actions), with the recent places
//! of Go to kept as its actions keep them, and the list of every command.

use super::recent::{with_place, with_saved_only};
use super::run_command::{offered_commands, registered_commands as every_command};
use super::types::{CollectionName, CollectionNameKind, KnownCollections, OfferedCommand, PaletteKnowledge};
use crate::command::Command;
use crate::tab::testing::{Harness, saved, set_state};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{OperationFeature, Outcome, Step};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::palette::RecentPlace;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

pub(crate) use crate::tab::testing::{cache_local, collection, home, keys, local, orders, users};

/// Staging, on MongoDB, in the folder Dev.
pub(crate) fn staging() -> ConnectionView {
    let mut staging = saved("staging", "Staging", EngineName::Mongodb);
    staging.saved.folder = Some("Dev".to_owned());
    staging.saved.hosts = "staging.example.com:27017".to_owned();
    staging
}

/// The app's state with Local, Cache local and Staging saved, nothing open, nothing connected.
pub(crate) fn harness() -> AppState {
    PaletteHarness::new().tabs.state
}

/// The commands of every area, in the order Go to lists them (`src/features/commands.ts`). The areas whose commands
/// are not ported yet (`server`, `index`, `codegen`, `advisor`) are left out.
pub(crate) fn registered_commands() -> Vec<Command> {
    [
        crate::window::commands::commands(),
        crate::nav::commands::commands(),
        crate::connection::commands::commands(),
        crate::runner::commands::commands(),
        crate::settings::commands::commands(),
        crate::tab::commands::commands(),
        super::commands::area_commands(),
        crate::home::commands::commands(),
        crate::tree::commands::commands(),
        crate::undo::commands::commands(),
        crate::query::commands::commands(),
        crate::table::commands::commands(),
        crate::key::commands::commands(),
        crate::aggregate::commands::area_commands(),
        crate::playground::commands::commands(),
        crate::document::commands::commands(),
        crate::value::commands::commands(),
        crate::console::commands::commands(),
        crate::saved_query::commands::commands(),
        crate::manage::commands::commands(),
        crate::field::commands::commands(),
        crate::gridfs::commands::area_commands(),
        crate::mcp::commands::commands(),
        crate::transfer::commands::commands(),
        crate::backup::commands::commands(),
        crate::history::commands::commands(),
        crate::watch::commands::commands(),
        crate::pubsub::commands::commands(),
        crate::user::commands::area_commands(),
        crate::search::commands::area_commands(),
        crate::relation::commands::area_commands(),
        crate::compare::commands::area_commands(),
        crate::structure::commands::area_commands(),
        crate::task::commands::commands(),
        crate::schema::commands::commands(),
        crate::explain::commands::commands(),
        crate::chart::commands::commands(),
        crate::monitor::commands::commands(),
    ]
    .concat()
}

/// The tab area's harness, whose steps also keep the recent places, as `palette.remember-place` and the window
/// following the active tab do (`rememberPlace`).
pub(crate) struct PaletteHarness {
    /// The tab area's harness.
    pub(crate) tabs: Harness,
    /// When the next place is remembered: one more each time, in the place of `Date.now()`.
    at: f64,
}

impl PaletteHarness {
    /// Local, Cache local and Staging saved, nothing open.
    pub(crate) fn new() -> Self {
        Self { tabs: Harness::of(vec![local(), cache_local(), staging()]), at: 0.0 }
    }

    /// Makes the place of a tab the most recent one (`rememberPlace`).
    fn remember(&mut self, tab: &TabId) {
        let Some(tab) = self.tabs.state.tabs.tabs.iter().find(|each| &each.id == tab) else { return };
        self.at += 1.0;
        let place = RecentPlace { shows: tab.shows.clone(), section: tab.section.clone(), at: self.at };
        let state = &mut self.tabs.state;
        state.palette.recent = with_place(&state.palette.recent, place, state.app.platform);
    }

    /// Remembers the active tab when it changed (`followActive`).
    fn follow(&mut self, before: Option<TabId>) {
        let active = active_tab_of(&self.tabs.state.tabs).map(|tab| tab.id.clone());
        if let Some(active) = active.filter(|active| Some(active) != before.as_ref()) {
            self.remember(&active);
        }
    }

    /// Opens a tab, as `tab.open` does.
    pub(crate) fn open(&mut self, shows: &TabShows) {
        let before = self.tabs.state.tabs.active.clone();
        self.tabs.open(shows, false);
        self.follow(before);
    }

    /// Plans with the feature, started with `args`, and carries out its app steps, `palette.remember-place` too.
    pub(crate) fn start(&mut self, feature: OperationFeature, args: Json) -> Outcome {
        let before = self.tabs.state.tabs.active.clone();
        let outcome = self.tabs.start(feature, args);
        self.follow(before);
        if let Outcome::Run { plan } = &outcome {
            for step in &plan.steps {
                if let Step::App(step) = step
                    && step.action == "palette.remember-place"
                    && let Some(tab) = step.args.get("tab").and_then(Json::as_str)
                {
                    self.remember(&TabId::from(tab));
                }
            }
        }
        outcome
    }

    /// Makes a connection connected, as `connection.state` would.
    pub(crate) fn connect(&mut self, connection: &ConnectionId) {
        let state = std::mem::take(&mut self.tabs.state);
        self.tabs.state = set_state(state, connection, ConnectionStateName::Connected);
    }

    /// Makes a connection the current one.
    pub(crate) fn make_current(&mut self, connection: &ConnectionId) {
        self.tabs.state.nav.current = Some(connection.clone());
    }

    /// Removes a saved connection, and the recent places of the connections no longer saved (`forgetRemoved`).
    pub(crate) fn remove_connection(&mut self, connection: &ConnectionId) {
        let state = &mut self.tabs.state;
        state.connections.saved.retain(|each| &each.saved.id != connection);
        let saved: Vec<ConnectionId> = state.connections.saved.iter().map(|each| each.saved.id.clone()).collect();
        state.palette.recent = with_saved_only(&state.palette.recent, |each| saved.contains(each));
    }
}

/// A collection name read by `palette.find-collections`.
pub(crate) fn named(database: &str, name: &str, kind: CollectionNameKind) -> CollectionName {
    CollectionName { database: database.to_owned(), name: name.to_owned(), kind }
}

/// What the window knows: the names read for some connections, and the commands offered in this state.
pub(crate) fn knowledge_of(state: &AppState, collections: &[(ConnectionId, Vec<CollectionName>)]) -> PaletteKnowledge {
    PaletteKnowledge {
        collections: collections
            .iter()
            .map(|(id, names)| {
                (id.as_str().to_owned(), KnownCollections { names: names.clone(), more: false, at: 0.0 })
            })
            .collect(),
        commands: offered_commands(&every_command(), state, state.app.platform)
            .into_iter()
            .map(|entry| OfferedCommand { id: entry.id, title: entry.title, key: entry.shown_key })
            .collect(),
        saved_queries: None,
    }
}

/// What the TypeScript gives for a case of `scripts/fixtures/palette.ts` (`palette.json`).
#[track_caller]
pub(crate) fn typescript(case: &str) -> Json {
    let all: Json = match serde_json::from_str(include_str!("../../tests/fixtures/palette/palette.json")) {
        Ok(all) => all,
        Err(error) => panic!("palette.json: {error}"),
    };
    match all.get(case) {
        Some(value) => value.clone(),
        None => panic!("palette.json has no {case}"),
    }
}

/// Asserts that a value is the JSON the TypeScript gives for a case, its keys in the same order.
#[track_caller]
pub(crate) fn assert_written<T: serde::Serialize + ?Sized>(actual: &T, case: &str) {
    assert_same_text(&shows_sorted(to_json(actual)), &shows_sorted(typescript(case)), case);
}

/// The value with the keys of each page shown in a tab (`{ kind: 'page', … }`) sorted: `datardo_shared`'s `TabShows`
/// writes them in the order of its declaration (`title` before `page`), while `palette.sources` writes `page` first.
fn shows_sorted(value: Json) -> Json {
    match value {
        Json::Array(items) => Json::Array(items.into_iter().map(shows_sorted).collect()),
        Json::Object(object) => {
            let page = object.get("kind").and_then(Json::as_str) == Some("page") && object.contains_key("connection");
            let mut entries: Vec<(String, Json)> =
                object.into_iter().map(|(key, each)| (key, shows_sorted(each))).collect();
            if page {
                entries.sort_by(|one, other| one.0.cmp(&other.0));
            }
            Json::Object(entries.into_iter().collect())
        }
        other => other,
    }
}

/// Asserts that two values are the same JSON, their keys in the same order.
#[track_caller]
pub(crate) fn assert_same_text(actual: &Json, expected: &Json, case: &str) {
    let actual = serde_json::to_string_pretty(actual).unwrap_or_default();
    let expected = serde_json::to_string_pretty(expected).unwrap_or_default();
    if actual != expected {
        let (one, other): (Vec<&str>, Vec<&str>) = (actual.lines().collect(), expected.lines().collect());
        let at = one.iter().zip(&other).take_while(|(one, other)| one == other).count();
        let around = |lines: &[&str]| lines[at.saturating_sub(6)..(at + 6).min(lines.len())].join("\n");
        panic!("{case}, at line {at}:\nactual:\n{}\nexpected:\n{}", around(&one), around(&other));
    }
}

/// A recorded reply of MongoDB (`test/fixtures/replies/`).
#[track_caller]
pub(crate) fn mongo_recorded(name: &str) -> Json {
    let text = match name {
        "mongodb-8.2-listDatabases" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-listDatabases.json"),
        "mongodb-8.2-listCollections" => {
            include_str!("../../../../test/fixtures/replies/mongodb-8.2-listCollections.json")
        }
        _ => panic!("no recorded reply {name}"),
    };
    crate::connection::testing::mongo_reply(text)
}
