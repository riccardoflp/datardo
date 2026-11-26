//! Ported from `src/features/undo/commands.ts`
//! The commands of the undo history, each on the Commands line of its card (R2.3), with the title Go to shows.

use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("undo.show", "Undo history", None),
        command("undo.last", "Undo last change", None),
        command("undo.clear", "Clear undo history", None),
        command("undo.per-connection:stop", "Stop keeping undo history", None),
        command("undo.per-connection:keep", "Keep undo history", None),
    ]
}
