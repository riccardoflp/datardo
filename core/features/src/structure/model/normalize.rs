//! Ported from `src/features/structure/model/normalize.ts`
//! What the server reports, reduced to what `structure.steps` compares (`structure.read`, rule 1): the options of a
//! collection without their defaults, an index of `listIndexes` as `createIndex` would take it back, a search index of
//! `$listSearchIndexes` with its type. Ported from Mongoster's `src/shared/structure.ts › normalizeOptions`,
//! `indexShape`, `src/shared/indexes.ts › editableSpec` and `src/shared/searchIndexes.ts › searchIndexType`.

use super::index_change::normalized_options;
use super::values::{document_of, number_value, without};
use crate::query::mongosh::ejson::js_entries;
use crate::structure::types::{CollectionType, IndexDefinition, SearchIndexDefinition};
use datardo_shared::json::{Json, JsonObject};

/// The options of `listCollections` that make a collection behave otherwise.
const COLLECTION_OPTIONS: [&str; 11] = [
    "validator",
    "validationLevel",
    "validationAction",
    "capped",
    "size",
    "max",
    "timeseries",
    "expireAfterSeconds",
    "clusteredIndex",
    "collation",
    "changeStreamPreAndPostImages",
];

/// The options of a view.
const VIEW_OPTIONS: [&str; 3] = ["viewOn", "pipeline", "collation"];

/// What `listIndexes` reports and `createIndex` does not take back, or that says nothing.
const REPORTED_ONLY: [&str; 7] = ["v", "key", "name", "ns", "background", "textIndexVersion", "2dsphereIndexVersion"];

fn picked(raw: &JsonObject, names: &[&str]) -> JsonObject {
    let mut kept = JsonObject::new();
    for name in names {
        if let Some(value) = raw.get(*name).filter(|value| !value.is_null()) {
            kept.insert((*name).to_owned(), value.clone());
        }
    }
    kept
}

fn without_capped_defaults(options: &mut JsonObject) {
    if options.get("capped") != Some(&Json::Bool(true)) {
        options.shift_remove("capped");
        options.shift_remove("size");
        options.shift_remove("max");
    } else if number_value(options.get("max")).is_none_or(|max| max == 0.0 || max.is_nan()) {
        options.shift_remove("max");
    }
}

fn without_collection_defaults(options: &mut JsonObject) {
    if document_of(options.get("validator")).is_some_and(JsonObject::is_empty) {
        options.shift_remove("validator");
    }
    if options.get("validationLevel").and_then(Json::as_str) == Some("strict") {
        options.shift_remove("validationLevel");
    }
    if options.get("validationAction").and_then(Json::as_str) == Some("error") {
        options.shift_remove("validationAction");
    }
    without_capped_defaults(options);
    if document_of(options.get("changeStreamPreAndPostImages"))
        .is_some_and(|images| images.get("enabled") != Some(&Json::Bool(true)))
    {
        options.shift_remove("changeStreamPreAndPostImages");
    }
    if let Some(clustered) = document_of(options.get("clusteredIndex")) {
        let kept = without(clustered, &["v"]);
        let kept =
            if kept.get("name").and_then(Json::as_str) == Some("_id_") { without(&kept, &["name"]) } else { kept };
        options.insert("clusteredIndex".to_owned(), Json::Object(kept));
    }
    // The bucketing a granularity implies is reported by some versions only.
    if let Some(series) = document_of(options.get("timeseries"))
        && series.get("granularity").is_some_and(Json::is_string)
    {
        let kept = without(series, &["bucketMaxSpanSeconds", "bucketRoundingSeconds"]);
        options.insert("timeseries".to_owned(), Json::Object(kept));
    }
}

/// The options as compared: those that matter, without what means the default and the collation's `version`.
#[must_use]
pub fn normalized_collection_options(r#type: CollectionType, raw: &JsonObject) -> JsonObject {
    let view = r#type == CollectionType::View;
    let mut options = picked(raw, if view { &VIEW_OPTIONS } else { &COLLECTION_OPTIONS });
    if view {
        if !options.get("pipeline").is_some_and(Json::is_array) {
            options.insert("pipeline".to_owned(), Json::Array(Vec::new()));
        }
    } else {
        without_collection_defaults(&mut options);
    }
    if let Some(collation) = document_of(options.get("collation")) {
        let kept = without(collation, &["version"]);
        options.insert("collation".to_owned(), Json::Object(kept));
    }
    options
}

/// The keys of a text index with its fields back: `{ _fts: "text", _ftsx: 1 }` and the weights give the fields.
fn text_keys(key: &JsonObject, weights: &JsonObject) -> JsonObject {
    let mut keys = JsonObject::new();
    for (field, value) in js_entries(key) {
        if field == "_fts" {
            for (name, _) in js_entries(weights) {
                keys.insert(name.clone(), Json::from("text"));
            }
        } else if field != "_ftsx" {
            keys.insert(field.clone(), value.clone());
        }
    }
    keys
}

fn reported_options(raw: &JsonObject) -> JsonObject {
    let mut options = without(raw, &REPORTED_ONLY);
    if let Some(collation) = document_of(options.get("collation")) {
        let kept = without(collation, &["version"]);
        options.insert("collation".to_owned(), Json::Object(kept));
    }
    options
}

/// An index of `listIndexes` as compared; `None` for `_id_`, which every collection has.
#[must_use]
pub fn index_definition(raw: &JsonObject) -> Option<IndexDefinition> {
    let name = raw.get("name").and_then(Json::as_str).filter(|name| *name != "_id_")?;
    let key = document_of(raw.get("key"))?;
    let mut options = reported_options(raw);
    let mut keys = key.clone();
    if key.contains_key("_fts") {
        let weights = document_of(options.get("weights")).cloned().unwrap_or_default();
        keys = text_keys(key, &weights);
        if options.get("default_language").and_then(Json::as_str) == Some("english") {
            options.shift_remove("default_language");
        }
        if options.get("language_override").and_then(Json::as_str) == Some("language") {
            options.shift_remove("language_override");
        }
    }
    let options = without(&normalized_options(&keys, &options), &["name"]);
    Some(IndexDefinition { name: name.to_owned(), keys, options })
}

/// The type of a search index: what Atlas says, or by the definition's shape (`fields` for a vector index).
fn search_type(raw: &JsonObject, definition: &JsonObject) -> String {
    if let Some(r#type) = raw.get("type").and_then(Json::as_str).filter(|r#type| !r#type.is_empty()) {
        return r#type.to_owned();
    }
    let vector =
        definition.get("fields").is_some_and(Json::is_array) && document_of(definition.get("mappings")).is_none();
    if vector { "vectorSearch" } else { "search" }.to_owned()
}

/// A search index of `$listSearchIndexes` as compared; `None` for an entry without a name.
#[must_use]
pub fn search_index_definition(raw: &JsonObject) -> Option<SearchIndexDefinition> {
    let name = raw.get("name").and_then(Json::as_str)?;
    let definition = document_of(raw.get("latestDefinition")).cloned().unwrap_or_default();
    Some(SearchIndexDefinition { name: name.to_owned(), r#type: search_type(raw, &definition), definition })
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;
    use crate::structure::testing::{assert_json, fixture};

    fn entries(key: &str) -> Vec<Json> {
        fixture()[key].as_array().cloned().unwrap_or_default()
    }

    fn raw(entry: &Json) -> JsonObject {
        entry["raw"].as_object().cloned().unwrap_or_else(|| panic!("raw is an object"))
    }

    #[test]
    fn normalizes_collection_options_as_the_typescript_did() {
        for entry in entries("options") {
            let r#type: CollectionType = serde_json::from_value(entry["type"].clone()).unwrap_or(CollectionType::View);
            assert_json(&normalized_collection_options(r#type, &raw(&entry)), &entry["normalized"], "options");
        }
    }

    #[test]
    fn reads_indexes_and_search_indexes_as_the_typescript_did() {
        for entry in entries("indexes") {
            assert_json(&index_definition(&raw(&entry)), &entry["definition"], "index");
        }
        for entry in entries("searchIndexes") {
            assert_json(&search_index_definition(&raw(&entry)), &entry["definition"], "search index");
        }
    }
}
