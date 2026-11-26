//! Ported from `src/features/query/commands.ts`
//! The commands of the query area, each on the Commands line of its card (R2.3), with the title Go to shows.

use super::text;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("query.bar", text::commands::BAR, Some("Ctrl+F")),
        command("query.run", text::commands::RUN, Some("Ctrl+Enter")),
        command("query.reset", text::commands::RESET, None),
        command("query.mode:find", text::commands::FIND, None),
        command("query.mode:aggregate", text::commands::AGGREGATE, None),
        command("query.builder", text::commands::BUILDER, None),
        command("query.position:right", text::commands::POSITION_RIGHT, None),
        command("query.position:top", text::commands::POSITION_TOP, None),
    ]
}
