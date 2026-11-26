//! Ported from `src/features/document/commands.ts`
//! The commands of the document area, each on the Commands line of its card (R2.3), which the list of every command
//! gathers. Those that act on a document act on the selected row, or on the active document tab. Their keys (`F2`,
//! `Delete`, `Ctrl+S`) belong to the table and to the editor that has the focus, which bind them.

use super::text;
use crate::command::{Command, command};

/// The commands of the document area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("document.inspect", text::commands::INSPECT, None),
        command("document.open", text::commands::OPEN, None),
        command("document.inline-edit", text::commands::INLINE_EDIT, None),
        command("document.save", text::commands::SAVE, None),
        command("document.insert", text::commands::INSERT, None),
        command("document.duplicate", text::commands::DUPLICATE, None),
        command("document.delete", text::commands::DELETE, None),
        command("document.update-many", text::commands::UPDATE_MANY, None),
        command("document.delete-many", text::commands::DELETE_MANY, None),
    ]
}
