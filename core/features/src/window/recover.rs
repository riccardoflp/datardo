//! Ported from `src/features/window/recover.ts`
//! Feature: window.recover — the window is drawn by a process of its own. When that process dies or hangs, Datardo
//! says so in a dialog of the system and brings the window back; the connections and the work in progress live in
//! the core and go on.

use serde::{Deserialize, Serialize};

/// What happened to the window process.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum WindowTrouble {
    /// It is gone.
    Gone {
        /// The reason the system gives: `crashed`, `killed`, `oom`.
        reason: String,
        /// How many times it was gone within the last minute, this one included.
        times_in_minute: u32,
    },
    /// It does not answer.
    NotAnswering,
}

/// What a button of the dialog does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum RecoverAction {
    Reload,
    ReloadWithoutTabs,
    Quit,
    Wait,
}

/// A button of the dialog, and what it does.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RecoverButton {
    /// Its title.
    pub title: String,
    /// What it does.
    pub does: RecoverAction,
}

/// What the dialog of the system shows, and the line the Log gets.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverView {
    /// The message.
    pub message: String,
    /// The text under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The buttons.
    pub buttons: Vec<RecoverButton>,
    /// The line written in the Log, without the prefix `[window.recover]` the runner's Log adds.
    pub log_line: String,
}

/// How many times within a minute the process may be gone before Datardo offers to reload without the tabs.
pub const TIMES_BEFORE_WITHOUT_TABS: u32 = 3;

/// The time within which those times are counted (Datardo's choice).
pub const TIMES_WINDOW_MS: f64 = 60_000.0;

/// How long **Wait** waits before the dialog comes back when the window still does not answer (Datardo's choice).
pub const WAIT_MS: u64 = 30_000;

/// How many times the window process was gone within the last minute, from the times it was, as of `now`.
#[must_use]
pub fn times_in_last_minute(times: &[f64], now: f64) -> usize {
    times.iter().filter(|time| now - **time < TIMES_WINDOW_MS).count()
}

fn button(title: &str, does: RecoverAction) -> RecoverButton {
    RecoverButton { title: title.to_owned(), does }
}

/// Feature: window.recover — *The window stopped working.* with **Reload** and **Quit**; *The window stopped working
/// 3 times in a minute.* with **Reload without the tabs** and **Quit**; *The window is not answering.* with **Wait**
/// and **Reload**.
#[must_use]
pub fn view(trouble: &WindowTrouble) -> RecoverView {
    let WindowTrouble::Gone { reason, times_in_minute } = trouble else {
        return RecoverView {
            message: "The window is not answering.".to_owned(),
            detail: None,
            buttons: vec![button("Wait", RecoverAction::Wait), button("Reload", RecoverAction::Reload)],
            log_line: "the window process does not answer".to_owned(),
        };
    };
    let log_line = format!("the window process is gone: {reason}");
    if *times_in_minute >= TIMES_BEFORE_WITHOUT_TABS {
        return RecoverView {
            message: format!("The window stopped working {TIMES_BEFORE_WITHOUT_TABS} times in a minute."),
            detail: None,
            buttons: vec![
                button("Reload without the tabs", RecoverAction::ReloadWithoutTabs),
                button("Quit", RecoverAction::Quit),
            ],
            log_line,
        };
    }
    RecoverView {
        message: "The window stopped working.".to_owned(),
        detail: Some(
            "Your connections are still open and the work in progress goes on. Reload brings the tabs back; text typed \
             in the last second may be lost."
                .to_owned(),
        ),
        buttons: vec![button("Reload", RecoverAction::Reload), button("Quit", RecoverAction::Quit)],
        log_line,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_recover {
        use super::super::*;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn titles(shown: &RecoverView) -> Vec<&str> {
            shown.buttons.iter().map(|button| button.title.as_str()).collect()
        }

        #[test]
        fn says_the_window_stopped_working_with_reload_and_quit_and_logs_the_reason() {
            let shown = view(&WindowTrouble::Gone { reason: "crashed".into(), times_in_minute: 1 });
            assert_eq!(shown.message, "The window stopped working.");
            assert_eq!(
                shown.detail.as_deref(),
                Some(
                    "Your connections are still open and the work in progress goes on. Reload brings the tabs back; \
                     text typed in the last second may be lost."
                )
            );
            assert_eq!(titles(&shown), vec!["Reload", "Quit"]);
            assert_eq!(shown.log_line, "the window process is gone: crashed");
        }

        #[test]
        fn the_third_time_in_a_minute_offers_reload_without_the_tabs_and_quit() {
            let shown = view(&WindowTrouble::Gone { reason: "killed".into(), times_in_minute: 3 });
            assert_eq!(shown.message, "The window stopped working 3 times in a minute.");
            assert_eq!(
                to_json(&shown.buttons),
                json!([
                    { "title": "Reload without the tabs", "does": "reload-without-tabs" },
                    { "title": "Quit", "does": "quit" },
                ])
            );
        }

        #[test]
        fn counts_three_kills_in_30_seconds_as_three_times_in_a_minute() {
            assert_eq!(times_in_last_minute(&[1_000.0, 11_000.0, 31_000.0], 31_000.0), 3);
            assert_eq!(times_in_last_minute(&[1_000.0, 11_000.0, 71_000.0], 71_000.0), 1);
        }

        #[test]
        fn says_the_window_is_not_answering_with_wait_and_reload() {
            let shown = view(&WindowTrouble::NotAnswering);
            assert_eq!(shown.message, "The window is not answering.");
            assert_eq!(titles(&shown), vec!["Wait", "Reload"]);
            assert_eq!(shown.log_line, "the window process does not answer");
        }

        #[test]
        fn reads_a_trouble_as_typescript_writes_it() {
            let trouble: WindowTrouble =
                serde_json::from_value(json!({ "kind": "gone", "reason": "oom", "timesInMinute": 2 })).unwrap();
            assert_eq!(trouble, WindowTrouble::Gone { reason: "oom".into(), times_in_minute: 2 });
            let trouble: WindowTrouble = serde_json::from_value(json!({ "kind": "not-answering" })).unwrap();
            assert_eq!(trouble, WindowTrouble::NotAnswering);
        }
    }
}
