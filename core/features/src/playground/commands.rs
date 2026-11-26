//! Ported from `src/features/playground/commands.ts`
//! The commands of the playground area, each on the Commands line of its card (R2.3), with the title Go to shows and
//! the key that starts it. `Ctrl+Enter` in the editor runs the selected text, or the whole script when nothing is
//! selected; the keys of a playground act while its tab is active.

use super::text;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("playground.open", text::commands::OPEN, None),
        command("playground.open-file", text::commands::OPEN_FILE, Some("Ctrl+O")),
        command("playground.save", text::commands::SAVE, Some("Ctrl+S")),
        command("playground.save:as", text::commands::SAVE_AS, Some("Ctrl+Shift+S")),
        command("playground.target", text::commands::TARGET, None),
        command("playground.run:all", text::commands::RUN_ALL, None),
        // `Ctrl+Enter` is a key of the playground's editor, which runs the selection or the whole script there; as a
        // key of the window it is `query.run`'s.
        command("playground.run:selection", text::commands::RUN_SELECTION, None),
        command("playground.run:statement", text::commands::RUN_STATEMENT, Some("Ctrl+Shift+Enter")),
        command("playground.stop", text::commands::STOP, None),
    ]
}
