//! Ported from `src/features/runner/error.ts`
//! Feature: runner.error. An error Datardo did not decide (the server said no, the network dropped, the disk is full)
//! in the product's words, with the original text and code under **Details**, and never a secret.

use datardo_shared::js::{is_js_space, js_number_text, json_text};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// What kind of error it is, which decides what is offered with it (**Reconnect** for *not connected*).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ErrorKind {
    /// The connection is not connected.
    #[serde(rename = "not connected")]
    NotConnected,
    /// It took too long.
    #[serde(rename = "timed out")]
    TimedOut,
    /// The user may not do it.
    #[serde(rename = "not allowed")]
    NotAllowed,
    /// What it needs is not there.
    #[serde(rename = "not found")]
    NotFound,
    /// It clashes with what is there.
    #[serde(rename = "conflict")]
    Conflict,
    /// What was sent is not valid.
    #[serde(rename = "invalid")]
    Invalid,
    /// The disk.
    #[serde(rename = "disk")]
    Disk,
    /// Anything else.
    #[serde(rename = "other")]
    Other,
}

/// What the message needs to know of where the error happened.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorContext {
    /// The name of the connection the error came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// The time limit of what was sent, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_limit_seconds: Option<f64>,
    /// Whether that time limit is the one of the setting `datardo.query.timeLimitSeconds` (a query of a collection
    /// tab, ten times as long for a pipeline that writes), which the message then names.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub time_limit_of_setting: bool,
    /// The file or folder that was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// An error as the user reads it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ShownError {
    /// Its kind.
    pub kind: ErrorKind,
    /// The message.
    pub message: String,
    /// The original text and code of the server or the system, without a secret.
    pub details: String,
}

/// The code of an error: a server's number (`11000`) or a system's name (`ENOSPC`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ErrorCode {
    /// A number.
    Number(f64),
    /// A name.
    Text(String),
}

/// What is read of an error, whatever threw it: its text, its code, its name and the path it names.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ErrorFacts {
    /// The message.
    pub text: String,
    /// The code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<ErrorCode>,
    /// The name (`MongoNetworkError`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The path of a system error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl ErrorFacts {
    /// The facts of an error with only a text.
    #[must_use]
    pub fn of_text(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    /// The facts of an error as JSON, as the TypeScript reads a thrown value: an object's `message`, `code`, `name` and
    /// `path`, or the text of anything else.
    #[must_use]
    pub fn of_json(error: &Json) -> Self {
        let record = match error {
            Json::Object(record) => record,
            Json::Array(_) => return Self::of_text(json_text(error)),
            Json::String(text) => return Self::of_text(text.clone()),
            Json::Number(number) => return Self::of_text(js_number_text(number.as_f64().unwrap_or(f64::NAN))),
            Json::Bool(value) => return Self::of_text(value.to_string()),
            Json::Null => return Self::of_text("null"),
        };
        let text = record.get("message").and_then(Json::as_str).map_or_else(|| json_text(error), str::to_owned);
        let code = match record.get("code") {
            Some(Json::String(code)) => Some(ErrorCode::Text(code.clone())),
            Some(Json::Number(code)) => code.as_f64().map(ErrorCode::Number),
            _ => None,
        };
        let text_of = |name: &str| record.get(name).and_then(Json::as_str).map(str::to_owned);
        Self { text, code, name: text_of("name"), path: text_of("path") }
    }

    fn number_code(&self) -> Option<f64> {
        match self.code {
            Some(ErrorCode::Number(code)) => Some(code),
            _ => None,
        }
    }

    fn text_code(&self) -> Option<&str> {
        match &self.code {
            Some(ErrorCode::Text(code)) => Some(code),
            _ => None,
        }
    }
}

/// Feature: runner.error. The error in the product's words.
#[must_use]
pub fn error_message(facts: &ErrorFacts, context: &ErrorContext) -> ShownError {
    let text = without_secrets(&facts.text);
    let details = match &facts.code {
        None => text.clone(),
        Some(ErrorCode::Number(code)) => format!("{text} ({})", js_number_text(*code)),
        Some(ErrorCode::Text(code)) => format!("{text} ({code})"),
    };
    let (kind, message) = mongo_case(facts, context)
        .or_else(|| redis_case(&text, context))
        .or_else(|| system_case(facts, context))
        .unwrap_or_else(|| (ErrorKind::Other, text.clone()));
    ShownError { kind, message, details }
}

/// A letter of `[a-z]` as a regular expression with `iu` reads it: either case, and `ſ` and `K` (the Kelvin sign).
fn folded(character: char) -> char {
    match character {
        'ſ' => 's',
        '\u{212A}' => 'k',
        _ => character.to_ascii_lowercase(),
    }
}

fn is_scheme_character(character: char) -> bool {
    let character = folded(character);
    character.is_ascii_lowercase() || character.is_ascii_digit() || matches!(character, '+' | '.' | '-')
}

/// The end of a connection string's credentials starting at `at`: where the user ends, and where the `@` is.
fn credentials_at(characters: &[char], at: usize) -> Option<(usize, usize)> {
    if !characters.get(at).is_some_and(|character| folded(*character).is_ascii_lowercase()) {
        return None;
    }
    let mut end = at + 1;
    while characters.get(end).is_some_and(|character| is_scheme_character(*character)) {
        end += 1;
    }
    if characters.get(end..end + 3) != Some(&[':', '/', '/'][..]) {
        return None;
    }
    end += 3;
    while characters.get(end).is_some_and(|character| !matches!(character, ':' | '/' | '@') && !is_js_space(*character))
    {
        end += 1;
    }
    let user_end = end;
    if characters.get(end) != Some(&':') {
        return None;
    }
    end += 1;
    while characters.get(end).is_some_and(|character| *character != '@' && !is_js_space(*character)) {
        end += 1;
    }
    (characters.get(end) == Some(&'@')).then_some((user_end, end))
}

/// A connection string in a text, with its password replaced by `***`:
/// `/([a-z][a-z0-9+.-]*:\/\/[^:/@\s]*):([^@\s]*)@/giu` written as `$1:***@`.
#[must_use]
pub fn without_secrets(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut written = String::with_capacity(text.len());
    let mut at = 0;
    while at < characters.len() {
        if let Some((user_end, sign)) = credentials_at(&characters, at) {
            written.extend(characters.get(at..user_end).unwrap_or_default());
            written.push_str(":***@");
            at = sign + 1;
            continue;
        }
        if let Some(character) = characters.get(at) {
            written.push(*character);
        }
        at += 1;
    }
    written
}

type Case = (ErrorKind, String);

fn not_connected(context: &ErrorContext) -> Case {
    (
        ErrorKind::NotConnected,
        format!("{} is not connected.", context.connection.as_deref().unwrap_or("The connection")),
    )
}

fn not_allowed(context: &ErrorContext) -> Case {
    (
        ErrorKind::NotAllowed,
        format!("The user of {} is not allowed to do this.", context.connection.as_deref().unwrap_or("the connection")),
    )
}

/// The name of the index in a duplicate key error: `/index: (\S+)/u`.
fn index_of(text: &str) -> Option<&str> {
    let mut rest = text;
    while let Some(found) = rest.find("index: ") {
        let after = &rest[found + "index: ".len()..];
        let name = after.split(is_js_space).next().unwrap_or_default();
        if !name.is_empty() {
            return Some(name);
        }
        rest = &rest[found + 1..];
    }
    None
}

fn mongo_case(facts: &ErrorFacts, context: &ErrorContext) -> Option<Case> {
    match facts.number_code() {
        Some(code) if code == 18.0 || code == 13.0 => return Some(not_allowed(context)),
        Some(50.0) => {
            let seconds = context.time_limit_seconds.unwrap_or(60.0);
            if context.time_limit_of_setting {
                return Some((ErrorKind::TimedOut, crate::query::text::run::time_limit(seconds)));
            }
            let seconds = js_number_text(seconds);
            return Some((ErrorKind::TimedOut, format!("The server took longer than {seconds} seconds.")));
        }
        Some(11_000.0) => {
            let index = index_of(&facts.text).unwrap_or("key");
            return Some((ErrorKind::Conflict, format!("A document with the same {index} already exists.")));
        }
        _ => {}
    }
    let lost =
        ["MongoNetworkError", "MongoNetworkTimeoutError", "MongoServerSelectionError", "MongoTopologyClosedError"];
    facts.name.as_deref().is_some_and(|name| lost.contains(&name)).then(|| not_connected(context))
}

/// Whether a text starts with a word: `/^WORD\b/u`.
fn starts_with_word(text: &str, word: &str) -> bool {
    text.strip_prefix(word)
        .is_some_and(|rest| !rest.chars().next().is_some_and(|next| next.is_ascii_alphanumeric() || next == '_'))
}

/// Whether a text holds an ASCII phrase, without regard to case, as a regular expression with `iu` finds it.
fn contains_any_case(text: &str, phrase: &str) -> bool {
    let folded_text: Vec<char> = text.chars().map(folded).collect();
    let phrase: Vec<char> = phrase.chars().collect();
    folded_text.windows(phrase.len()).any(|window| window == phrase.as_slice())
}

fn redis_case(text: &str, context: &ErrorContext) -> Option<Case> {
    if ["NOAUTH", "WRONGPASS", "NOPERM"].iter().any(|word| starts_with_word(text, word)) {
        return Some(not_allowed(context));
    }
    if text.starts_with("WRONGTYPE") {
        return Some((ErrorKind::Invalid, "The key holds another type of value.".to_owned()));
    }
    if text.starts_with("READONLY") {
        return Some((ErrorKind::NotAllowed, "This server is a replica and does not accept writes.".to_owned()));
    }
    if text.starts_with("OOM") {
        return Some((ErrorKind::Other, "The server is out of memory.".to_owned()));
    }
    ["socket closed", "the client is closed", "connection is closed"]
        .iter()
        .any(|phrase| contains_any_case(text, phrase))
        .then(|| not_connected(context))
}

fn system_case(facts: &ErrorFacts, context: &ErrorContext) -> Option<Case> {
    match facts.text_code()? {
        "ENOSPC" => Some((ErrorKind::Disk, "The disk is full.".to_owned())),
        "EACCES" | "EPERM" => {
            let place = facts.path.as_deref().or(context.path.as_deref()).unwrap_or("this place");
            Some((ErrorKind::NotAllowed, format!("Datardo may not write to {place}.")))
        }
        "ENOENT" => Some((ErrorKind::NotFound, without_secrets(&facts.text))),
        "ECONNREFUSED" | "ECONNRESET" | "ENOTFOUND" | "EHOSTUNREACH" => Some(not_connected(context)),
        "ETIMEDOUT" => Some((ErrorKind::TimedOut, without_secrets(&facts.text))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    mod runner_error {
        use super::*;

        fn stopped(context: &ErrorContext) -> ShownError {
            error_message(
                &ErrorFacts::of_json(&json!({ "code": 50, "message": "operation exceeded time limit" })),
                context,
            )
        }

        #[test]
        fn names_the_setting_for_a_query_stopped_at_its_time_limit() {
            let context =
                ErrorContext { time_limit_seconds: Some(2.0), time_limit_of_setting: true, ..ErrorContext::default() };
            let shown = stopped(&context);
            assert_eq!(serde_json::to_value(shown.kind).unwrap_or_default(), json!("timed out"));
            assert_eq!(
                shown.message,
                "Stopped after 2 seconds, the time limit of the setting datardo.query.timeLimitSeconds. Raise it, or narrow the query."
            );
        }

        #[test]
        fn does_not_name_the_setting_for_a_time_limit_of_the_features_own() {
            let context = ErrorContext { time_limit_seconds: Some(45.0), ..ErrorContext::default() };
            assert_eq!(stopped(&context).message, "The server took longer than 45 seconds.");
        }
    }
}
