//! Ported from `src/features/structure/model/index-change.ts`
//! The rule of the Indexes area that says what changing one index into another takes: nothing, a `collMod` of the
//! index in place (only `hidden` and a TTL that both have), or dropping it and building it again. Ported from
//! Mongoster's `src/shared/indexes.ts › planIndexChange`, `normalizeSpec`, `defaultIndexName`; it belongs to the
//! Indexes area (M22), which is written beside this one, and is to be replaced by its rule once both are merged.

use super::values::{document_of, number_value, ordered_text, stable_text};
use crate::query::mongosh::ejson::js_entries;
use crate::structure::types::IndexDefinition;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};

/// What a change of an index takes.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum IndexChange {
    /// Nothing.
    None,
    /// A `collMod` of the existing index: nothing is built again.
    Modify {
        /// Whether the index is hidden, when that changes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hidden: Option<bool>,
        /// The TTL, when it changes (`null` when the next index has none).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expire_after_seconds: Option<Json>,
    },
    /// MongoDB cannot change the rest: the index is dropped and built again. `changed` lists what differs.
    Recreate {
        /// What differs.
        changed: Vec<String>,
    },
}

/// The options `collMod` changes on an existing index, without building it again.
const IN_PLACE: [&str; 2] = ["hidden", "expireAfterSeconds"];

/// The options that are flags, left out when false.
const FLAGS: [&str; 3] = ["unique", "sparse", "hidden"];

/// What an index's options hold that never counts: the index version, its namespace, how it was built.
const IGNORED: [&str; 3] = ["v", "ns", "background"];

/// The text of a key's value in a generated name: `1`, `-1`, `text`, `2dsphere`.
fn key_value_text(value: Option<&Json>) -> String {
    match number_value(value) {
        Some(number) => js_number_text(number),
        None => match value {
            Some(Json::String(text)) => text.clone(),
            _ => ordered_text(value),
        },
    }
}

/// The name MongoDB gives an index created without one: `status_1`, `a_1_b_-1`.
#[must_use]
pub fn default_index_name(keys: &JsonObject) -> String {
    js_entries(keys)
        .into_iter()
        .map(|(field, value)| format!("{field}_{}", key_value_text(Some(value))))
        .collect::<Vec<_>>()
        .join("_")
}

fn text_weights(keys: &JsonObject, weights: &JsonObject) -> Option<JsonObject> {
    let kept: JsonObject = js_entries(weights)
        .into_iter()
        .filter(|(field, weight)| {
            number_value(Some(weight)) != Some(1.0) || keys.get(field.as_str()) != Some(&Json::from("text"))
        })
        .map(|(field, weight)| (field.clone(), weight.clone()))
        .collect();
    if kept.is_empty() { None } else { Some(kept) }
}

/// The options without what does not count: `v`, `ns`, `background`, false flags, the generated name, text weights
/// of 1.
#[must_use]
pub fn normalized_options(keys: &JsonObject, options: &JsonObject) -> JsonObject {
    let mut kept = JsonObject::new();
    let generated = default_index_name(keys);
    for (key, value) in js_entries(options) {
        let is_default = value.is_null()
            || IGNORED.contains(&key.as_str())
            || (FLAGS.contains(&key.as_str()) && *value == Json::Bool(false))
            || (key == "name" && value.as_str() == Some(generated.as_str()));
        if is_default {
            continue;
        }
        if key == "weights"
            && let Some(weights) = document_of(Some(value))
        {
            if let Some(weights) = text_weights(keys, weights) {
                kept.insert(key.clone(), Json::Object(weights));
            }
            continue;
        }
        kept.insert(key.clone(), value.clone());
    }
    kept
}

/// The options of an index with its name, as `createIndex` takes them (a generated name left out).
#[must_use]
pub fn create_options(index: &IndexDefinition) -> JsonObject {
    let mut options = index.options.clone();
    options.insert("name".to_owned(), Json::from(index.name.clone()));
    normalized_options(&index.keys, &options)
}

fn changed_options(current: &IndexDefinition, next: &IndexDefinition) -> Vec<String> {
    let left = normalized_options(&current.keys, &current.options);
    let right = normalized_options(&next.keys, &next.options);
    let mut names: Vec<&String> = Vec::new();
    for name in left.keys().chain(right.keys()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
        .into_iter()
        .filter(|name| *name != "name" && stable_text(left.get(*name)) != stable_text(right.get(*name)))
        .cloned()
        .collect()
}

/// What turning the index `current` into `next` takes.
#[must_use]
pub fn plan_index_change(current: &IndexDefinition, next: &IndexDefinition) -> IndexChange {
    let mut changed: Vec<String> = Vec::new();
    // The order of the keys is part of the index.
    if ordered_text(Some(&Json::Object(current.keys.clone()))) != ordered_text(Some(&Json::Object(next.keys.clone()))) {
        changed.push("keys".to_owned());
    }
    if current.name != next.name {
        changed.push("name".to_owned());
    }
    changed.extend(changed_options(current, next));
    if changed.is_empty() {
        return IndexChange::None;
    }
    // A TTL can be changed in place, but not added to an index or removed from it.
    let both_ttl = number_value(current.options.get("expireAfterSeconds")).is_some()
        && number_value(next.options.get("expireAfterSeconds")).is_some();
    let has = |name: &str| changed.iter().any(|each| each == name);
    if changed.iter().all(|name| IN_PLACE.contains(&name.as_str())) && (both_ttl || !has("expireAfterSeconds")) {
        return IndexChange::Modify {
            hidden: has("hidden").then(|| next.options.get("hidden") == Some(&Json::Bool(true))),
            expire_after_seconds: has("expireAfterSeconds")
                .then(|| next.options.get("expireAfterSeconds").cloned().unwrap_or(Json::Null)),
        };
    }
    IndexChange::Recreate { changed }
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;
    use crate::structure::testing::{assert_json, fixture};

    #[test]
    fn plans_index_changes_as_the_typescript_did() {
        for entry in fixture()["indexChanges"].as_array().into_iter().flatten() {
            let index = |key: &str| -> IndexDefinition {
                serde_json::from_value(entry[key].clone()).unwrap_or_else(|error| panic!("{key}: {error}"))
            };
            let (current, next) = (index("current"), index("next"));
            assert_json(&plan_index_change(&current, &next), &entry["change"], &current.name);
            assert_eq!(default_index_name(&next.keys), entry["name"]);
            assert_json(&create_options(&current), &entry["createOptions"], &current.name);
        }
    }
}
