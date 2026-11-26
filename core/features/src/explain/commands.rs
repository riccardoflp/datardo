//! Ported from `src/features/explain/commands.ts`
//! The commands of the explain area, each on the Commands line of its card (R2.3), and whether each is offered now.

use super::text;
use crate::command::{Command, command};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![command("explain.show", text::commands::SHOW, None), command("explain.run", text::commands::RUN, None)]
}

/// Whether a command of this area is offered now: on a collection tab, of a collection or of a view.
#[must_use]
pub fn is_offered(state: &AppState) -> bool {
    active_tab_of(&state.tabs).is_some_and(|tab| matches!(tab.shows, TabShows::Collection { .. }))
}
