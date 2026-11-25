//! Ported from `src/features/runner/notify.ts`
//! Feature: runner.notify. Short messages at the bottom right of the window that say what just happened and offer what
//! follows, without taking the focus. `view` says which show and how; the runner writes them.

use super::text;
use datardo_shared::feature::{Level, NotificationAction};
use datardo_shared::state::runner::{Notification, NotificationLevel};
use serde::{Deserialize, Serialize};

/// *info* and *success* go away after 6 seconds (Datardo's choice).
pub const GOES_AWAY_AFTER_MS: u64 = 6000;

/// At most 3 notifications show at once (Datardo's choice).
pub const SHOWN_AT_ONCE: usize = 3;

/// Work that ran longer than 30 seconds also notifies the system while the window is not in front (Datardo's
/// choice).
pub const SYSTEM_NOTIFICATION_AFTER_MS: f64 = 30_000.0;

/// How a screen reader is told of a notification.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Announce {
    /// At once.
    Assertive,
    /// Politely.
    Polite,
}

/// One notification as it shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationView {
    /// Its identifier.
    pub id: String,
    /// Its level.
    pub level: NotificationLevel,
    /// Its text.
    pub text: String,
    /// Its buttons.
    pub actions: Vec<NotificationAction>,
    /// A screen reader is told of an *error* at once, of the others politely.
    pub announce: Announce,
    /// *×3* when the same message arrived three times within 30 seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<String>,
    /// What **Details** shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// When it goes away by itself; never for *warning* and *error*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goes_away_after_ms: Option<u64>,
    /// Its line of the Log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_line: Option<u64>,
    /// The element it carries, when a feature draws it (`undo.notification@notification`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
}

/// Feature: runner.notify. The notifications shown, the newest at the bottom.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn view(notifications: &[Notification]) -> Vec<NotificationView> {
    let first = notifications.len().saturating_sub(SHOWN_AT_ONCE);
    notifications
        .get(first..)
        .unwrap_or_default()
        .iter()
        .map(|notification| {
            let goes_away = matches!(notification.level, Level::Info | Level::Success);
            NotificationView {
                id: notification.id.clone(),
                level: notification.level,
                text: notification.text.clone(),
                actions: notification.actions.clone().unwrap_or_default(),
                announce: if notification.level == Level::Error { Announce::Assertive } else { Announce::Polite },
                times: (notification.count > 1).then(|| text::times(notification.count as f64)),
                details: notification.details.clone(),
                goes_away_after_ms: goes_away.then_some(GOES_AWAY_AFTER_MS),
                log_line: notification.log_line,
                element: notification.element.clone(),
            }
        })
        .collect()
}

/// Some work that ended: how long it ran, whether the window is in front, and the setting
/// `datardo.runner.systemNotifications`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EndedWork {
    /// How long it ran, in milliseconds.
    pub duration_ms: f64,
    /// Whether the window is in front.
    pub window_in_front: bool,
    /// The setting.
    pub setting: bool,
}

/// Whether the end of some work also shows as a notification of the system.
#[must_use]
pub fn notifies_the_system(work: EndedWork) -> bool {
    work.setting && !work.window_in_front && work.duration_ms > SYSTEM_NOTIFICATION_AFTER_MS
}

#[cfg(test)]
mod tests {
    use super::super::error::{ErrorContext, ErrorFacts, error_message, without_secrets};
    use super::*;
    use serde_json::json;

    fn notification(number: u64, level: Level, text: &str) -> Notification {
        Notification {
            id: format!("n{number}"),
            level,
            text: text.to_owned(),
            feature: None,
            details: None,
            actions: None,
            element: None,
            count: 1,
            time: 0.0,
            log_line: Some(number),
        }
    }

    mod runner_notify {
        use super::*;

        #[test]
        fn lets_info_and_success_go_away_after_6_seconds_and_keeps_warnings_and_errors() {
            let all: Vec<Notification> = [Level::Info, Level::Success, Level::Warning, Level::Error]
                .into_iter()
                .enumerate()
                .map(|(at, level)| notification(at as u64, level, "text"))
                .collect();
            let away =
                |shown: Vec<NotificationView>| shown.iter().map(|item| item.goes_away_after_ms).collect::<Vec<_>>();
            assert_eq!(away(view(&all[..2])), [Some(6000), Some(6000)]);
            assert_eq!(away(view(&all[2..])), [None, None]);
        }

        #[test]
        fn shows_at_most_3_at_once_the_newest_at_the_bottom() {
            let all: Vec<Notification> = ["one", "two", "three", "four"]
                .into_iter()
                .enumerate()
                .map(|(at, text)| notification(at as u64, Level::Warning, text))
                .collect();
            assert_eq!(view(&all).iter().map(|item| item.text.as_str()).collect::<Vec<_>>(), ["two", "three", "four"]);
        }

        #[test]
        fn counts_the_same_message_on_the_one_shown() {
            let mut same = notification(1, Level::Warning, "Same.");
            same.count = 3;
            assert_eq!(view(&[same])[0].times.as_deref(), Some("×3"));
        }

        #[test]
        fn tells_a_screen_reader_of_an_error_at_once_and_of_the_others_politely() {
            let all = [notification(1, Level::Error, "Failed."), notification(2, Level::Info, "Done.")];
            assert_eq!(
                view(&all).iter().map(|item| item.announce).collect::<Vec<_>>(),
                [Announce::Assertive, Announce::Polite]
            );
        }

        #[test]
        fn tells_the_system_when_work_longer_than_30_seconds_ends_while_the_window_is_not_in_front() {
            let work = |duration_ms: f64, window_in_front: bool, setting: bool| {
                notifies_the_system(EndedWork { duration_ms, window_in_front, setting })
            };
            assert!(work(31_000.0, false, true));
            assert!(!work(31_000.0, true, true));
            assert!(!work(29_000.0, false, true));
            assert!(!work(31_000.0, false, false));
        }
    }

    mod runner_error {
        use super::*;

        #[test]
        fn gives_each_error_its_kind_and_its_message() {
            let cases = [
                (
                    json!({ "code": 13, "message": "not authorized" }),
                    "not allowed",
                    "The user of Local is not allowed to do this.",
                ),
                (
                    json!({ "code": 50, "message": "exceeded time limit" }),
                    "timed out",
                    "The server took longer than 60 seconds.",
                ),
                (
                    json!({ "code": 11000, "message": "E11000 duplicate key error collection: shop.users index: email_1 dup key" }),
                    "conflict",
                    "A document with the same email_1 already exists.",
                ),
                (
                    json!({ "name": "MongoNetworkError", "message": "connection closed" }),
                    "not connected",
                    "Local is not connected.",
                ),
                (
                    json!({ "message": "NOAUTH Authentication required." }),
                    "not allowed",
                    "The user of Local is not allowed to do this.",
                ),
                (
                    json!({ "message": "WRONGTYPE Operation against a key" }),
                    "invalid",
                    "The key holds another type of value.",
                ),
                (
                    json!({ "message": "READONLY You can't write against a read only replica." }),
                    "not allowed",
                    "This server is a replica and does not accept writes.",
                ),
                (json!({ "message": "OOM command not allowed" }), "other", "The server is out of memory."),
                (json!({ "message": "Socket closed unexpectedly" }), "not connected", "Local is not connected."),
                (json!({ "code": "ENOSPC", "message": "no space left" }), "disk", "The disk is full."),
                (
                    json!({ "code": "EACCES", "message": "permission denied", "path": "C:\\out.json" }),
                    "not allowed",
                    "Datardo may not write to C:\\out.json.",
                ),
                (
                    json!({ "code": "ECONNREFUSED", "message": "connect ECONNREFUSED" }),
                    "not connected",
                    "Local is not connected.",
                ),
            ];
            let context = ErrorContext { connection: Some("Local".to_owned()), ..ErrorContext::default() };
            for (error, kind, message) in cases {
                let shown = error_message(&ErrorFacts::of_json(&error), &context);
                assert_eq!(serde_json::to_value(shown.kind).unwrap_or_default(), json!(kind), "{error}");
                assert_eq!(shown.message, message, "{error}");
            }
        }

        #[test]
        fn never_shows_a_password_of_a_connection_string() {
            let shown = error_message(
                &ErrorFacts::of_text("could not reach mongodb://app:s3cret@host:27017"),
                &ErrorContext::default(),
            );
            assert_eq!(shown.message, "could not reach mongodb://app:***@host:27017");
            assert!(!shown.details.contains("s3cret"));
            assert_eq!(without_secrets("redis://:pa55@cache:6379"), "redis://:***@cache:6379");
        }

        #[test]
        fn adds_the_code_to_the_details() {
            let shown = error_message(
                &ErrorFacts::of_json(&json!({ "code": 11000, "message": "E11000" })),
                &ErrorContext::default(),
            );
            assert_eq!(shown.details, "E11000 (11000)");
            assert_eq!(error_message(&ErrorFacts::of_json(&json!("plain")), &ErrorContext::default()).details, "plain");
        }
    }
}
