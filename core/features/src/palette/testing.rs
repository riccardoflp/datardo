//! What the tests of Go to and Home start from (`test/unit/palette/harness.ts`): the tab area's harness (the
//! connections Local, Cache local and Staging, the tabs opened by the tab area's own actions), with the recent places
//! of Go to kept as its actions keep them, and the list of every command.

use super::recent::{with_place, with_saved_only};
use crate::command::Command;
use crate::tab::testing::{Harness, cache_local, local, saved};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{OperationFeature, Outcome, Step};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::palette::RecentPlace;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

pub(crate) use crate::tab::testing::{collection, home, orders, users};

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

    /// Removes a saved connection, and the recent places of the connections no longer saved (`forgetRemoved`).
    pub(crate) fn remove_connection(&mut self, connection: &ConnectionId) {
        let state = &mut self.tabs.state;
        state.connections.saved.retain(|each| &each.saved.id != connection);
        let saved: Vec<ConnectionId> = state.connections.saved.iter().map(|each| each.saved.id.clone()).collect();
        state.palette.recent = with_saved_only(&state.palette.recent, |each| saved.contains(each));
    }
}
