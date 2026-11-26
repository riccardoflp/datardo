//! The tab strip (`src/features/tab`).

pub mod commands;
pub mod connection_gone;
pub mod groups;
pub mod text;
pub mod title;
pub mod types;

/// What the tests of the tab area start from (`test/unit/tab/harness.ts`): the saved connections Local (MongoDB) and
/// Cache local (Redis), what tabs show, and the app's state with tabs opened, made active and closed through the
/// events of the strip, as the area's app actions would after `tab.open`, `tab.activate` and `tab.close`.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod testing {
    use super::title::{no_names, titled_tabs};
    use datardo_shared::connection::{ConnectionStateName, ConnectionView, SavedConnection, no_secrets_saved};
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::ids::{ConnectionId, TabId};
    use datardo_shared::state::connections::LiveConnection;
    use datardo_shared::state::tabs::{Tab, TabSeed, TabShows, TabsEvent, reduce_tabs};
    use datardo_shared::state::{AppState, initial_state};

    /// A saved connection.
    pub(crate) fn saved(id: &str, name: &str, engine: EngineName) -> ConnectionView {
        ConnectionView {
            saved: SavedConnection {
                id: ConnectionId::from(id),
                name: name.to_owned(),
                engine,
                hosts: if engine == EngineName::Mongodb { "localhost:27017" } else { "localhost:6379" }.to_owned(),
                folder: None,
                color: None,
                database_colors: None,
                collection_colors: None,
                excluded: None,
                exclusions: None,
                read_only: false,
                keeps_undo: true,
                tls: None,
                ssh: None,
                queries_folder: None,
                publishes_to: None,
                oplog: None,
            },
            address: None,
            secrets: no_secrets_saved(),
        }
    }

    /// Local, on MongoDB, blue.
    pub(crate) fn local() -> ConnectionView {
        let mut connection = saved("local", "Local", EngineName::Mongodb);
        connection.saved.color = serde_json::from_value(serde_json::json!("blue")).ok();
        connection
    }

    /// Cache local, on Redis, green.
    pub(crate) fn cache_local() -> ConnectionView {
        let mut connection = saved("cache-local", "Cache local", EngineName::Redis);
        connection.saved.color = serde_json::from_value(serde_json::json!("green")).ok();
        connection
    }

    /// Staging, on MongoDB.
    pub(crate) fn staging() -> ConnectionView {
        saved("staging", "Staging", EngineName::Mongodb)
    }

    /// A page of the app.
    pub(crate) fn app_page(page: &str) -> TabShows {
        TabShows::App { page: page.to_owned(), edits: None, engine: None, folder: None }
    }

    /// A collection on a connection, Local when none is given.
    pub(crate) fn collection(name: &str, database: &str, connection: Option<ConnectionId>) -> TabShows {
        TabShows::Collection {
            connection: connection.unwrap_or_else(|| local().saved.id),
            database: database.to_owned(),
            collection: name.to_owned(),
            view: None,
        }
    }

    /// The keys of a Redis database, on Cache local when no connection is given.
    pub(crate) fn keys(database: u32, connection: Option<ConnectionId>) -> TabShows {
        TabShows::Keys {
            connection: connection.unwrap_or_else(|| cache_local().saved.id),
            database,
            namespace: None,
            separator: ":".to_owned(),
        }
    }

    /// A document of `shop.orders` on Local.
    pub(crate) fn document(id: &str, id_json: Option<&str>) -> TabShows {
        TabShows::Document {
            connection: local().saved.id,
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            id: id.to_owned(),
            id_json: id_json.map(str::to_owned),
            new_document: None,
            view: None,
        }
    }

    /// The Home page.
    pub(crate) fn home() -> TabShows {
        app_page("home")
    }

    /// `shop.orders` of Local.
    pub(crate) fn orders() -> TabShows {
        collection("orders", "shop", None)
    }

    /// `shop.users` of Local.
    pub(crate) fn users() -> TabShows {
        collection("users", "shop", None)
    }

    /// The app's state with these connections saved, and nothing open.
    pub(crate) fn harness_of(connections: Vec<ConnectionView>) -> AppState {
        let mut state = initial_state();
        state.connections.loaded = true;
        state.connections.keychain = true;
        state.connections.saved = connections;
        state
    }

    /// The app's state with Local and Cache local saved, and nothing open.
    pub(crate) fn harness() -> AppState {
        harness_of(vec![local(), cache_local()])
    }

    /// What a tab shows as a key of the strip: a closed tab of the same key is forgotten when one opens.
    fn key_of(shows: &TabShows) -> String {
        serde_json::to_string(shows).unwrap()
    }

    /// The state with each of these opened in turn and made active, as `tab.open` does: a tab that shows the same is
    /// made active instead.
    pub(crate) fn open_tabs(mut state: AppState, shown: &[TabShows]) -> AppState {
        for shows in shown {
            let open = state.tabs.tabs.iter().find(|tab| &tab.shows == shows).map(|tab| tab.id.clone());
            let event = match open {
                Some(tab) => TabsEvent::Activated { tab, at: 0.0 },
                None => TabsEvent::Opened {
                    seed: TabSeed { shows: shows.clone(), section: None, memory: None, draft: None },
                    key: key_of(shows),
                    background: false,
                    place: None,
                    at: 0.0,
                },
            };
            state.tabs = reduce_tabs(state.tabs, &event);
        }
        state
    }

    /// The four tabs of the cards: Home, `orders` and `users` of Local, the keys of Cache local, with `users` active.
    pub(crate) fn four_tabs() -> AppState {
        open_tabs(harness(), &[home(), orders(), users(), keys(0, None), users()])
    }

    /// The state with a tab made active.
    pub(crate) fn activate_tab(mut state: AppState, tab: &TabId) -> AppState {
        state.tabs = reduce_tabs(state.tabs, &TabsEvent::Activated { tab: tab.clone(), at: 0.0 });
        state
    }

    /// The state with a tab closed, kept for **Reopen closed tab**.
    pub(crate) fn close_tab(mut state: AppState, tab: &TabId) -> AppState {
        let key = state.tabs.tabs.iter().find(|each| &each.id == tab).map(|each| key_of(&each.shows));
        state.tabs = reduce_tabs(state.tabs, &TabsEvent::Closed { tab: tab.clone(), key, at: 0.0 });
        state
    }

    /// The state with a connection in a state.
    pub(crate) fn set_state(mut state: AppState, connection: &ConnectionId, name: ConnectionStateName) -> AppState {
        let live = LiveConnection { state: name, reason: None, server: None, latency_ms: None };
        state.connections.live.insert(connection.as_str(), live);
        state
    }

    /// The titles of the open tabs, in the order of the strip.
    pub(crate) fn titles(state: &AppState) -> Vec<String> {
        titled_tabs(&state.tabs.tabs, &no_names).into_iter().map(|(_, title)| title).collect()
    }

    /// The open tab of a title.
    pub(crate) fn tab_titled<'a>(state: &'a AppState, title: &str) -> &'a Tab {
        let titled = titled_tabs(&state.tabs.tabs, &no_names);
        let id = titled.iter().find(|(_, each)| each == title).map(|(id, _)| id.clone()).unwrap();
        state.tabs.tabs.iter().find(|tab| tab.id == id).unwrap()
    }
}
