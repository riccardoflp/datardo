//! Ported from `src/features/tab/commands.ts`
//! The commands of the tab area, each on the Commands line of its card (R2.3). `Ctrl+PageDown` and `Ctrl+PageUp` are
//! second keys of **Next tab** and **Previous tab**, taken by the strip's keys.

use super::text::commands as text;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("tab.activate:next", text::NEXT, Some("Ctrl+Tab")),
        command("tab.activate:previous", text::PREVIOUS, Some("Ctrl+Shift+Tab")),
        command("tab.activate:1", &text::go_to(1.0), Some("Ctrl+1")),
        command("tab.activate:2", &text::go_to(2.0), Some("Ctrl+2")),
        command("tab.activate:3", &text::go_to(3.0), Some("Ctrl+3")),
        command("tab.activate:4", &text::go_to(4.0), Some("Ctrl+4")),
        command("tab.activate:5", &text::go_to(5.0), Some("Ctrl+5")),
        command("tab.activate:6", &text::go_to(6.0), Some("Ctrl+6")),
        command("tab.activate:7", &text::go_to(7.0), Some("Ctrl+7")),
        command("tab.activate:8", &text::go_to(8.0), Some("Ctrl+8")),
        command("tab.activate:last", text::LAST, Some("Ctrl+9")),
        command("tab.close", text::CLOSE, Some("Ctrl+W")),
        command("tab.close-many:others", text::CLOSE_OTHERS, None),
        command("tab.close-many:connection", text::CLOSE_CONNECTION, None),
        command("tab.close-many:all", text::CLOSE_ALL, None),
        command("tab.reopen", text::REOPEN, Some("Ctrl+Shift+T")),
        command("tab.reorder:left", text::MOVE_LEFT, Some("Ctrl+Shift+PageUp")),
        command("tab.reorder:right", text::MOVE_RIGHT, Some("Ctrl+Shift+PageDown")),
        command("tab.collapse-group", text::COLLAPSE_GROUP, None),
    ]
}
