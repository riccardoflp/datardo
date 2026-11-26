//! Ported from `src/features/index/search-checks.ts`
//! Feature: index.search-checks
//!
//! The checks Datardo makes before sending a search index, and how a refusal of the server is said: a server without
//! search and one that cannot reach mongot are told apart from a real error.

use crate::index::text;
use crate::index::types::{SearchIndexType, ServerError, as_document};
use datardo_shared::json::Json;
use regress::Regex;
use std::sync::OnceLock;

/// The name an index gets when none is typed, by type: `default`, `vector_index`.
#[must_use]
pub fn default_search_name(type_: SearchIndexType) -> &'static str {
    match type_ {
        SearchIndexType::Search => "default",
        SearchIndexType::VectorSearch => "vector_index",
    }
}

/// The codes of a server without search: SearchNotEnabled, CommandNotFound, CommandNotSupported, unknown stages.
const UNSUPPORTED_CODES: [f64; 5] = [31082.0, 59.0, 115.0, 40324.0, 6_047_401.0];

/// SearchIndexManagementHostUnreachable: the server has search set up, but its mongot does not answer.
const UNREACHABLE_CODES: [f64; 1] = [508.0];

fn constant(cell: &'static OnceLock<Option<Regex>>, source: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::with_flags(source, "iu").ok()).as_ref()
}

fn unsupported_text() -> Option<&'static Regex> {
    static CELL: OnceLock<Option<Regex>> = OnceLock::new();
    constant(
        &CELL,
        r"requires additional configuration|only supported (with|on) (MongoDB )?Atlas|Unrecognized pipeline stage name: '\$listSearchIndexes'|no such command: '(create|update|drop)SearchIndex|search index commands are not supported|mongot",
    )
}

fn unreachable_text() -> Option<&'static Regex> {
    static CELL: OnceLock<Option<Regex>> = OnceLock::new();
    constant(
        &CELL,
        r"Error connecting to Search Index Management service|SearchIndexManagementHostUnreachable|connectivity of gRPC channel",
    )
}

fn found(pattern: Option<&Regex>, message: &str) -> bool {
    pattern.is_some_and(|pattern| pattern.find(message).is_some())
}

fn code_in(error: &ServerError, codes: &[f64]) -> bool {
    error.code.as_ref().and_then(Json::as_f64).is_some_and(|code| codes.contains(&code))
}

/// Feature: index.search-checks — the type of a definition by its shape; `None` when it has neither.
#[must_use]
pub fn definition_type(definition: &Json) -> Option<SearchIndexType> {
    let definition = as_document(definition)?;
    if definition.get("mappings").and_then(as_document).is_some() {
        return Some(SearchIndexType::Search);
    }
    definition.get("fields").is_some_and(Json::is_array).then_some(SearchIndexType::VectorSearch)
}

/// Feature: index.search-checks — why a definition of the other type is refused; `None` when it fits.
#[must_use]
pub fn type_mismatch(type_: SearchIndexType, definition: &Json) -> Option<&'static str> {
    let actual = definition_type(definition)?;
    if actual == type_ {
        return None;
    }
    Some(match type_ {
        SearchIndexType::Search => text::search::SEARCH_MISMATCH,
        SearchIndexType::VectorSearch => text::search::VECTOR_MISMATCH,
    })
}

/// Feature: index.search-checks — the error says the server cannot reach mongot now (rule 5).
#[must_use]
pub fn is_search_unreachable(error: &ServerError) -> bool {
    code_in(error, &UNREACHABLE_CODES)
        || error.code_name.as_deref() == Some("SearchIndexManagementHostUnreachable")
        || found(unreachable_text(), &error.message)
}

/// Feature: index.search-checks — the error says the server has no search (rule 4), and not rule 5.
#[must_use]
pub fn is_search_unsupported(error: &ServerError) -> bool {
    if is_search_unreachable(error) {
        return false;
    }
    code_in(error, &UNSUPPORTED_CODES) || found(unsupported_text(), &error.message)
}

/// Feature: index.search-checks — a validation error of mongot without the path of the command it was in:
/// `"userCommand.indexes[0].mappings" is required` is `"mappings" is required`.
#[must_use]
pub fn search_error_text(message: &str) -> String {
    // `/"userCommand\.indexes\[\d+\]\./gu` replaced with `"`.
    const START: &str = "\"userCommand.indexes[";
    let mut result = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(at) = rest.find(START) {
        let after = rest.get(at + START.len()..).unwrap_or("");
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let tail = after.get(digits..).unwrap_or("");
        if digits > 0
            && let Some(remaining) = tail.strip_prefix("].")
        {
            result.push_str(rest.get(..at).unwrap_or(""));
            result.push('"');
            rest = remaining;
        } else {
            // No match here: keep the quote and look again after it.
            result.push_str(rest.get(..=at).unwrap_or(""));
            rest = rest.get(at + 1..).unwrap_or("");
        }
    }
    result.push_str(rest);
    result
}

/// The error of a search index command as the dialog and the list show it: with what the server lacks, if it does.
#[must_use]
pub fn explained_search_error(error: &ServerError) -> String {
    let message = search_error_text(&error.message);
    if is_search_unreachable(error) {
        return format!("{}\n{message}", text::search::UNREACHABLE_HELP);
    }
    if is_search_unsupported(error) { format!("{}\n{message}", text::search::UNSUPPORTED_HELP) } else { message }
}

/// The type of an index of `$listSearchIndexes`: the server's when it says one, otherwise told from the definition.
#[must_use]
pub fn search_index_type(type_: Option<&Json>, definition: &Json) -> String {
    match type_.and_then(Json::as_str) {
        Some(type_) if !type_.is_empty() => type_.to_owned(),
        _ => definition_type(definition).unwrap_or(SearchIndexType::Search).as_str().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    mod index_search_checks {
        use super::super::*;
        use crate::connection::testing::mongo_reply;
        use serde_json::json;

        fn error(message: &str, code: Option<Json>, code_name: Option<&str>) -> ServerError {
            ServerError { message: message.to_owned(), code, code_name: code_name.map(str::to_owned) }
        }

        #[test]
        fn gives_the_result_of_each_row_of_the_worked_examples() {
            assert_eq!(type_mismatch(SearchIndexType::Search, &json!({ "mappings": { "dynamic": true } })), None);
            assert_eq!(type_mismatch(SearchIndexType::VectorSearch, &json!({ "fields": [] })), None);
            assert_eq!(type_mismatch(SearchIndexType::Search, &json!({})), None);
            assert!(
                type_mismatch(SearchIndexType::Search, &json!({ "fields": [{ "type": "vector" }] }))
                    .is_some_and(|text| text.starts_with("A search index is defined by its mappings, "))
            );
            assert!(
                type_mismatch(SearchIndexType::VectorSearch, &json!({ "mappings": { "dynamic": true } }))
                    .is_some_and(|text| text.starts_with("A vector search index is defined by a fields list, "))
            );
            assert_eq!(default_search_name(SearchIndexType::Search), "default");
            assert_eq!(default_search_name(SearchIndexType::VectorSearch), "vector_index");
            assert_eq!(
                explained_search_error(&error("no search here", Some(json!(31082)), None)),
                format!("{}\nno search here", text::search::UNSUPPORTED_HELP)
            );
            assert_eq!(
                explained_search_error(&error("Error connecting to mongot at localhost:27028", Some(json!(508)), None)),
                format!("{}\nError connecting to mongot at localhost:27028", text::search::UNREACHABLE_HELP)
            );
            assert_eq!(
                search_error_text("\"userCommand.indexes[0].mappings.fields.title.type\" must be one of [string]"),
                "\"mappings.fields.title.type\" must be one of [string]"
            );
            let recorded =
                mongo_reply(include_str!("../../../../test/fixtures/replies/mongodb-8.2-index-list-search-error.json"));
            let message = recorded["message"].as_str().unwrap_or("");
            assert!(is_search_unsupported(&error(message, None, None)));
        }

        #[test]
        fn never_reports_a_mongot_that_does_not_answer_as_a_server_without_search() {
            let errors = [
                error("Error connecting to Search Index Management service: mongot", Some(json!(508)), None),
                error("failed", None, Some("SearchIndexManagementHostUnreachable")),
                error("connectivity of gRPC channel to mongot failed", None, None),
            ];
            for error in &errors {
                assert!(is_search_unreachable(error));
                assert!(explained_search_error(error).starts_with(text::search::UNREACHABLE_HELP));
            }
        }

        #[test]
        fn shows_a_real_error_as_it_is() {
            for error in [
                error("E11000 duplicate key error collection: shop.orders", Some(json!(11000)), None),
                error("connection 3 to 127.0.0.1:27017 closed", None, None),
            ] {
                assert!(!is_search_unsupported(&error));
                assert!(!is_search_unreachable(&error));
                assert_eq!(explained_search_error(&error), error.message);
            }
        }
    }
}
