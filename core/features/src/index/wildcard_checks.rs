//! Ported from `src/features/index/wildcard-checks.ts`
//! Feature: index.wildcard-checks
//!
//! Points out a wildcard written so that MongoDB would index something else than meant, or given options a wildcard
//! index cannot have. The checks only warn: the server decides, and what it accepts depends on its version.

use crate::index::change_plan::normalized;
use crate::index::text;
use crate::index::types::{IndexDefinition, JsonDocument};
use datardo_shared::js::js_keys;
use datardo_shared::json::Json;

/// Feature: index.wildcard-checks — a wildcard key: every field (`$**`) or every field below a path (`path.$**`).
#[must_use]
pub fn is_wildcard(field: &str) -> bool {
    let path = if field == "$**" { Some("") } else { field.strip_suffix(".$**") };
    path.is_some_and(|path| !path.contains('*') && !path.split('.').any(|part| part.starts_with('$')))
}

/// The keys with a `*` that are not a wildcard (`address.*`, `**`): an index on a field with that very name.
#[must_use]
pub fn misspelled_wildcards(keys: &JsonDocument) -> Vec<String> {
    js_keys(keys).into_iter().filter(|field| field.contains('*') && !is_wildcard(field)).cloned().collect()
}

fn misspelled_warning(field: &str) -> String {
    if field.split('.').any(|part| part.starts_with('$')) {
        text::wildcards::misplaced(field)
    } else {
        text::wildcards::misspelled(field)
    }
}

fn wildcard_options(options: &JsonDocument) -> Vec<&'static str> {
    let mut refused = Vec::new();
    if options.get("unique") == Some(&Json::Bool(true)) {
        refused.push("unique");
    }
    if options.get("sparse") == Some(&Json::Bool(true)) {
        refused.push("sparse");
    }
    if options.contains_key("expireAfterSeconds") {
        refused.push("TTL");
    }
    refused
}

fn is_direction(value: Option<&Json>) -> bool {
    value.and_then(Json::as_f64).is_some_and(|number| number == 1.0 || number == -1.0)
}

/// The warnings about the one wildcard that is not a text index on every field.
fn wildcard_field_warnings(wildcard: &str, definition: &IndexDefinition) -> Vec<String> {
    let IndexDefinition { keys, options } = definition;
    let mut warnings = Vec::new();
    if !is_direction(keys.get(wildcard)) {
        warnings.push(text::wildcards::direction(wildcard));
    }
    let refused = wildcard_options(options);
    if !refused.is_empty() {
        warnings.push(text::wildcards::refused(&refused));
    }
    let projection = options.contains_key("wildcardProjection");
    if projection && wildcard != "$**" {
        warnings.push(text::wildcards::projection_with_path(wildcard));
    }
    let other = js_keys(keys).into_iter().find(|field| !is_wildcard(field));
    if !projection
        && wildcard == "$**"
        && let Some(other) = other
    {
        warnings.push(text::wildcards::compound(other));
    }
    warnings
}

/// Feature: index.wildcard-checks — the warnings about the wildcards of a definition, in the order of the card.
#[must_use]
pub fn wildcard_warnings(definition: &IndexDefinition) -> Vec<String> {
    let normal = normalized(definition);
    let mut warnings: Vec<String> =
        misspelled_wildcards(&normal.keys).iter().map(|field| misspelled_warning(field)).collect();
    let wildcards: Vec<&String> = js_keys(&normal.keys).into_iter().filter(|field| is_wildcard(field)).collect();
    if wildcards.len() > 1 {
        warnings.push(text::wildcards::ONLY_ONE.to_owned());
    }
    // { "$**": "text" } is a text index on every string field, with the rules of text indexes.
    let wildcard =
        wildcards.iter().find(|field| normal.keys.get(field.as_str()).and_then(Json::as_str) != Some("text"));
    match wildcard {
        None => {
            if normal.options.contains_key("wildcardProjection") && wildcards.is_empty() {
                warnings.push(text::wildcards::PROJECTION_ALONE.to_owned());
            }
            warnings
        }
        Some(wildcard) => {
            warnings.extend(wildcard_field_warnings(wildcard, &normal));
            warnings
        }
    }
}

#[cfg(test)]
mod tests {
    mod index_wildcard_checks {
        use super::super::*;
        use crate::index::dialog::{DefinitionRead, dialog_warnings};
        use serde_json::json;

        fn document(value: Json) -> JsonDocument {
            value.as_object().cloned().unwrap_or_default()
        }

        fn warnings(keys: Json, options: Json) -> Vec<String> {
            wildcard_warnings(&IndexDefinition { keys: document(keys), options: document(options) })
        }

        #[test]
        fn gives_the_warnings_of_the_worked_examples() {
            assert_eq!(
                warnings(json!({ "address.*": 1 }), json!({})),
                vec![
                    "address.* isn't a wildcard: MongoDB would index a field with that very name. Write $** for every field, or path.$** for every field below a path."
                ]
            );
            assert!(
                warnings(json!({ "**": 1 }), json!({}))[0]
                    .starts_with("** isn't a wildcard: MongoDB would index a field with that very name.")
            );
            assert_eq!(
                warnings(json!({ "a.$**.b": 1 }), json!({})),
                vec![
                    "a.$**.b isn't a wildcard: write $** for every field or path.$** for every field below a path, with nothing after it."
                ]
            );
            assert_eq!(
                warnings(json!({ "$**": 1, "a.$**": 1 }), json!({})),
                vec!["An index can have only one wildcard field."]
            );
            assert_eq!(
                warnings(json!({ "$**": "hashed" }), json!({})),
                vec!["$**: a wildcard field is ascending or descending (1 or -1)."]
            );
            assert_eq!(
                warnings(json!({ "$**": 1 }), json!({ "unique": true, "expireAfterSeconds": 5 })),
                vec!["A wildcard index can't be unique or TTL."]
            );
            assert_eq!(
                warnings(json!({ "$**": 1 }), json!({ "sparse": true })),
                vec!["A wildcard index can't be sparse."]
            );
            assert_eq!(
                warnings(json!({ "a.$**": 1 }), json!({ "wildcardProjection": { "b": 1 } })),
                vec!["wildcardProjection only goes with $**: a.$** already says which fields are indexed."]
            );
            assert_eq!(
                warnings(json!({ "a": 1 }), json!({ "wildcardProjection": { "b": 1 } })),
                vec!["wildcardProjection is only for wildcard indexes."]
            );
            assert_eq!(
                warnings(json!({ "$**": 1, "status": 1 }), json!({})),
                vec![
                    "A compound index with $** needs a wildcardProjection that leaves out its other fields, e.g. wildcardProjection: { status: 0 }."
                ]
            );
            assert!(
                warnings(json!({ "$**": 1, "status": 1 }), json!({ "wildcardProjection": { "status": 0 } })).is_empty()
            );
            for keys in [json!({ "$**": 1 }), json!({ "a.$**": -1 }), json!({ "$**": "text" }), json!({ "a": 1 })] {
                assert!(warnings(keys, json!({})).is_empty());
            }
            assert!(is_wildcard("a.$**"));
            assert!(!is_wildcard("a.*"));
        }

        #[test]
        fn only_warns_a_definition_with_warnings_is_still_a_definition_the_dialog_sends() {
            let read = DefinitionRead::Definition {
                definition: IndexDefinition { keys: document(json!({ "address.*": 1 })), options: JsonDocument::new() },
            };
            assert_eq!(dialog_warnings(&read).len(), 1);
        }

        #[test]
        fn gives_no_warning_for_unique_false_on_a_wildcard_the_definition_being_normalized_first() {
            assert!(warnings(json!({ "$**": 1 }), json!({ "unique": false })).is_empty());
        }
    }
}
