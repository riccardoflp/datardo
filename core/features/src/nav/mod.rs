//! Ported from `src/features/nav/index.ts`
//! How the window is laid out and navigated (`src/features/nav`). [`features`] lists the Operations and the Reads of
//! the nav area, as the runner starts them; Derivations and views are not listed.

pub mod back;
pub mod commands;
pub mod copy_path;
pub mod current_connection;
pub mod inspector;
pub mod layout;
pub mod open_on_another_connection;
pub mod path;
pub mod pin;
pub mod ping;
pub mod resize;
pub mod switch_connection;
pub mod text;
pub mod toggle_explorer;
pub mod toggle_inspector;
pub mod types;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(toggle_explorer::TOGGLE_EXPLORER),
        RunnableFeature::Operation(pin::PIN),
        RunnableFeature::Operation(copy_path::COPY_PATH),
        RunnableFeature::Operation(open_on_another_connection::OPEN_ON_ANOTHER_CONNECTION),
        RunnableFeature::Read(open_on_another_connection::SIDE_READ),
        RunnableFeature::Operation(switch_connection::SWITCH_CONNECTION),
        RunnableFeature::Operation(back::BACK),
        RunnableFeature::Read(ping::PING),
        RunnableFeature::Operation(resize::RESIZE),
        RunnableFeature::Operation(toggle_inspector::TOGGLE_INSPECTOR),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod testing {
    //! What the unit tests of the nav area start from (`test/unit/nav/inputs.ts`): saved connections, an active tab,
    //! the nav state, and a context on the app's state with that nav state.

    use super::types::{ActiveTab, ConnectionStatus, Inspection, NavInput, SavedConnection, ServerFacts};
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::feature::{Context, Outcome, Platform, StartedBy};
    use datardo_shared::ids::{ConnectionId, FeatureId};
    use datardo_shared::json::{Json, to_json};
    use datardo_shared::state::initial_state;
    use datardo_shared::state::nav::{NavState, initial_nav_state};
    use datardo_shared::state::tabs::TabShows;
    use datardo_shared::target::Target;
    use std::sync::Arc;

    /// A connected server.
    fn connected(version: &str, topology: &str) -> ConnectionStatus {
        ConnectionStatus::Connected {
            server: ServerFacts { version: version.to_owned(), topology: topology.to_owned() },
        }
    }

    /// A saved connection, not connected.
    pub fn connection(id: &str, name: &str, engine: EngineName) -> SavedConnection {
        SavedConnection {
            id: ConnectionId::from(id),
            name: name.to_owned(),
            engine,
            read_only: false,
            status: ConnectionStatus::NotConnected,
            folder: None,
            color: None,
            publishes_to: None,
            keeps_undo: None,
        }
    }

    /// Local (MongoDB), connected to 8.0, replica set rs0.
    pub fn local() -> SavedConnection {
        SavedConnection { status: connected("8.0", "rs0"), ..connection("local", "Local", EngineName::Mongodb) }
    }

    /// Staging (MongoDB).
    pub fn staging() -> SavedConnection {
        connection("staging", "Staging", EngineName::Mongodb)
    }

    /// Production (MongoDB, in Live).
    pub fn production() -> SavedConnection {
        SavedConnection {
            folder: Some("Live".to_owned()),
            ..connection("production", "Production", EngineName::Mongodb)
        }
    }

    /// Cache local (Redis), connected to 7.2, standalone.
    pub fn cache_local() -> SavedConnection {
        SavedConnection {
            status: connected("7.2", "standalone"),
            ..connection("cache-local", "Cache local", EngineName::Redis)
        }
    }

    /// A page of the app.
    pub fn app(page: &str) -> TabShows {
        TabShows::App { page: page.to_owned(), edits: None, engine: None, folder: None }
    }

    /// A keys tab of a connection, separated by `:`.
    pub fn keys_of(connection: &SavedConnection, database: u32, namespace: Option<&str>) -> TabShows {
        TabShows::Keys {
            connection: connection.id.clone(),
            database,
            namespace: namespace.map(str::to_owned),
            separator: ":".to_owned(),
        }
    }

    /// The collection tab of `shop.orders` on Local, nothing selected.
    pub fn orders_tab() -> ActiveTab {
        ActiveTab {
            inspection: Some(Inspection {
                selected: 0,
                title: None,
                empty_line: "Select a document to see it here.".to_owned(),
                loading_since: None,
                error: None,
            }),
            ..ActiveTab::of(TabShows::Collection {
                connection: local().id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                view: None,
            })
        }
    }

    /// The nav state Datardo starts with.
    pub fn nav_with() -> NavState {
        initial_nav_state()
    }

    /// A nav input: no connection, Home active.
    pub fn input() -> NavInput {
        NavInput {
            nav: nav_with(),
            connections: Vec::new(),
            tabs: Vec::new(),
            active_tab: ActiveTab::of(app("home")),
            work: Vec::new(),
            zoom: 100.0,
            tasks_running: None,
        }
    }

    /// A context on the app's state with the nav state given.
    pub fn context(nav: NavState, feature: &str) -> Context {
        let mut state = initial_state();
        state.nav = nav;
        Context {
            feature: FeatureId::from(feature),
            now: 0.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(state),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    /// The outcome as the JSON the window is sent.
    pub fn outcome_json(outcome: &Outcome) -> Json {
        to_json(outcome)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::state::AppState;

    /// What the nav area reads from the app's state: Home with no tab, the saved connections with their states.
    #[test]
    fn reads_the_nav_input_from_the_app_s_state() {
        let state: AppState = datardo_shared::state::initial_state();
        let input = types::nav_input(&state);
        assert_eq!(input.active_tab, types::ActiveTab::of(testing::app("home")));
        assert_eq!(input.zoom, 100.0);
        assert_eq!(input.tasks_running, Some(0));
        assert_eq!(features().len(), 10);
    }
}
