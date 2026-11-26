//! Ported from `src/features/nav/commands.ts`
//! The commands of the nav area, each on the Commands line of its card (R2.3).

use super::text;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("nav.toggle-explorer", text::commands::TOGGLE_EXPLORER, Some("Ctrl+B")),
        command("nav.toggle-inspector", text::commands::TOGGLE_INSPECTOR, Some("Ctrl+Shift+B")),
        command("nav.toggle-inspector:formatting", text::commands::FORMATTING_RULES, Some("Ctrl+Shift+F")),
        command("nav.toggle-inspector:selection", text::commands::INSPECT_SELECTION, None),
        command("nav.switch-connection", text::commands::SWITCH_CONNECTION, Some("Ctrl+Shift+O")),
        command("nav.back:back", text::commands::BACK, Some("Alt+Left")),
        command("nav.back:forward", text::commands::FORWARD, Some("Alt+Right")),
        command("nav.focus-island:next", text::commands::FOCUS_NEXT, Some("F6")),
        command("nav.focus-island:previous", text::commands::FOCUS_PREVIOUS, Some("Shift+F6")),
        command("nav.pin", text::commands::PIN, None),
        command("nav.copy-path", text::commands::COPY_PATH, None),
        command("nav.open-on-another-connection", text::commands::OPEN_ON_ANOTHER, None),
        command("nav.resize:reset", text::commands::RESET_WIDTHS, None),
    ]
}
