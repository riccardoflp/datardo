//! Ported from `src/features/structure/model/replies.ts`
//! What the replies of the reads of `structure.read` hold: the documents of a cursor, whether a request failed and
//! with what message and code, whether a failure of `$listSearchIndexes` means that the server has no search.
//!
//! A reply is taken as the JSON the TypeScript `parse` was given ([`Reply::to_json`]): a request that failed is
//! `{ kind: "error", message, code? }`.
//!
//! [`Reply::to_json`]: datardo_shared::feature::Reply::to_json

use super::values::document_of;
use datardo_shared::json::{Json, JsonObject};

/// A request that failed, as the runner gives it to `parse` in place of its reply (`Failure` in the TypeScript).
#[derive(Clone, PartialEq, Debug)]
pub struct RequestFailure {
    /// The server's message.
    pub message: String,
    /// The server's code, when it gave one.
    pub code: Option<f64>,
}

/// The failure a reply stands for (`{ kind: "error", message, code? }`); `None` for a reply.
#[must_use]
pub fn failure_of(reply: &Json) -> Option<RequestFailure> {
    let object = reply.as_object()?;
    if object.get("kind").and_then(Json::as_str) != Some("error") {
        return None;
    }
    let message = object.get("message").and_then(Json::as_str)?;
    Some(RequestFailure { message: message.to_owned(), code: object.get("code").and_then(Json::as_f64) })
}

/// The documents of a reply: an array, or a command's cursor (`{ cursor: { firstBatch: [ … ] } }`).
#[must_use]
pub fn documents_of(reply: &Json) -> Vec<JsonObject> {
    let documents = |items: &[Json]| items.iter().filter_map(|item| document_of(Some(item)).cloned()).collect();
    match reply {
        Json::Array(items) => documents(items),
        Json::Object(object) => match object.get("cursor") {
            Some(Json::Object(cursor)) => match cursor.get("firstBatch") {
                Some(Json::Array(batch)) => documents(batch),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Whether `hello` says that the server is a mongos: `msg: "isdbgrid"`.
#[must_use]
pub fn is_mongos(reply: &Json) -> bool {
    failure_of(reply).is_none() && reply.get("msg").and_then(Json::as_str) == Some("isdbgrid")
}

/// SearchNotEnabled, CommandNotFound, CommandNotSupported, an unknown stage (servers before 6.0.7).
const UNSUPPORTED_CODES: [f64; 5] = [31082.0, 59.0, 115.0, 40324.0, 6_047_401.0];

/// SearchIndexManagementHostUnreachable: the server has search, but its mongot does not answer now.
const UNREACHABLE_CODES: [f64; 1] = [508.0];

/// What the TypeScript's pattern `/requires additional configuration|only supported (with|on) (MongoDB )?Atlas|…/iu`
/// finds, each of its alternatives written out.
const UNSUPPORTED_TEXTS: [&str; 8] = [
    "requires additional configuration",
    "only supported with MongoDB Atlas",
    "only supported with Atlas",
    "only supported on MongoDB Atlas",
    "only supported on Atlas",
    "Unrecognized pipeline stage name: '$listSearchIndexes'",
    "search index commands are not supported",
    "mongot",
];

/// The alternatives of `/Error connecting to Search Index Management service|…|connectivity of gRPC channel/iu`.
const UNREACHABLE_TEXTS: [&str; 3] = [
    "Error connecting to Search Index Management service",
    "SearchIndexManagementHostUnreachable",
    "connectivity of gRPC channel",
];

/// A character as the flags `iu` of a regular expression compare it: its simple case folding.
fn folded(character: char) -> char {
    if character == '\u{17f}' {
        return 's';
    }
    let mut lower = character.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(one), None) => one,
        _ => character,
    }
}

/// Whether a text holds one of some texts, the case left aside as the flags `iu` leave it aside.
fn holds_any(text: &str, needles: &[&str]) -> bool {
    let text: Vec<char> = text.chars().map(folded).collect();
    needles.iter().any(|needle| {
        let needle: Vec<char> = needle.chars().map(folded).collect();
        text.windows(needle.len()).any(|window| window == needle.as_slice())
    })
}

/// Whether a failure of `$listSearchIndexes` says that the server has no search, rather than that it went wrong.
#[must_use]
pub fn is_search_unsupported(failure: &RequestFailure) -> bool {
    let has_code = |codes: &[f64]| failure.code.is_some_and(|code| codes.contains(&code));
    let unreachable = has_code(&UNREACHABLE_CODES) || holds_any(&failure.message, &UNREACHABLE_TEXTS);
    if unreachable {
        return false;
    }
    has_code(&UNSUPPORTED_CODES) || holds_any(&failure.message, &UNSUPPORTED_TEXTS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tells_a_server_without_search_from_one_whose_search_does_not_answer() {
        let failure = |message: &str, code: Option<f64>| RequestFailure { message: message.to_owned(), code };
        assert!(is_search_unsupported(&failure("$listSearchIndexes stage is only supported on MongoDB ATLAS", None)));
        assert!(is_search_unsupported(&failure("x", Some(31082.0))));
        assert!(!is_search_unsupported(&failure("mongot: connectivity of gRPC channel lost", Some(31082.0))));
        assert!(!is_search_unsupported(&failure("boom", None)));
        assert_eq!(failure_of(&json!({ "kind": "error", "message": "m", "code": 59 })), Some(failure("m", Some(59.0))));
        assert!(is_mongos(&json!({ "msg": "isdbgrid" })));
        assert_eq!(documents_of(&json!({ "cursor": { "firstBatch": [{ "a": 1 }, 2] } })).len(), 1);
    }

    #[test]
    fn reads_failures_and_replies_as_the_typescript_did() {
        let fixture = crate::structure::testing::fixture();
        for entry in fixture["failures"].as_array().into_iter().flatten() {
            let failure = failure_of(&entry["reply"]);
            let written = failure.as_ref().map(|failure| {
                let mut object = serde_json::Map::new();
                object.insert("message".to_owned(), Json::from(failure.message.clone()));
                if let Some(code) = failure.code {
                    object.insert("code".to_owned(), datardo_shared::json::js_number(code));
                }
                Json::Object(object)
            });
            assert_eq!(written.unwrap_or(Json::Null), entry["failure"], "{}", entry["reply"]);
            let unsupported = failure.as_ref().map_or(Json::Null, |failure| Json::Bool(is_search_unsupported(failure)));
            assert_eq!(unsupported, entry["unsupported"], "{}", entry["reply"]);
        }
        for entry in fixture["replies"].as_array().into_iter().flatten() {
            assert_eq!(datardo_shared::json::to_json(&documents_of(&entry["reply"])), entry["documents"]);
            assert_eq!(Json::Bool(is_mongos(&entry["reply"])), entry["mongos"]);
        }
    }
}
