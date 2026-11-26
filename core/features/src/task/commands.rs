//! Ported from `src/features/task/commands.ts`
//! The commands of the scheduled tasks area, each on the Commands line of its card (R2.3), with the title Go to shows.

use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![command("task.show", "Scheduled tasks", None), command("task.edit", "New scheduled task…", None)]
}
