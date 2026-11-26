//! Ported from `src/features/console/commands.ts`
//! The commands of the console area, each on the Commands line of its card (R2.3), with the title Go to shows.
//! `Ctrl+L` clears the output from the input only, where the editor takes it.

use super::text;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("console.show", text::commands::SHOW, None),
        command("console.run", text::commands::RUN, None),
        command("console.stop", text::commands::STOP, None),
        command("console.clear", text::commands::CLEAR, None),
        command("console.clear-history", text::commands::CLEAR_HISTORY, None),
        command("console.copy-reply:reply", text::commands::COPY_REPLY, None),
        command("console.copy-reply:value", text::commands::COPY_VALUE, None),
        command("console.copy-reply:command", text::commands::COPY_COMMAND, None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_commands_of_the_console_in_their_order() {
        let ids: Vec<String> = commands().into_iter().map(|each| each.id).collect();
        assert_eq!(
            ids,
            [
                "console.show",
                "console.run",
                "console.stop",
                "console.clear",
                "console.clear-history",
                "console.copy-reply:reply",
                "console.copy-reply:value",
                "console.copy-reply:command",
            ]
        );
    }
}
