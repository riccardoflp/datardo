//! The part of the app's state about the window itself: what the cards of the window area (M1) decide from and show.
//! The main process sets it from what the system says of the window. Ported from `src/shared/state/window.ts`.

use serde::{Deserialize, Serialize};

/// The window as the system has it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    /// Whether it is maximized.
    pub maximized: bool,
    /// Whether it is full screen.
    pub full_screen: bool,
    /// Whether it has the focus.
    pub focused: bool,
    /// Whether the window shows the dark theme now: the setting, or the system's colors when it is `system`.
    pub dark: bool,
    /// Whether closing the window keeps Datardo running in the tray, as `task.tray` decides (M26): false until it
    /// says otherwise.
    pub close_keeps_running: bool,
    /// Counts the times About was asked from outside the window (the menu bar on macOS), so that the window opens it.
    pub about_asked: u64,
}

/// What a `changed` event sets: the fields given replace those of the state (`Partial<WindowState>`).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct WindowChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximized: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_screen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_keeps_running: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about_asked: Option<u64>,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum WindowEvent {
    /// The window changed.
    Changed {
        /// What changed.
        window: WindowChange,
    },
}

/// A window that has just opened.
#[must_use]
pub fn initial_window_state() -> WindowState {
    WindowState {
        maximized: false,
        full_screen: false,
        focused: true,
        dark: true,
        close_keeps_running: false,
        about_asked: 0,
    }
}

impl Default for WindowState {
    fn default() -> Self {
        initial_window_state()
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_window(state: WindowState, event: &WindowEvent) -> WindowState {
    let WindowEvent::Changed { window } = event;
    WindowState {
        maximized: window.maximized.unwrap_or(state.maximized),
        full_screen: window.full_screen.unwrap_or(state.full_screen),
        focused: window.focused.unwrap_or(state.focused),
        dark: window.dark.unwrap_or(state.dark),
        close_keeps_running: window.close_keeps_running.unwrap_or(state.close_keeps_running),
        about_asked: window.about_asked.unwrap_or(state.about_asked),
    }
}
