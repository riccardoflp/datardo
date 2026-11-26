//! Ported from `src/features/window/text.ts`
//! The text of the interface of the window area, word for word as its cards write it (R10.1).

use datardo_shared::state::app::{Runtime, RuntimePart};

/// Datardo's name, as the window, the top bar and About write it.
pub const APP_NAME: &str = "Datardo";

/// The texts of the window area (`windowText`).
#[allow(missing_docs)]
pub mod window_text {
    pub const GO_TO_LABEL: &str = "Go to";
    pub const GO_TO_PLACEHOLDER: &str = "Go to a collection, a key, a page or a command";
    pub const GO_TO_KEY: &str = "Ctrl+K";
    pub const MINIMIZE: &str = "Minimize";
    pub const MAXIMIZE: &str = "Maximize";
    pub const RESTORE: &str = "Restore";
    pub const CLOSE: &str = "Close";
    pub const EXIT_FULL_SCREEN: &str = "Exit full screen";
    pub const ENTER_FULL_SCREEN: &str = "Enter full screen";
    pub const TRAY_TOOLTIP: &str = "Datardo: scheduled tasks keep running";
    pub const TRAY_OPEN: &str = "Open Datardo";
    pub const TRAY_TASKS: &str = "Scheduled tasks";
    pub const TRAY_QUIT: &str = "Quit";
    pub const QUIT_TITLE: &str = "Quit Datardo";
    pub const QUIT_QUESTION: &str = "Quit Datardo?";
    pub const QUIT_CONFIRM_TEXT: &str = "Work that is cancelled stops where it is: what it has already written stays.";
    pub const QUIT_BUTTON: &str = "Quit";
    pub const ABOUT_TITLE: &str = "About Datardo";
    pub const ABOUT_CLIENT: &str = "MongoDB and Redis client.";
    pub const ABOUT_DATA_FOLDER: &str = "Data folder";
    pub const ABOUT_OPEN: &str = "Open";
    pub const ABOUT_DOCUMENTATION: &str = "Documentation";
    pub const ABOUT_REPORT_ISSUE: &str = "Report an issue";
    pub const ABOUT_CHECK: &str = "Check for updates";
    pub const ABOUT_DOWNLOAD: &str = "Download";
    pub const ABOUT_COPY: &str = "Copy";
    pub const ABOUT_COPIED: &str = "Copied";
    pub const ABOUT_CLOSE: &str = "Close";
    pub const ONLY_WEB_LINKS: &str = "Datardo opens only web links.";
    pub const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";
}

/// One program of the runtime: `Tauri 2.12.7`, or its name alone when it does not say its version.
fn part_line(part: &RuntimePart) -> String {
    if part.version.is_empty() { part.name.clone() } else { format!("{} {}", part.name, part.version) }
}

/// The line of the runtime About shows: `Tauri 2.12.7, WebKitGTK 2.48.3.`
#[must_use]
pub fn runtime_line(runtime: &Runtime) -> String {
    format!("{}, {}.", part_line(&runtime.shell), part_line(&runtime.web_view))
}

/// The message when the data folder cannot be opened, with its path so that it can be copied.
#[must_use]
pub fn folder_not_opened(path: &str) -> String {
    format!("The data folder could not be opened: {path}.")
}
