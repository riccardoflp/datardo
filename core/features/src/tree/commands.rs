//! Ported from `src/features/tree/commands.ts`
//! The commands of the tree area, each on the Commands line of its card (R2.3), with the title Go to shows. `F5` and
//! `Ctrl+F` act only while the tree island has the focus (`tree.keyboard`), so they are not the commands' keys.

use super::exclude_from_searches::active_tab_node;
use super::parts::color_plan::{collection_of_shows, database_of_shows};
use super::parts::exclusion_plan::is_own_excluded;
use super::text;
use crate::command::{Command, command};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::active_tab_of;

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("tree.refresh", text::commands::REFRESH, None),
        command("tree.filter", text::commands::FILTER, None),
        command("tree.set-collection-color", text::commands::SET_COLLECTION_COLOR, None),
        command("tree.set-database-color", text::commands::SET_DATABASE_COLOR, None),
        command("tree.exclude-from-searches", text::commands::EXCLUDE_FROM_SEARCHES, None),
        command("tree.copy", super::copy::text::COPY_COMMAND, None),
        command("tree.cut", super::copy::text::CUT_COMMAND, None),
    ]
}

/// Whether **Set collection color…** and **Set database color…** are offered now: on the collection, view or bucket
/// of the active tab (a collection tab, a document tab, the page of a bucket) of a MongoDB connection, and on the
/// database of the active tab; read-only connections included. **Exclude from searches** on the collection, view or
/// bucket of the active tab of a MongoDB connection. `None` for the other commands.
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> Option<bool> {
    let active = active_tab_of(&state.tabs);
    match id {
        "tree.set-collection-color" => Some(active.is_some_and(|active| collection_of_shows(&active.shows).is_some())),
        "tree.set-database-color" => Some(active.is_some_and(|active| database_of_shows(&active.shows).is_some())),
        "tree.exclude-from-searches" => Some(active_tab_node(state).is_some()),
        _ => None,
    }
}

/// The title of **Exclude from searches** now: **Include in searches** when what the active tab shows is excluded.
#[must_use]
pub fn exclusion_title(state: &AppState) -> &'static str {
    match active_tab_node(state) {
        Some(active) if is_own_excluded(active.connection, &active.node) => text::commands::INCLUDE_IN_SEARCHES,
        _ => text::commands::EXCLUDE_FROM_SEARCHES,
    }
}
