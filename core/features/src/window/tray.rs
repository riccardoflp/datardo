//! Ported from `src/features/window/tray.ts`
//! Feature: window.tray — while Datardo runs without its window, an icon in the system's tray says so and brings the
//! window back. There is no icon while the window is shown.

use super::quit::work_to_cancel;
use super::text::window_text;
use datardo_shared::bridge::Intent;
use datardo_shared::ids::{FeatureId, Place};
use datardo_shared::state::AppState;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};

/// An entry of the tray icon's menu.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum TrayEntry {
    /// A command.
    Command {
        /// Its title.
        title: String,
        /// The identifier of the control, for an entry whose card lists the place `@tray`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element: Option<String>,
        /// What it starts, in order.
        intents: Vec<Intent>,
    },
    /// A separator.
    Separator,
}

/// The tray icon: its text when the pointer rests on it, its menu, and what a click on it does.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayView {
    /// Its text when the pointer rests on it.
    pub tooltip: String,
    /// The icon's size, in pixels.
    pub icon_size: u32,
    /// Its menu.
    pub entries: Vec<TrayEntry>,
    /// What a click on the icon does on Windows and Linux; on macOS it opens the menu.
    pub click: Vec<Intent>,
}

fn intent(feature: &str) -> Intent {
    Intent { feature: FeatureId::from(feature), target: Target::App, place: Some(Place::Tray), args: None }
}

/// Showing the window, as starting Datardo again does (`window.single-instance`).
fn show_window() -> Intent {
    intent("window.single-instance")
}

fn command(title: &str, element: Option<&str>, intents: Vec<Intent>) -> TrayEntry {
    TrayEntry::Command { title: title.to_owned(), element: element.map(str::to_owned), intents }
}

/// Feature: window.tray — **Open Datardo**, **Scheduled tasks**, a separator and **Quit**, in this order. **Quit**
/// shows the window first when the quit has something to ask (`window.quit`).
#[must_use]
pub fn view(state: &AppState) -> TrayView {
    let quit = intent("window.quit");
    let quit_asks = !work_to_cancel(&state.runner.work).is_empty();
    TrayView {
        tooltip: window_text::TRAY_TOOLTIP.to_owned(),
        icon_size: 16,
        entries: vec![
            command(window_text::TRAY_OPEN, None, vec![show_window()]),
            command(window_text::TRAY_TASKS, None, vec![show_window(), intent("task.show")]),
            TrayEntry::Separator,
            command(
                window_text::TRAY_QUIT,
                Some("window.quit@tray"),
                if quit_asks { vec![show_window(), quit] } else { vec![quit] },
            ),
        ],
        click: vec![show_window()],
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_tray {
        use super::super::*;
        use crate::window::testing::{nothing, state_with, work};
        use datardo_shared::feature::Platform;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn features(entry: Option<&TrayEntry>) -> Vec<String> {
            match entry {
                Some(TrayEntry::Command { intents, .. }) => {
                    intents.iter().map(|intent| intent.feature.0.clone()).collect()
                }
                _ => vec![],
            }
        }

        #[test]
        fn says_datardo_scheduled_tasks_keep_running_when_the_pointer_rests_on_it_at_16_px() {
            let shown = view(&state_with(Platform::Windows, nothing));
            assert_eq!(shown.tooltip, "Datardo: scheduled tasks keep running");
            assert_eq!(shown.icon_size, 16);
        }

        #[test]
        fn has_exactly_open_datardo_scheduled_tasks_a_separator_and_quit_in_this_order() {
            let shown = view(&state_with(Platform::Windows, nothing));
            let titles: Vec<&str> = shown
                .entries
                .iter()
                .map(|entry| match entry {
                    TrayEntry::Separator => "—",
                    TrayEntry::Command { title, .. } => title.as_str(),
                })
                .collect();
            assert_eq!(titles, vec!["Open Datardo", "Scheduled tasks", "—", "Quit"]);
        }

        #[test]
        fn open_datardo_shows_the_window_scheduled_tasks_shows_it_with_the_scheduled_tasks_page() {
            let shown = view(&state_with(Platform::Windows, nothing));
            assert_eq!(features(shown.entries.first()), vec!["window.single-instance"]);
            assert_eq!(features(shown.entries.get(1)), vec!["window.single-instance", "task.show"]);
        }

        #[test]
        fn quit_quits_with_work_to_ask_about_it_shows_the_window_first() {
            let quit = |state: &AppState| features(view(state).entries.get(3));
            assert_eq!(quit(&state_with(Platform::Windows, nothing)), vec!["window.quit"]);
            let busy = state_with(Platform::Windows, |state| {
                state.runner.work = vec![work("w", "backup.create", "Backup", 1.0)];
            });
            assert_eq!(quit(&busy), vec!["window.single-instance", "window.quit"]);
        }

        #[test]
        fn a_click_on_the_icon_shows_the_window() {
            let shown = view(&state_with(Platform::Windows, nothing));
            assert_eq!(
                to_json(&shown.click),
                json!([{ "feature": "window.single-instance", "target": { "kind": "app" }, "place": "tray" }])
            );
            assert_eq!(
                to_json(&shown.entries[3]),
                json!({
                    "kind": "command",
                    "title": "Quit",
                    "element": "window.quit@tray",
                    "intents": [{ "feature": "window.quit", "target": { "kind": "app" }, "place": "tray" }],
                })
            );
        }
    }
}
