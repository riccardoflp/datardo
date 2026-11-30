//! Ported from Mongoster 0.11.0's `src/queries.ts › toCollation`, `toHint`, `findOptions`
//! Feature: query.find-options
//!
//! The collation and the hint of a find, from the texts of **Collation** and **Hint**: the collation a document with a
//! `locale`, the hint the name of an index (`status_1`, also written `"status_1"`) or its keys (`{ status: 1 }`). An
//! empty text is none, and an empty one is left out everywhere, so that what was kept before them reads the same.
//! They go with the find (`query.run`), its count (`query.count`), the explain of a find (`explain.run`), the code
//! (`codegen.source`) and the export of the query (`transfer.export`).

use super::mongosh::ejson::{JsonObject, subdocument};
use super::parse::{id_of_time, parsed_value};
use super::text;
use super::types::QueryField;
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use serde::Serialize;

/// The index a find must use: its name, or its keys.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(untagged)]
pub enum Hint {
    /// The name of the index: `status_1`.
    Name(String),
    /// The keys of the index: `{ status: 1 }`, canonical Extended JSON.
    Keys(JsonObject),
}

impl Hint {
    /// The hint as it is sent: a string, or the document of the keys.
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::Name(name) => Json::from(name.as_str()),
            Self::Keys(keys) => Json::Object(keys.clone()),
        }
    }
}

/// The collation and the hint of a find; each absent when its text is empty.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct FindOptions {
    /// The collation, canonical Extended JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collation: Option<JsonObject>,
    /// The hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<Hint>,
}

/// Why a text of the row is refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FaultKind {
    /// Not valid mongosh, or not an object where one is needed: refused as the other fields are (`/syntax`).
    Syntax,
    /// A collation without a `locale` that is a string (`/collation`).
    Collation,
    /// A hint in quotes that is not a name (`/hint`).
    Hint,
}

/// A field of the row at fault, and its message.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OptionFault {
    /// The field outlined: **Collation** or **Hint**.
    pub field: QueryField,
    /// Why.
    pub kind: FaultKind,
    /// The message.
    pub message: &'static str,
}

/// The value of a text in mongosh syntax; the time and the ids it could make are of no use to a collation or a hint.
fn value_of(written: &str) -> Option<Json> {
    parsed_value(written, 0.0, &|| id_of_time(0.0)).ok()
}

fn syntax(field: QueryField) -> OptionFault {
    OptionFault { field, kind: FaultKind::Syntax, message: text::run::SYNTAX }
}

fn collation_of(written: &str) -> Result<Option<JsonObject>, OptionFault> {
    if js_trim(written).is_empty() {
        return Ok(None);
    }
    let Some(collation) = value_of(written).as_ref().and_then(|value| subdocument(Some(value)).cloned()) else {
        return Err(syntax(QueryField::Collation));
    };
    if !collation.get("locale").is_some_and(Json::is_string) {
        return Err(OptionFault {
            field: QueryField::Collation,
            kind: FaultKind::Collation,
            message: text::find_options::NEEDS_LOCALE,
        });
    }
    Ok(Some(collation))
}

fn hint_of(written: &str) -> Result<Option<Hint>, OptionFault> {
    let trimmed = js_trim(written);
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.starts_with('{') {
        return match value_of(trimmed).as_ref().and_then(|value| subdocument(Some(value)).cloned()) {
            Some(keys) => Ok(Some(Hint::Keys(keys))),
            None => Err(syntax(QueryField::Hint)),
        };
    }
    if !trimmed.starts_with(['"', '\'', '`']) {
        return Ok(Some(Hint::Name(trimmed.to_owned())));
    }
    match value_of(trimmed) {
        None => Err(syntax(QueryField::Hint)),
        Some(Json::String(name)) if !name.is_empty() => Ok(Some(Hint::Name(name))),
        Some(_) => {
            Err(OptionFault { field: QueryField::Hint, kind: FaultKind::Hint, message: text::find_options::HINT })
        }
    }
}

/// Feature: query.find-options
///
/// The collation and the hint of the texts of **Collation** and **Hint**, each left out when its text is empty.
///
/// # Errors
/// The fields at fault, **Collation** before **Hint**, each with its message: a text that is not valid mongosh or
/// not an object where one is needed, a collation without a `locale`, a hint in quotes that is not a name.
pub fn find_options(collation: &str, hint: &str) -> Result<FindOptions, Vec<OptionFault>> {
    let collation = collation_of(collation);
    let hint = hint_of(hint);
    match (collation, hint) {
        (Ok(collation), Ok(hint)) => Ok(FindOptions { collation, hint }),
        (collation, hint) => Err([collation.err(), hint.err()].into_iter().flatten().collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn options(collation: &str, hint: &str) -> Json {
        match find_options(collation, hint) {
            Ok(options) => datardo_shared::json::to_json(&options),
            Err(faults) => Json::Array(
                faults.iter().map(|fault| json!({ "field": fault.field.as_str(), "message": fault.message })).collect(),
            ),
        }
    }

    mod query_find_options {
        use super::*;

        #[test]
        fn gives_neither_for_two_empty_texts() {
            assert_eq!(options("", "  "), json!({}));
        }

        #[test]
        fn gives_the_collation_of_a_document_with_a_locale() {
            assert_eq!(
                options("{ locale: \"it\", strength: 1 }", ""),
                json!({ "collation": { "locale": "it", "strength": { "$numberInt": "1" } } })
            );
        }

        #[test]
        fn gives_the_hint_of_a_name_as_it_is_and_of_a_name_in_quotes() {
            assert_eq!(options("", "status_1"), json!({ "hint": "status_1" }));
            assert_eq!(options("", " \"by status\" "), json!({ "hint": "by status" }));
            assert_eq!(options("", "'by_city'"), json!({ "hint": "by_city" }));
        }

        #[test]
        fn gives_the_hint_of_the_keys_of_an_index() {
            assert_eq!(options("", "{ status: 1 }"), json!({ "hint": { "status": { "$numberInt": "1" } } }));
        }

        #[test]
        fn refuses_a_collation_without_a_locale_on_collation() {
            assert_eq!(
                options("{ strength: 2 }", ""),
                json!([{ "field": "collation", "message": "Collation needs a locale, e.g. { locale: \"en\", strength: 2 }" }])
            );
            assert_eq!(
                find_options("{ locale: 1 }", "").err().map(|faults| faults[0].kind),
                Some(FaultKind::Collation)
            );
        }

        #[test]
        fn refuses_an_empty_name_in_quotes_on_hint() {
            assert_eq!(
                options("", "\"\""),
                json!([{ "field": "hint", "message": "Hint must be the name of an index or its keys, e.g. { status: 1 }" }])
            );
        }

        #[test]
        fn refuses_a_text_that_is_not_valid_mongosh_as_the_other_fields_are() {
            let syntax = "Invalid query syntax — check the highlighted field.";
            assert_eq!(options("{ locale: ", ""), json!([{ "field": "collation", "message": syntax }]));
            assert_eq!(options("", "{ status: "), json!([{ "field": "hint", "message": syntax }]));
            assert_eq!(options("[1]", ""), json!([{ "field": "collation", "message": syntax }]));
            assert_eq!(
                find_options("{ strength: 2 }", "{ a: ").err().map(|faults| faults.len()),
                Some(2),
                "both fields at fault are given"
            );
        }
    }
}
