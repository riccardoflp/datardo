//! Ported from `src/features/tab/connection-gone.ts`
//! Feature: tab.connection-gone
//!
//! What happens to the tabs when their connection stops being connected, and when it stops being saved. Disconnected,
//! the tabs stay with what they show and the dot of their group becomes a ring, or takes the error color when the
//! connection failed. Removed, every tab of the connection is closed and its group goes, and none is offered by
//! **Reopen closed tab**.

use datardo_shared::ids::ConnectionId;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{Tab, TabShows, connection_of_shows};

/// Whether a tab shows something of a connection: its own, or one of the two sides of a comparison.
#[must_use]
pub fn is_of_connection(tab: &Tab, connection: &ConnectionId) -> bool {
    if connection_of_shows(&tab.shows) == Some(connection) {
        return true;
    }
    match &tab.shows {
        TabShows::Page { of, .. } => {
            let prefix = format!("{connection}/");
            of.iter().flatten().any(|side| side.starts_with(&prefix))
        }
        _ => false,
    }
}

/// The tabs a removal of a connection closes, in the order of the strip, and those of them with unsaved changes.
#[derive(Clone, PartialEq, Debug)]
pub struct ClosedByRemoval<'a> {
    /// The tabs closed.
    pub tabs: Vec<&'a Tab>,
    /// Those of them with unsaved changes.
    pub unsaved: Vec<&'a Tab>,
}

/// The tabs a removal of a connection closes, in the order of the strip, and those of them with unsaved changes.
#[must_use]
pub fn closed_by_removal<'a>(state: &'a AppState, connection: &ConnectionId) -> ClosedByRemoval<'a> {
    let tabs: Vec<&Tab> = state.tabs.tabs.iter().filter(|tab| is_of_connection(tab, connection)).collect();
    let unsaved = tabs.iter().copied().filter(|tab| tab.unsaved == Some(true)).collect();
    ClosedByRemoval { tabs, unsaved }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::groups::Dot;
    use crate::tab::testing::{
        document, drawn_groups, four_tabs, harness, harness_of, local, open_tabs, set_state, staging, tab_titled,
        titles, users,
    };
    use datardo_shared::connection::ConnectionStateName;
    use datardo_shared::state::tabs::{TabsEvent, reduce_tabs};

    mod tab_connection_gone {
        use super::*;

        #[test]
        fn after_disconnect_on_local_its_tabs_stay_and_the_dot_of_its_group_is_a_ring() {
            let dot = |state: &AppState| drawn_groups(state)[1].label.as_ref().map(|label| label.dot);
            let state = set_state(four_tabs(), &local().saved.id, ConnectionStateName::Failed);
            assert_eq!(drawn_groups(&state)[1].connection.as_ref(), Some(&local().saved.id));
            assert_eq!(dot(&state), Some(Dot::Error));
            let state = set_state(state, &local().saved.id, ConnectionStateName::NotConnected);
            assert_eq!(dot(&state), Some(Dot::Ring));
            assert_eq!(titles(&state), ["Home", "orders", "users", "Keys"]);
        }

        #[test]
        fn removing_local_with_an_edited_document_tab_names_it_among_the_tabs_to_ask_about_first() {
            let mut state = open_tabs(harness(), &[document("7", None)]);
            let tab = tab_titled(&state, "orders · 7").id.clone();
            let event =
                TabsEvent::Changed { tab: tab.clone(), section: None, memory: None, unsaved: Some(true), draft: None };
            state.tabs = reduce_tabs(state.tabs, &event);
            let unsaved: Vec<_> =
                closed_by_removal(&state, &local().saved.id).unsaved.iter().map(|tab| tab.id.clone()).collect();
            assert_eq!(unsaved, [tab]);
        }

        #[test]
        fn removing_staging_closes_the_comparison_of_local_with_staging_which_is_in_the_group_of_local() {
            let comparison = TabShows::Page {
                connection: local().saved.id,
                page: "compare".to_owned(),
                title: "Compare".to_owned(),
                database: None,
                of: Some(vec!["local/shop.orders".to_owned(), "staging/shop.orders".to_owned()]),
            };
            let state = open_tabs(harness_of(vec![local(), staging()]), &[comparison, users()]);
            let kinds: Vec<bool> = closed_by_removal(&state, &staging().saved.id)
                .tabs
                .iter()
                .map(|tab| matches!(tab.shows, TabShows::Page { .. }))
                .collect();
            assert_eq!(kinds, [true]);
        }
    }
}
