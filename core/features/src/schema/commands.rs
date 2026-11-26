//! Ported from `src/features/schema/commands.ts`
//! The commands of the schema area, each on the Commands line of its card (R2.3), and whether each is offered now.

use crate::command::{Command, command};
use crate::schema::show::SCHEMA_SECTION;
use crate::schema::text;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![command("schema.show", text::commands::SHOW, None), command("schema.sample", text::commands::SAMPLE, None)]
}

/// Whether a command of this area is offered now, as the **Offered when** of its card says: **Schema** on a collection
/// tab, of a collection or of a view; **Analyze schema** while its Schema section is shown.
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> bool {
    let Some(active) = active_tab_of(&state.tabs) else {
        return false;
    };
    if !matches!(active.shows, TabShows::Collection { .. }) {
        return false;
    }
    id == "schema.show" || (id == "schema.sample" && active.section.as_deref() == Some(SCHEMA_SECTION))
}
