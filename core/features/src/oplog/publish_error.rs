//! Ported from `src/features/oplog/publish-error.ts`
//! Feature: oplog.publish-error. Tells the user that a write was saved but couldn't be published, without repeating
//! it at every write. The warning is drawn by `runner.notify`; the errors in between are kept as the connection's last
//! error, which the tool `redis_oplog_status` reports.

use super::text;
use super::types::{OplogState, OplogStateEvent, PublishFailure};
use datardo_shared::feature::Level;
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::AppEvent;
use datardo_shared::text_units::is_js_space;
use serde::{Deserialize, Serialize};

/// The warning is shown at most once every 30 seconds for each MongoDB connection.
pub const WARN_EVERY_MS: f64 = 30_000.0;

/// What the warning is decided from: the part of the state, the connection, its name, the error, and the time.
#[derive(Clone, PartialEq, Debug)]
pub struct PublishErrorState<'a> {
    /// The publishing part of the app's state.
    pub oplog: &'a OplogState,
    /// The MongoDB connection.
    pub connection: ConnectionId,
    /// The MongoDB connection's name.
    pub name: String,
    /// The error.
    pub error: String,
    /// What must never show in the warning: the linked connection's connection string and its password.
    pub secrets: Vec<String>,
    /// The time, in milliseconds since 1970.
    pub now: f64,
}

/// The warning of a failure.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PublishWarning {
    /// Always a warning.
    pub level: Level,
    /// Its text.
    pub text: String,
}

/// What follows the failure: the event that keeps it, and the warning when it is time to show one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PublishErrorView {
    /// The event of the app's state.
    pub event: AppEvent,
    /// The warning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<PublishWarning>,
}

/// Whether two characters are the same without regard to case, as a regular expression with `iu` compares them.
fn same_letter(character: char, wanted: char) -> bool {
    character.to_ascii_lowercase() == wanted || (wanted == 's' && character == 'ſ')
}

/// Where a `redis://` or `rediss://` starts at `at`, without regard to case: the length of the scheme and `://`.
fn scheme_at(characters: &[char], at: usize) -> Option<usize> {
    let word = ['r', 'e', 'd', 'i', 's'];
    let rest = characters.get(at..)?;
    if rest.len() < word.len() || !word.iter().zip(rest).all(|(wanted, character)| same_letter(*character, *wanted)) {
        return None;
    }
    let mut length = word.len();
    if rest.get(length).is_some_and(|character| same_letter(*character, 's')) && rest.get(length + 1) == Some(&':') {
        length += 1;
    }
    (rest.get(length..length + 3) == Some(&[':', '/', '/'][..])).then_some(length + 3)
}

/// A connection string's credentials removed: `(rediss?:\/\/)[^@\s/]*@` written as its scheme alone.
fn without_credentials(error: &str) -> String {
    let characters: Vec<char> = error.chars().collect();
    let mut written = String::with_capacity(error.len());
    let mut at = 0;
    while at < characters.len() {
        if let Some(scheme) = scheme_at(&characters, at) {
            let start = at + scheme;
            let user = characters
                .get(start..)
                .unwrap_or_default()
                .iter()
                .take_while(|character| **character != '@' && **character != '/' && !is_js_space(**character))
                .count();
            if characters.get(start + user) == Some(&'@') {
                written.extend(characters.get(at..start).unwrap_or_default());
                at = start + user + 1;
                continue;
            }
        }
        if let Some(character) = characters.get(at) {
            written.push(*character);
        }
        at += 1;
    }
    written
}

/// The error without the secrets it may hold: a connection string's credentials, and each secret given, as `***`.
#[must_use]
pub fn without_secrets(error: &str, secrets: &[String]) -> String {
    secrets
        .iter()
        .filter(|secret| !secret.is_empty())
        .fold(without_credentials(error), |text, secret| text.replace(secret.as_str(), "***"))
}

/// Whether the warning is shown now: never shown for the connection, or last shown 30 seconds ago or more.
#[must_use]
pub fn is_time_to_warn(oplog: &OplogState, connection: &ConnectionId, now: f64) -> bool {
    oplog.warned_at.get(connection.as_str()).is_none_or(|last| now - last.0 >= WARN_EVERY_MS)
}

/// Feature: oplog.publish-error.
#[must_use]
pub fn view(state: &PublishErrorState<'_>) -> PublishErrorView {
    let message = without_secrets(&state.error, &state.secrets);
    let warned = is_time_to_warn(state.oplog, &state.connection, state.now);
    let warning = warned.then(|| PublishWarning { level: Level::Warning, text: text::warning(&state.name, &message) });
    PublishErrorView {
        event: AppEvent::Oplog(OplogStateEvent::Failed {
            connection: state.connection.clone(),
            failure: PublishFailure { time: state.now, message },
            warned,
        }),
        warning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oplog::types::{initial_oplog_state, reduce_oplog};

    fn local() -> ConnectionId {
        ConnectionId::from("c-local")
    }

    fn stopped() -> String {
        text::no_answer("cache", 6379.0)
    }

    fn fail(oplog: &OplogState, connection: &ConnectionId, now: f64, error: &str) -> PublishErrorView {
        let name = if *connection == local() { "Local" } else { "Other" };
        view(&PublishErrorState {
            oplog,
            connection: connection.clone(),
            name: name.to_owned(),
            error: error.to_owned(),
            secrets: Vec::new(),
            now,
        })
    }

    fn reduced(oplog: OplogState, event: &AppEvent) -> OplogState {
        match event {
            AppEvent::Oplog(event) => reduce_oplog(oplog, event),
            _ => oplog,
        }
    }

    mod oplog_publish_error {
        use super::*;

        #[test]
        fn warns_naming_the_connection_and_the_error_and_keeps_it_as_the_last_error() {
            let shown = fail(&initial_oplog_state(), &local(), 1000.0, &stopped());
            assert_eq!(
                shown.warning,
                Some(PublishWarning { level: Level::Warning, text: text::warning("Local", &stopped()) })
            );
            let text = shown.warning.as_ref().map(|warning| warning.text.clone()).unwrap_or_default();
            assert!(text.contains("Local") && text.contains(&stopped()));
            let after = reduced(initial_oplog_state(), &shown.event);
            assert_eq!(
                after.last_errors.get(local().as_str()),
                Some(&PublishFailure { time: 1000.0, message: stopped() })
            );
        }

        #[test]
        fn shows_one_warning_for_ten_failures_within_30_seconds_and_again_30_seconds_after_the_warning() {
            let mut oplog = initial_oplog_state();
            let mut warned = Vec::new();
            for index in 0..10 {
                let now = f64::from(index) * 2000.0;
                let shown = fail(&oplog, &local(), now, &stopped());
                if shown.warning.is_some() {
                    warned.push(now);
                }
                oplog = reduced(oplog, &shown.event);
            }
            assert_eq!(warned, [0.0]);
            assert!(fail(&oplog, &local(), WARN_EVERY_MS, &stopped()).warning.is_some());
        }

        #[test]
        fn warns_for_each_of_two_connections_failing_at_the_same_time() {
            let first = fail(&initial_oplog_state(), &local(), 5.0, &stopped());
            let oplog = reduced(initial_oplog_state(), &first.event);
            assert!(first.warning.is_some());
            assert!(fail(&oplog, &ConnectionId::from("c-other"), 5.0, &stopped()).warning.is_some());
        }

        #[test]
        fn never_shows_the_linked_connection_string_or_its_password() {
            let oplog = initial_oplog_state();
            let shown = view(&PublishErrorState {
                oplog: &oplog,
                connection: local(),
                name: "Local".to_owned(),
                error: "connect ECONNREFUSED redis://admin:s3cret@cache:6379 (s3cret)".to_owned(),
                secrets: vec!["s3cret".to_owned(), "redis://admin:s3cret@cache:6379".to_owned()],
                now: 0.0,
            });
            let text = shown.warning.map(|warning| warning.text).unwrap_or_default();
            assert!(!text.contains("s3cret") && !text.contains("admin:"), "{text}");
            assert_eq!(without_secrets("redis://user:pw@host:1", &[]), "redis://host:1");
        }

        #[test]
        fn warns_about_a_linked_connection_removed_since() {
            let shown = fail(&initial_oplog_state(), &local(), 0.0, text::MISSING_LINK);
            assert!(shown.warning.is_some_and(|warning| {
                warning.text.contains("The linked connection is missing: choose it again in the connection.")
            }));
        }

        #[test]
        fn forgets_the_errors_of_a_connection_once_it_is_removed_so_the_next_failure_warns_again() {
            let oplog = reduced(initial_oplog_state(), &fail(&initial_oplog_state(), &local(), 0.0, &stopped()).event);
            let forgotten = reduce_oplog(oplog, &OplogStateEvent::Forgotten { connection: local() });
            assert_eq!(forgotten, initial_oplog_state());
        }
    }
}
