//! Ported from `src/features/watch/commands.ts`
//! The commands of the Watch changes area, each on the Commands line of its card (R2.3), with the title Go to shows.

use super::text::show_text;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![command("watch.show", show_text::COMMAND, None)]
}
