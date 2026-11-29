//! Ported from `src/features/runner/notify.ts`
//! Feature: runner.notify. Short messages at the bottom right of the window that say what just happened and offer what
//! follows, without taking the focus. The window draws them; the runner writes them, and [`notifies_the_system`] says
//! when the end of some work is also a notification of the system.

/// Work that ran longer than 30 seconds also notifies the system while the window is not in front (Datardo's
/// choice).
pub const SYSTEM_NOTIFICATION_AFTER_MS: f64 = 30_000.0;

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

    mod runner_notify {
        use super::*;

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
            assert_eq!(shown.message, "could not reach mongodb://…@host:27017");
            assert!(!shown.details.contains("s3cret") && !shown.details.contains("app"));
            assert_eq!(without_secrets("redis://:pa55@cache:6379"), "redis://…@cache:6379");
        }

        #[test]
        fn takes_out_everything_up_to_the_last_at_whatever_the_password_holds() {
            let shown = |text: &str| error_message(&ErrorFacts::of_text(text), &ErrorContext::default());
            let cases = [
                (
                    "Invalid connection string \"mongodb://ada:s3cret@/db\"",
                    "Invalid connection string \"mongodb://…@/db\"",
                ),
                (
                    "Protocol and host list are required in \"mongodb+srv://ada:pa/ss@host/?a=1\"",
                    "Protocol and host list are required in \"mongodb+srv://…@host/?a=1\"",
                ),
                (
                    "can't reach redis://:p@ss@cache:6379 nor rediss://u:p@h",
                    "can't reach redis://…@cache:6379 nor rediss://…@h",
                ),
                (
                    "Invalid connection string mongodb://u:pa/ss@h:27017",
                    "Invalid connection string mongodb://…@h:27017",
                ),
            ];
            for (text, expected) in cases {
                let error = shown(text);
                assert_eq!(error.message, expected);
                assert_eq!(error.details, expected);
            }
        }

        #[test]
        fn leaves_a_text_without_credentials_as_it_is() {
            for text in [
                "connect ECONNREFUSED 127.0.0.1:27017",
                "mongodb://db1:27017,db2:27017/app?replicaSet=rs0",
                "mail ada@example.com about mongodb://h/",
            ] {
                assert_eq!(without_secrets(text), text);
            }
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
