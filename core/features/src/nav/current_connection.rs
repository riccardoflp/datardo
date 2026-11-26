//! Ported from `src/features/nav/current-connection.ts`
//! Feature: nav.current-connection. Which connection the explorer shows: the connection of the active tab; for a tab
//! of the app, the connection made current last while it is still saved; otherwise none. Being current says nothing
//! about being connected.

use super::types::{NavInput, SavedConnection, find_connection, tab_connection};
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::tabs::TabShows;

/// The current connection, by the rules of the card, in order.
#[must_use]
pub fn current_connection<'a>(
    active_tab: Option<&TabShows>,
    last_current: Option<&ConnectionId>,
    connections: &'a [SavedConnection],
) -> Option<&'a SavedConnection> {
    if let Some(of_tab) = active_tab.and_then(tab_connection) {
        return find_connection(connections, Some(of_tab));
    }
    find_connection(connections, last_current)
}

/// The current connection in a nav input.
#[must_use]
pub fn current_of(input: &NavInput) -> Option<&SavedConnection> {
    current_connection(Some(&input.active_tab.shows), input.nav.current.as_ref(), &input.connections)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_current_connection {
        use super::super::*;
        use crate::nav::testing::{app, cache_local, keys_of, local, orders_tab, staging};

        fn connections() -> Vec<SavedConnection> {
            vec![local(), staging(), cache_local()]
        }

        #[test]
        fn the_collection_tab_of_orders_on_local_makes_local_current() {
            let connections = connections();
            let tab = orders_tab();
            assert_eq!(current_connection(Some(&tab.shows), None, &connections).unwrap().name, "Local");
        }

        #[test]
        fn home_with_cache_local_made_current_last_keeps_cache_local() {
            let connections = connections();
            let found = current_connection(Some(&app("home")), Some(&cache_local().id), &connections);
            assert_eq!(found.unwrap().name, "Cache local");
        }

        #[test]
        fn settings_with_staging_made_current_last_removed_since_gives_none() {
            let connections = connections();
            let removed = ConnectionId::from("removed");
            assert!(current_connection(Some(&app("settings")), Some(&removed), &connections).is_none());
        }

        #[test]
        fn a_first_start_with_three_saved_connections_and_only_home_gives_none() {
            let connections = connections();
            assert!(current_connection(Some(&app("home")), None, &connections).is_none());
        }

        /// The TypeScript reads it on the connection island, which the window draws (D76).
        #[test]
        fn making_a_tab_of_cache_local_active_while_local_is_current_shows_cache_local_in_the_connection_island() {
            let connections = connections();
            let keys = keys_of(&cache_local(), 0, None);
            let found = current_connection(Some(&keys), Some(&local().id), &connections);
            assert_eq!(found.unwrap().name, "Cache local");
        }

        /// The TypeScript reads it on the connection island, which the window draws (D76).
        #[test]
        fn opening_settings_from_a_tab_of_local_leaves_local_in_the_explorer() {
            let connections = connections();
            let found = current_connection(Some(&app("settings")), Some(&local().id), &connections);
            assert_eq!(found.unwrap().name, "Local");
        }

        /// The TypeScript reads it on the connection island and the empty explorer, which the window draws (D76).
        #[test]
        fn removing_the_current_connection_while_home_is_active_leaves_the_explorer_with_no_connection() {
            let connections = vec![staging(), cache_local()];
            assert!(current_connection(Some(&app("home")), Some(&local().id), &connections).is_none());
        }
    }
}
