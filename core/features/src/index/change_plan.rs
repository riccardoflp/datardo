//! Ported from `src/features/index/change-plan.ts`
//! Feature: index.change-plan
//!
//! Decides whether an index edited in the dialog is unchanged, changed in place with `collMod`, or dropped and built
//! again, and lists what changed. Definitions are relaxed values (`types.rs › relaxed_value`), as `createIndex` takes
//! them.

use crate::index::types::{IndexDefinition, JsonDocument, as_document};
use datardo_shared::js::{js_entries, js_keys, json_quoted, json_text, serialize_opt_js_number, utf16_cmp};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// What `getIndexes` reports that `createIndex` does not take back, or that says nothing.
const REPORTED_ONLY: [&str; 7] = ["v", "key", "name", "ns", "background", "textIndexVersion", "2dsphereIndexVersion"];

/// The flags whose `false` is the default.
const FLAGS: [&str; 3] = ["unique", "sparse", "hidden"];

/// The options `collMod` changes on an existing index, without building it again.
const IN_PLACE: [&str; 2] = ["hidden", "expireAfterSeconds"];

/// What changing an index takes.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum IndexChange {
    /// Nothing changes.
    None,
    /// `collMod` on the existing index: nothing is built again.
    Modify {
        /// Whether it is hidden, when that changes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hidden: Option<bool>,
        /// The new TTL, when it changes.
        #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
        expire_after_seconds: Option<f64>,
    },
    /// MongoDB cannot change the rest: the index is dropped and built again. `changed` lists what differs.
    Recreate {
        /// What differs.
        changed: Vec<String>,
    },
}

/// Feature: index.change-plan — the name MongoDB gives an index created without one: `a_1_b.c_-1`.
#[must_use]
pub fn generated_name(keys: &JsonDocument) -> String {
    js_entries(keys)
        .into_iter()
        .map(|(field, value)| match value {
            Json::String(text) => format!("{field}_{text}"),
            other => format!("{field}_{}", json_text(other)),
        })
        .collect::<Vec<_>>()
        .join("_")
}

/// The name of a definition: the one given, or the one MongoDB generates.
#[must_use]
pub fn index_name(definition: &IndexDefinition) -> String {
    match definition.options.get("name").and_then(Json::as_str) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => generated_name(&definition.keys),
    }
}

fn normalized_weights(weights: &JsonDocument, keys: &JsonDocument) -> Option<JsonDocument> {
    let kept: JsonDocument = js_entries(weights)
        .into_iter()
        .filter(|(field, weight)| {
            !(weight.as_f64() == Some(1.0) && keys.get(field.as_str()).and_then(Json::as_str) == Some("text"))
        })
        .map(|(field, weight)| (field.clone(), weight.clone()))
        .collect();
    (!kept.is_empty()).then_some(kept)
}

/// Feature: index.change-plan — a definition without what means the default: false flags, `background`, `null`
/// options, the name MongoDB would generate, and text weights of 1. Equal definitions then compare equal.
#[must_use]
pub fn normalized(definition: &IndexDefinition) -> IndexDefinition {
    let mut options = JsonDocument::new();
    for (key, value) in js_entries(&definition.options) {
        if value.is_null() || key == "background" || (FLAGS.contains(&key.as_str()) && value == &Json::Bool(false)) {
            continue;
        }
        if key == "name" && value.as_str() == Some(generated_name(&definition.keys).as_str()) {
            continue;
        }
        if key == "weights"
            && let Some(weights) = as_document(value)
        {
            if let Some(weights) = normalized_weights(weights, &definition.keys) {
                options.insert(key.clone(), Json::Object(weights));
            }
            continue;
        }
        options.insert(key.clone(), value.clone());
    }
    IndexDefinition { keys: definition.keys.clone(), options }
}

/// A text index's keys `{ _fts: "text", _ftsx: 1 }` put back as its fields, each `"text"`, in their place.
fn text_keys(key: &JsonDocument, weights: &JsonDocument) -> JsonDocument {
    let mut keys = JsonDocument::new();
    for (field, value) in js_entries(key) {
        if field == "_fts" {
            for weighted in js_keys(weights) {
                keys.insert(weighted.clone(), Json::from("text"));
            }
        } else if field != "_ftsx" {
            keys.insert(field.clone(), value.clone());
        }
    }
    keys
}

/// Feature: index.change-plan — the definition that would build an index again as `getIndexes` reports it: without
/// what is only reported, the text defaults and the collation's version, with a text index's fields in its keys.
#[must_use]
pub fn editable_definition(name: &str, key: &JsonDocument, reported: &JsonDocument) -> IndexDefinition {
    let mut options = JsonDocument::new();
    for (option, value) in js_entries(reported) {
        if !REPORTED_ONLY.contains(&option.as_str()) {
            options.insert(option.clone(), value.clone());
        }
    }
    let mut keys = key.clone();
    if key.contains_key("_fts") {
        let weights = options.get("weights").and_then(as_document).cloned().unwrap_or_default();
        keys = text_keys(key, &weights);
        if options.get("default_language").and_then(Json::as_str) == Some("english") {
            options.shift_remove("default_language");
        }
        if options.get("language_override").and_then(Json::as_str) == Some("language") {
            options.shift_remove("language_override");
        }
    }
    if let Some(collation) = options.get("collation").and_then(as_document) {
        let mut rest = collation.clone();
        rest.shift_remove("version");
        options.insert("collation".to_owned(), Json::Object(rest));
    }
    options.insert("name".to_owned(), Json::from(name));
    normalized(&IndexDefinition { keys, options })
}

/// JSON with the fields of objects sorted: the order of the options never makes two definitions differ.
#[must_use]
pub fn stable(value: &Json) -> String {
    match value {
        Json::Array(items) => format!("[{}]", items.iter().map(stable).collect::<Vec<_>>().join(",")),
        Json::Object(object) if as_document(value).is_some() => {
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort_by(|one, other| utf16_cmp(one, other));
            let fields: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{}:{}", json_quoted(key), stable(object.get(key).unwrap_or(&Json::Null))))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        other => json_text(other),
    }
}

/// What differs between two normalized definitions: `keys`, `name`, then the options by name.
fn changes(current: &IndexDefinition, next: &IndexDefinition) -> Vec<String> {
    let mut changed = Vec::new();
    if json_text(&Json::Object(current.keys.clone())) != json_text(&Json::Object(next.keys.clone())) {
        changed.push("keys".to_owned());
    }
    if index_name(current) != index_name(next) {
        changed.push("name".to_owned());
    }
    let mut options: Vec<&String> = js_keys(&current.options);
    for key in js_keys(&next.options) {
        if !options.contains(&key) {
            options.push(key);
        }
    }
    for option in options {
        let before = current.options.get(option).unwrap_or(&Json::Null);
        let after = next.options.get(option).unwrap_or(&Json::Null);
        if option != "name" && stable(before) != stable(after) {
            changed.push(option.clone());
        }
    }
    changed
}

/// Feature: index.change-plan — what turning the index `current` into `next` takes.
#[must_use]
pub fn index_change(current: &IndexDefinition, next: &IndexDefinition) -> IndexChange {
    let before = normalized(current);
    let after = normalized(next);
    let changed = changes(&before, &after);
    if changed.is_empty() {
        return IndexChange::None;
    }
    let ttl_after = after.options.get("expireAfterSeconds").and_then(Json::as_f64);
    let ttl_on_both = before.options.get("expireAfterSeconds").is_some_and(Json::is_number) && ttl_after.is_some();
    let has = |option: &str| changed.iter().any(|each| each == option);
    if changed.iter().all(|option| IN_PLACE.contains(&option.as_str())) && (ttl_on_both || !has("expireAfterSeconds")) {
        return IndexChange::Modify {
            hidden: has("hidden").then(|| after.options.get("hidden") == Some(&Json::Bool(true))),
            expire_after_seconds: if has("expireAfterSeconds") { ttl_after } else { None },
        };
    }
    IndexChange::Recreate { changed }
}

/// A unit of a TTL.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TtlUnit {
    /// Days.
    Days,
    /// Hours.
    Hours,
    /// Minutes.
    Minutes,
    /// Seconds.
    Seconds,
}

/// The units of a TTL, from the largest.
pub const TTL_UNITS: [TtlUnit; 4] = [TtlUnit::Days, TtlUnit::Hours, TtlUnit::Minutes, TtlUnit::Seconds];

impl TtlUnit {
    /// Its seconds.
    #[must_use]
    pub fn seconds(self) -> f64 {
        match self {
            Self::Days => 86_400.0,
            Self::Hours => 3600.0,
            Self::Minutes => 60.0,
            Self::Seconds => 1.0,
        }
    }

    /// Its name: `days`, `hours`, `minutes`, `seconds`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Days => "days",
            Self::Hours => "hours",
            Self::Minutes => "minutes",
            Self::Seconds => "seconds",
        }
    }

    /// The unit of this name, when it is one.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        TTL_UNITS.into_iter().find(|unit| unit.as_str() == name)
    }
}

/// A TTL as a count of a unit.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TtlParts {
    /// The count.
    pub value: f64,
    /// The unit.
    pub unit: TtlUnit,
}

/// Feature: index.change-plan — seconds as a count of the largest unit that divides them: 86,400 is 1 days.
#[must_use]
pub fn ttl_parts(seconds: f64) -> TtlParts {
    let unit = TTL_UNITS
        .into_iter()
        .find(|each| seconds != 0.0 && seconds % each.seconds() == 0.0)
        .unwrap_or(TtlUnit::Seconds);
    TtlParts { value: seconds / unit.seconds(), unit }
}

/// Feature: index.change-plan — a TTL read back: the count times the unit.
#[must_use]
pub fn ttl_seconds(value: f64, unit: TtlUnit) -> f64 {
    value * unit.seconds()
}

#[cfg(test)]
mod tests {
    mod index_change_plan {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::index::dialog::{DialogStart, Editing, dialog_note, open_dialog};
        use crate::index::testing::recorded_list;
        use serde_json::json;

        fn document(value: Json) -> JsonDocument {
            value.as_object().cloned().unwrap_or_default()
        }

        fn index(keys: Json, options: Json) -> IndexDefinition {
            IndexDefinition { keys: document(keys), options: document(options) }
        }

        #[test]
        fn gives_the_results_of_the_worked_examples() {
            let rows = [
                (
                    index(json!({ "a": 1 }), json!({ "collation": { "locale": "fr", "strength": 1 } })),
                    index(json!({ "a": 1 }), json!({ "collation": { "strength": 1, "locale": "fr" } })),
                    json!({ "kind": "none" }),
                ),
                (
                    index(json!({ "a": 1, "b": 1 }), json!({})),
                    index(json!({ "b": 1, "a": 1 }), json!({})),
                    json!({ "kind": "recreate", "changed": ["keys", "name"] }),
                ),
                (
                    index(json!({ "a": 1 }), json!({})),
                    index(json!({ "a": 1 }), json!({ "hidden": true })),
                    json!({ "kind": "modify", "hidden": true }),
                ),
                (
                    index(json!({ "a": 1 }), json!({ "hidden": true })),
                    index(json!({ "a": 1 }), json!({})),
                    json!({ "kind": "modify", "hidden": false }),
                ),
                (
                    index(json!({ "a": 1 }), json!({ "expireAfterSeconds": 60 })),
                    index(json!({ "a": 1 }), json!({ "expireAfterSeconds": 120, "hidden": true })),
                    json!({ "kind": "modify", "hidden": true, "expireAfterSeconds": 120 }),
                ),
                (
                    index(json!({ "a": 1 }), json!({})),
                    index(json!({ "a": 1 }), json!({ "expireAfterSeconds": 60 })),
                    json!({ "kind": "recreate", "changed": ["expireAfterSeconds"] }),
                ),
                (
                    index(json!({ "a": 1 }), json!({ "expireAfterSeconds": 60 })),
                    index(json!({ "a": 1 }), json!({})),
                    json!({ "kind": "recreate", "changed": ["expireAfterSeconds"] }),
                ),
                (
                    index(json!({ "a": 1 }), json!({})),
                    index(json!({ "a": 1 }), json!({ "unique": true, "hidden": true })),
                    json!({ "kind": "recreate", "changed": ["unique", "hidden"] }),
                ),
                (
                    index(json!({ "a": 1 }), json!({})),
                    index(json!({ "a": 1 }), json!({ "name": "renamed" })),
                    json!({ "kind": "recreate", "changed": ["name"] }),
                ),
                (
                    editable_definition(
                        "a_1",
                        &document(json!({ "a": 1 })),
                        &document(json!({ "v": 2, "expireAfterSeconds": 60 })),
                    ),
                    index(json!({ "a": 1 }), json!({ "expireAfterSeconds": 60, "unique": false })),
                    json!({ "kind": "none" }),
                ),
            ];
            for (current, next, result) in &rows {
                assert_json(&index_change(current, next), result);
            }
            assert_eq!(generated_name(&document(json!({ "a": 1, "b.c": -1 }))), "a_1_b.c_-1");
            assert_eq!(
                generated_name(&document(json!({ "loc": "2dsphere", "name": "text" }))),
                "loc_2dsphere_name_text"
            );
            let parts: Vec<Json> = [86_400.0, 7200.0, 90.0, 0.0]
                .into_iter()
                .map(ttl_parts)
                .map(|parts| json!({ "value": parts.value, "unit": parts.unit.as_str() }))
                .collect();
            assert_eq!(
                parts,
                vec![
                    json!({ "value": 1.0, "unit": "days" }),
                    json!({ "value": 2.0, "unit": "hours" }),
                    json!({ "value": 90.0, "unit": "seconds" }),
                    json!({ "value": 0.0, "unit": "seconds" }),
                ]
            );
            assert!((ttl_seconds(2.0, TtlUnit::Hours) - 7200.0).abs() < f64::EPSILON);
            let text = editable_definition(
                "cat_1_title_text_body_text",
                &document(json!({ "cat": 1, "_fts": "text", "_ftsx": 1 })),
                &document(json!({
                    "weights": { "title": 1, "body": 3 },
                    "default_language": "english",
                    "language_override": "language",
                    "textIndexVersion": 3,
                })),
            );
            assert_json(
                &text,
                &json!({ "keys": { "cat": 1, "title": "text", "body": "text" }, "options": { "weights": { "body": 3 } } }),
            );
        }

        #[test]
        fn finds_no_change_in_an_index_read_back_from_get_indexes_and_saved_unchanged_no_changes_yet() {
            let list = recorded_list();
            for each in &list.indexes {
                let definition = editable_definition(&each.name, &each.key, &each.options);
                assert_json(&index_change(&definition, &definition), &json!({ "kind": "none" }));
                let state = open_dialog(DialogStart {
                    collection: "orders".to_owned(),
                    definition: Some(definition.clone()),
                    editing: Some(Editing { name: each.name.clone(), definition: definition.clone() }),
                    list: Some(list.clone()),
                });
                assert_eq!(dialog_note(&state, &definition).as_deref(), Some("No changes yet."));
            }
        }

        #[test]
        fn never_minds_the_order_of_the_options_always_the_order_of_the_keys() {
            let options = json!({ "unique": true, "partialFilterExpression": { "a": 1, "b": 2 } });
            let reordered = json!({ "partialFilterExpression": { "b": 2, "a": 1 }, "unique": true });
            assert_json(
                &index_change(&index(json!({ "x": 1, "y": 1 }), options), &index(json!({ "x": 1, "y": 1 }), reordered)),
                &json!({ "kind": "none" }),
            );
            assert_eq!(stable(&json!({ "b": 1, "a": 2 })), stable(&json!({ "a": 2, "b": 1 })));
            assert!(matches!(
                index_change(
                    &index(json!({ "x": 1, "y": 1 }), json!({})),
                    &index(json!({ "y": 1, "x": 1 }), json!({ "name": "x_1_y_1" })),
                ),
                IndexChange::Recreate { .. }
            ));
        }
    }
}
