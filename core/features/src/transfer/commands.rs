//! Ported from `src/features/transfer/commands.ts`
//! The commands of the transfer area, each on the Commands line of its card (R2.3).

use super::text::{copy_text, export_text, generate_text, import_text};
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("transfer.export", export_text::COMMAND, None),
        command("transfer.import", import_text::COMMAND, None),
        command("transfer.copy-collection", copy_text::COMMAND, None),
        command("transfer.generate", generate_text::COMMAND, None),
        command("transfer.paste", super::paste::text::PASTE_COMMAND, None),
        command("transfer.move", super::paste::text::MOVE_COMMAND, None),
    ]
}
