//! Ported from `src/features/connection/copy-string.ts`
//! Feature: connection.copy-string — puts the saved connection string on the clipboard, password included. The main
//! process reads it in the secret storage and writes the clipboard: the text never reaches the window.

use super::text::organize_text;
use super::types::{json_fields, nothing_to_do, target_connection};
use datardo_shared::feature::{After, Context, Decided, Level, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What the main process answers: whether something was copied, and the name of the connection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CopyResult {
    /// Whether something was copied.
    pub copied: bool,
    /// The name of the connection.
    pub name: String,
}

/// Feature: connection.copy-string — asks the main process to copy the connection string of the connection.
///
/// # Errors
///
/// None: it always decides.
pub fn request(context: &Context, _args: &Json) -> Decided<ReadStart> {
    let Some(connection) = target_connection(context) else {
        return Ok(ReadStart::Outcome(nothing_to_do("Copy connection string", "Nothing to undo.")));
    };
    Ok(ReadStart::Request(ReadRequest::App {
        action: "connection.copy-string".to_owned(),
        args: json!({ "connection": connection.saved.id, "name": connection.saved.name }),
    }))
}

/// Feature: connection.copy-string — what was copied, from the reply of the main process.
#[must_use]
pub fn copy_result(replies: &[Reply], args: &Json) -> CopyResult {
    let first = replies.first().map_or(Json::Null, Reply::to_json);
    let reply = json_fields(Some(&first));
    let name = json_fields(Some(args)).get("name").and_then(Json::as_str);
    CopyResult {
        copied: reply.get("copied") == Some(&Json::Bool(true)),
        name: reply.get("name").and_then(Json::as_str).or(name).unwrap_or("").to_owned(),
    }
}

/// Feature: connection.copy-string — [`copy_result`] as the JSON the runner gives back.
///
/// # Errors
///
/// None.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&copy_result(replies, args)))
}

/// Feature: connection.copy-string — the notification, and the Log line with the name, never the text.
#[must_use]
pub fn after(result: &Json, _context: &Context) -> Vec<After> {
    if result.get("copied") != Some(&Json::Bool(true)) {
        return Vec::new();
    }
    let name = result.get("name").and_then(Json::as_str).unwrap_or("");
    vec![
        After::Notify {
            level: Level::Success,
            text: organize_text::COPIED.to_owned(),
            actions: None,
            details: None,
            element: None,
        },
        After::Log { text: organize_text::copied_log(name) },
    ]
}

/// Feature: connection.copy-string.
pub const FEATURE: ReadFeature = ReadFeature { id: "connection.copy-string", request, parse, after: Some(after) };

#[cfg(test)]
mod connection_copy_string {
    use super::*;
    use crate::connection::testing::{assert_json, context_of, decided, mongo_connection, on, started, state_of};
    use serde_json::json;

    fn context() -> Context {
        let local = mongo_connection(&json!({}));
        context_of("connection.copy-string", state_of(std::slice::from_ref(&local)), on(&local))
    }

    #[test]
    fn asks_the_main_process_for_the_copy_with_the_name_only() {
        assert_json(
            &started(request(&context(), &Json::Null)),
            &json!({ "kind": "app", "action": "connection.copy-string", "args": { "connection": "c-local", "name": "Local" } }),
        );
    }

    #[test]
    fn tells_that_it_was_copied_and_logs_the_name_not_the_text() {
        let result =
            decided(parse(&[Reply::App(json!({ "copied": true, "name": "Local" }))], &json!({ "name": "Local" })));
        assert_json(
            &after(&result, &context()),
            &json!([
                { "kind": "notify", "level": "success", "text": "Connection string copied (it may contain the password)" },
                { "kind": "log", "text": "copied the connection string of Local" },
            ]),
        );
    }

    #[test]
    fn says_nothing_when_nothing_was_copied() {
        let result = decided(parse(&[Reply::App(json!({ "copied": false }))], &json!({ "name": "Local" })));
        assert!(after(&result, &context()).is_empty());
    }
}
