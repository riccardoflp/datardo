//! Ported from `src/features/relation/commands.ts`
//! The commands of the relation area, each on the Commands line of its card (R2.3), which the list of every command
//! gathers. **Relationship diagram** opens the diagram of the database of the active tab; **Open referenced document**
//! follows the reference of the selected cell (`Ctrl+Enter`, which the table binds).

use super::text;
use crate::command::{Command, command};

/// The commands of the relation area, in the order Go to lists them.
#[must_use]
pub fn area_commands() -> Vec<Command> {
    vec![
        command("relation.diagram", text::commands::DIAGRAM, None),
        command("relation.open-referenced", text::commands::OPEN_REFERENCED, None),
    ]
}
