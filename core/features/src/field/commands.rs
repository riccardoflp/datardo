//! Ported from `src/features/field/commands.ts`
//! The commands of the column actions, each on the Commands line of its card (R2.3), with the title Go to shows. Each
//! acts on the column of the selected cell.

use super::text;
use crate::command::{Command, command};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("field.rename", text::commands::RENAME, None),
        command("field.remove", text::commands::REMOVE, None),
        command("field.convert-type", text::commands::CONVERT, None),
    ]
}

/// Whether a command of this area is offered now (field.md, *Where*): the active tab is of a collection that can be
/// changed, not a view, of a connection that is not read-only. The window then acts on the column of the selected
/// cell.
#[must_use]
pub fn is_offered(state: &AppState) -> bool {
    let Some(active) = active_tab_of(&state.tabs) else {
        return false;
    };
    let TabShows::Collection { connection, view, .. } = &active.shows else {
        return false;
    };
    if *view == Some(true) {
        return false;
    }
    saved_connection(&state.connections, connection).is_some_and(|connection| !connection.saved.read_only)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{from_json, mongo_connection, state_with};
    use datardo_shared::state::tabs::TabsState;
    use serde_json::json;

    fn with_tab(read_only: bool, view: Option<bool>) -> AppState {
        let mut state = state_with(&[mongo_connection(&json!({ "readOnly": read_only }))], &[], true);
        let mut shows =
            json!({ "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" });
        if let (Some(view), Some(fields)) = (view, shows.as_object_mut()) {
            fields.insert("view".to_owned(), json!(view));
        }
        state.tabs = from_json::<TabsState>(json!({
            "restored": true,
            "tabs": [{ "id": "tab-1", "shows": shows, "lastActive": 0, "loaded": true }],
            "active": "tab-1",
            "collapsed": [],
            "closed": [],
            "nextId": 2,
        }));
        state
    }

    #[test]
    fn offers_the_column_actions_on_a_collection_that_can_be_changed_only() {
        assert_eq!(commands().len(), 3);
        assert!(is_offered(&with_tab(false, None)));
        assert!(!is_offered(&with_tab(true, None)));
        assert!(!is_offered(&with_tab(false, Some(true))));
        assert!(!is_offered(&state_with(&[], &[], true)));
    }
}
