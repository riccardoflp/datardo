//! Ported from `src/features/saved-query/commands.ts`
//! The commands of the saved-query area, each on the Commands line of its card (R2.3), which the list of every command
//! gathers. They act on the collection of the active tab, or on the current connection.

use super::text;
use crate::command::{Command, command};

/// The commands of the saved-query area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("saved-query.show", text::commands::SHOW, None),
        command("saved-query.save", text::commands::SAVE, None),
        command("saved-query.save:folder", text::commands::SAVE_IN_FOLDER, None),
        command("saved-query.clear-recent", text::commands::CLEAR_RECENT, None),
        command("saved-query.choose-folder", text::commands::CHOOSE_FOLDER, None),
    ]
}
