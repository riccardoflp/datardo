//! Ported from `src/features/home/commands.ts`
//! The commands of the Home area, each on the Commands line of its card (R2.3), with the title Go to shows.

use super::text;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![command("home.show", text::commands::SHOW, Some("Alt+Home"))]
}
