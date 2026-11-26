//! Ported from `src/features/settings/commands.ts`
//! The commands of the settings area, each on the Commands line of its card (R2.3).

use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![command("settings.page", "Settings", Some("Ctrl+,")), command("settings.reset", "Reset all settings…", None)]
}
