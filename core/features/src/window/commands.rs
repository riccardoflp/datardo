//! Ported from `src/features/window/commands.ts`
//! The commands of the window area, each on the Commands line of its card (R2.3).

use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("window.zoom:in", "Zoom in", Some("Ctrl+=")),
        command("window.zoom:out", "Zoom out", Some("Ctrl+-")),
        command("window.zoom:reset", "Reset zoom", Some("Ctrl+0")),
        command("window.theme:system", "Theme: follow the system", None),
        command("window.theme:dark", "Theme: dark", None),
        command("window.theme:light", "Theme: light", None),
        command("window.full-screen", "Enter full screen", Some("F11")),
        command("window.size:minimize", "Minimize window", None),
        command("window.size:maximize", "Maximize window", None),
        command("window.size:restore", "Restore window", None),
        command("window.close", "Close window", None),
        command("window.quit", "Quit Datardo", Some("Ctrl+Q")),
        command("window.about", "About Datardo", None),
        command("window.open-data-folder", "Open data folder", None),
        command("window.check-update", "Check for updates", None),
    ]
}
