//! Ported from `src/features/index/commands.ts`
//! The commands of the index area, each on the Commands line of its card (R2.3), and whether each is offered now.

use crate::command::{Command, command};
use crate::index::show::INDEX_SECTION;
use crate::index::text;
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn area_commands() -> Vec<Command> {
    vec![
        command("index.show", text::commands::SHOW, None),
        command("index.create", text::commands::CREATE, None),
        command("index.edit", text::commands::EDIT, None),
        command("index.hide", text::commands::HIDE, None),
        command("index.drop", text::commands::DROP, None),
        command("index.create-search", text::commands::CREATE_SEARCH, None),
        command("index.edit-search", text::commands::EDIT_SEARCH, None),
        command("index.drop-search", text::commands::DROP_SEARCH, None),
    ]
}

/// The commands that act on the index selected in the Indexes section: the window starts them on its row.
const ON_SELECTED_ROW: [&str; 5] = ["index.edit", "index.hide", "index.drop", "index.edit-search", "index.drop-search"];

/// Whether a command of this area is offered now, as the **Offered when** of its card says, for Go to and its key: on
/// the collection of the active tab, never a view's; the writes on a connection that is not read-only; those of a row
/// while the Indexes section is shown.
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> bool {
    let Some(active) = active_tab_of(&state.tabs) else {
        return false;
    };
    let TabShows::Collection { connection, view, .. } = &active.shows else {
        return false;
    };
    if *view == Some(true) {
        return false;
    }
    let writable = saved_connection(&state.connections, connection).is_some_and(|saved| !saved.saved.read_only);
    if id == "index.show" {
        return true;
    }
    if ON_SELECTED_ROW.contains(&id) {
        return writable && active.section.as_deref() == Some(INDEX_SECTION);
    }
    writable && (id == "index.create" || id == "index.create-search")
}
