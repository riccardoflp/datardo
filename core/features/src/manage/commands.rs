//! Ported from `src/features/manage/commands.ts`
//! The commands of the manage area, each on the Commands line of its card (R2.3), and whether each is offered now.

use super::text;
use crate::command::{Command, command};
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::state::tabs::{TabShows, active_tab_of, tab_connection_of};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("manage.create-database", text::commands::CREATE_DATABASE, None),
        command("manage.create-collection", text::commands::CREATE_COLLECTION, None),
        command("manage.rename-collection", text::commands::RENAME_COLLECTION, None),
        command("manage.rename-database", super::rename_database::text::COMMAND, None),
        command("manage.drop-collection", text::commands::DROP_COLLECTION, None),
        command("manage.drop-database", text::commands::DROP_DATABASE, None),
        command("manage.definition", text::commands::DEFINITION, None),
        command("manage.edit-view", text::commands::EDIT_VIEW, None),
        command("manage.validation", text::commands::VALIDATION, None),
        command("manage.edit-validation", text::commands::EDIT_VALIDATION, None),
    ]
}

/// The connection of the active tab, or the current one, as saved.
fn connection_now(state: &AppState) -> Option<&ConnectionView> {
    let id = active_tab_of(&state.tabs).and_then(tab_connection_of).or(state.nav.current.as_ref())?;
    saved_connection(&state.connections, id)
}

/// Whether the active tab shows a collection of `admin`, `local` or `config`, which are never renamed.
fn on_server_database(state: &AppState) -> bool {
    active_tab_of(&state.tabs).is_some_and(|tab| match &tab.shows {
        TabShows::Collection { database, .. } => ["admin", "local", "config"].contains(&database.as_str()),
        _ => false,
    })
}

/// Whether a command of this area is offered now, as the **Offered when** of its card says, for Go to and its key: a
/// write on a connection that is not read-only, on the collection or the view of the active collection tab for those
/// that act on one, and **Save** of a section while that section is shown.
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> bool {
    let connection = connection_now(state);
    let writable = connection.is_some_and(|connection| !connection.saved.read_only);
    let active = active_tab_of(&state.tabs);
    let shows = active.and_then(|tab| match &tab.shows {
        TabShows::Collection { view, .. } => Some(*view == Some(true)),
        _ => None,
    });
    let collection = shows.is_some();
    let view = shows == Some(true);
    let section = active.and_then(|tab| tab.section.as_deref());
    match id {
        "manage.create-database" => {
            writable
                && connection.is_some_and(|connection| {
                    connection_state(&state.connections, &connection.saved.id) == ConnectionStateName::Connected
                })
        }
        "manage.create-collection" | "manage.drop-database" => writable,
        "manage.rename-collection" => writable && collection && !view,
        "manage.rename-database" => writable && !on_server_database(state),
        "manage.drop-collection" => writable && collection,
        "manage.definition" => collection && view,
        "manage.validation" => collection && !view,
        "manage.edit-view" => writable && collection && view && section == Some("definition"),
        "manage.edit-validation" => writable && collection && !view && section == Some("validation"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{from_json, mongo_connection, state_with};
    use datardo_shared::ids::ConnectionId;
    use serde_json::json;

    fn state(read_only: bool, shows: Option<serde_json::Value>, section: Option<&str>) -> AppState {
        let connection = mongo_connection(&json!({ "readOnly": read_only }));
        let mut state = state_with(&[connection], &[("c-local", "connected")], true);
        state.nav.current = Some(ConnectionId::from("c-local"));
        if let Some(shows) = shows {
            let mut tab = json!({ "id": "t-1", "shows": shows, "lastActive": 0, "loaded": true });
            if let Some(section) = section {
                tab["section"] = json!(section);
            }
            state.tabs.tabs = vec![from_json(tab)];
            state.tabs.active = Some("t-1".into());
        }
        state
    }

    fn collection(view: bool) -> serde_json::Value {
        json!({ "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders", "view": view })
    }

    #[test]
    fn offers_the_writes_on_a_connection_that_is_not_read_only() {
        let writable = state(false, None, None);
        assert!(is_offered(&writable, "manage.create-database"));
        assert!(is_offered(&writable, "manage.create-collection"));
        assert!(!is_offered(&writable, "manage.drop-collection"));
        let read_only = state(true, None, None);
        assert!(!is_offered(&read_only, "manage.create-database"));
        assert!(!is_offered(&read_only, "manage.drop-database"));
    }

    #[test]
    fn offers_the_commands_of_a_collection_or_a_view_on_its_tab() {
        let on_collection = state(false, Some(collection(false)), Some("validation"));
        assert!(is_offered(&on_collection, "manage.rename-collection"));
        assert!(is_offered(&on_collection, "manage.validation"));
        assert!(is_offered(&on_collection, "manage.edit-validation"));
        assert!(!is_offered(&on_collection, "manage.definition"));
        let on_view = state(false, Some(collection(true)), None);
        assert!(!is_offered(&on_view, "manage.rename-collection"));
        assert!(is_offered(&on_view, "manage.definition"));
        assert!(!is_offered(&on_view, "manage.edit-view"));
        assert!(!is_offered(&on_view, "manage.unknown"));
        assert_eq!(commands().len(), 10);
        assert!(is_offered(&on_view, "manage.rename-database"));
    }
}
