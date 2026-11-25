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
