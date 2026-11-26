//! Ported from `src/features/index/search-summary.ts`
//! Feature: index.search-summary
//!
//! The lines the **Definition** column shows for a search index: what it maps, and with which analyzers; for a vector
//! search index, its vector fields and its filter fields.

use crate::index::text;
use crate::index::types::{JsonDocument, as_document, json_text_of};
use datardo_shared::js::{js_entries, js_number_text, json_text};
use datardo_shared::json::Json;

/// A mapping or a list of them, as a list.
#[must_use]
pub fn mappings_of(value: Option<&Json>) -> Vec<&Json> {
    match value {
        Some(Json::Array(items)) => items.iter().collect(),
        Some(value) => vec![value],
        None => Vec::new(),
    }
}

/// Whether a type of mapping is a document's.
#[must_use]
pub fn is_document_type(type_: Option<&Json>) -> bool {
    matches!(type_.and_then(Json::as_str), Some("document" | "embeddedDocuments"))
}

/// Whether a mapping is a document mapped through fields of its own.
#[must_use]
pub fn has_own_fields(mapping: &Json) -> bool {
    as_document(mapping).is_some_and(document_has_own_fields)
}

/// [`has_own_fields`] of a document.
#[must_use]
pub fn document_has_own_fields(mapping: &JsonDocument) -> bool {
    is_document_type(mapping.get("type"))
        && mapping.get("fields").and_then(as_document).is_some_and(|fields| !fields.is_empty())
}

/// The fields of the mappings of a search definition.
#[must_use]
pub fn mapped_fields(definition: &JsonDocument) -> Option<&Json> {
    definition.get("mappings").and_then(as_document).and_then(|mappings| mappings.get("fields"))
}

/// The types each mapped field is indexed as, by dotted path, in the order of the definition.
fn mapped_types(fields: Option<&Json>, prefix: &str, into: &mut Vec<(String, Vec<String>)>) {
    let Some(fields) = fields.and_then(as_document) else {
        return;
    };
    for (name, value) in js_entries(fields) {
        for mapping in mappings_of(Some(value)).into_iter().filter_map(as_document) {
            let type_ = mapping.get("type").and_then(Json::as_str).unwrap_or("document");
            if document_has_own_fields(mapping) {
                mapped_types(mapping.get("fields"), &format!("{prefix}{name}."), into);
            } else {
                let path = format!("{prefix}{name}");
                match into.iter_mut().find(|(each, _)| *each == path) {
                    Some((_, types)) => types.push(type_.to_owned()),
                    None => into.push((path, vec![type_.to_owned()])),
                }
            }
        }
    }
}

fn listed(items: &[String], most: usize) -> String {
    if items.len() > most {
        let shown = items.get(..most).unwrap_or(items);
        format!("{} +{}", shown.join(", "), items.len() - most)
    } else {
        items.join(", ")
    }
}

/// The vector fields and the filter fields of a vector search definition.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct VectorFields {
    /// The vector fields: `vector`, `autoEmbed`, `text`.
    pub vectors: Vec<JsonDocument>,
    /// The paths of the filter fields.
    pub filters: Vec<String>,
}

/// The vector fields (`vector`, `autoEmbed`, `text`) and the paths of the filter fields of a definition.
#[must_use]
pub fn vector_fields(definition: &JsonDocument) -> VectorFields {
    let fields: Vec<&JsonDocument> =
        mappings_of(definition.get("fields")).into_iter().filter_map(as_document).collect();
    VectorFields {
        vectors: fields
            .iter()
            .filter(|field| matches!(json_text_of(field.get("type")).as_str(), "vector" | "autoEmbed" | "text"))
            .map(|field| (*field).clone())
            .collect(),
        filters: fields
            .iter()
            .filter(|field| field.get("type").and_then(Json::as_str) == Some("filter"))
            .filter_map(|field| field.get("path").and_then(Json::as_str).map(str::to_owned))
            .collect(),
    }
}

fn vector_line(vector: &JsonDocument) -> String {
    let mut parts = vec![vector.get("path").and_then(Json::as_str).unwrap_or("?").to_owned()];
    if let Some(dimensions) = vector.get("numDimensions") {
        let count = match dimensions {
            Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
            other => json_text(other),
        };
        parts.push(text::summary::dimensions(&count));
    }
    if let Some(similarity) = vector.get("similarity").and_then(Json::as_str) {
        parts.push(similarity.to_owned());
    }
    if let Some(quantization) = vector.get("quantization").and_then(Json::as_str)
        && quantization != "none"
    {
        parts.push(text::summary::quantization(quantization));
    }
    if vector.get("type").and_then(Json::as_str) != Some("vector") {
        parts.push(json_text_of(vector.get("type")));
    }
    if let Some(model) = vector.get("model").and_then(Json::as_str) {
        parts.push(model.to_owned());
    }
    parts.join(" · ")
}

fn vector_summary(definition: &JsonDocument) -> Vec<String> {
    let VectorFields { vectors, filters } = vector_fields(definition);
    let mut lines: Vec<String> = if vectors.is_empty() {
        vec![text::summary::NO_VECTOR.to_owned()]
    } else {
        vectors.iter().map(vector_line).collect()
    };
    if !filters.is_empty() {
        lines.push(text::summary::filter(&listed(&filters, 4)));
    }
    lines
}

fn non_empty_array(value: Option<&Json>) -> Option<usize> {
    value.and_then(Json::as_array).map(Vec::len).filter(|length| *length > 0)
}

fn extras_line(definition: &JsonDocument) -> Option<String> {
    let analyzer = definition.get("analyzer");
    let mut extras = Vec::new();
    if let Some(analyzer) = analyzer.and_then(Json::as_str) {
        extras.push(text::summary::analyzer(analyzer));
    }
    if let Some(search_analyzer) = definition.get("searchAnalyzer").and_then(Json::as_str)
        && analyzer.and_then(Json::as_str) != Some(search_analyzer)
    {
        extras.push(text::summary::search_analyzer(search_analyzer));
    }
    if let Some(count) = non_empty_array(definition.get("analyzers")) {
        extras.push(text::summary::custom_analyzers(count as f64));
    }
    if non_empty_array(definition.get("synonyms")).is_some() {
        extras.push(text::summary::SYNONYMS.to_owned());
    }
    if definition.get("storedSource").is_some_and(|stored| stored != &Json::Bool(false)) {
        extras.push(text::summary::STORED_SOURCE.to_owned());
    }
    (!extras.is_empty()).then(|| extras.join(" · "))
}

fn mapping_summary(definition: &JsonDocument) -> Vec<String> {
    let empty = JsonDocument::new();
    let mappings = definition.get("mappings").and_then(as_document).unwrap_or(&empty);
    let mut types = Vec::new();
    mapped_types(mappings.get("fields"), "", &mut types);
    let fields: Vec<String> = types
        .iter()
        .map(|(path, each)| {
            let mut unique: Vec<&str> = Vec::new();
            for type_ in each {
                if !unique.contains(&type_.as_str()) {
                    unique.push(type_);
                }
            }
            format!("{path} ({})", unique.join(", "))
        })
        .collect();
    let dynamic =
        mappings.get("dynamic").is_some_and(|dynamic| dynamic == &Json::Bool(true) || as_document(dynamic).is_some());
    let first = match (dynamic, fields.is_empty()) {
        (true, true) => text::summary::DYNAMIC.to_owned(),
        (true, false) => text::summary::dynamic_plus(&listed(&fields, 3)),
        (false, true) => text::summary::NO_FIELD.to_owned(),
        (false, false) => text::summary::fields(types.len() as f64, &listed(&fields, 4)),
    };
    match extras_line(definition) {
        Some(extras) => vec![first, extras],
        None => vec![first],
    }
}

/// Feature: index.search-summary — the lines of a search index's definition, for the list.
#[must_use]
pub fn search_summary(type_: &str, definition: &JsonDocument) -> Vec<String> {
    if type_ == "vectorSearch" { vector_summary(definition) } else { mapping_summary(definition) }
}

#[cfg(test)]
mod tests {
    mod index_search_summary {
        use super::super::*;
        use serde_json::json;

        fn document(value: Json) -> JsonDocument {
            value.as_object().cloned().unwrap_or_default()
        }

        fn vector() -> Json {
            json!({ "type": "vector", "path": "embedding", "numDimensions": 1536, "similarity": "cosine" })
        }

        #[test]
        fn gives_the_lines_of_each_definition_of_the_examples() {
            let six: JsonDocument = ["a", "b", "c", "d", "e", "f"]
                .iter()
                .map(|name| ((*name).to_owned(), json!({ "type": "string" })))
                .collect();
            let mut scalar = vector();
            scalar["quantization"] = json!("scalar");
            let rows: Vec<(&str, Json, Vec<&str>)> = vec![
                ("search", json!({ "mappings": { "dynamic": true } }), vec!["dynamic mapping: every field"]),
                (
                    "search",
                    json!({ "mappings": { "dynamic": false, "fields": { "title": { "type": "string" }, "year": { "type": "number" } } } }),
                    vec!["2 fields: title (string), year (number)"],
                ),
                (
                    "search",
                    json!({
                        "analyzer": "lucene.english",
                        "mappings": { "dynamic": true, "fields": { "title": [{ "type": "string" }, { "type": "autocomplete" }] } },
                    }),
                    vec!["dynamic mapping, plus title (string, autocomplete)", "analyzer lucene.english"],
                ),
                (
                    "search",
                    json!({ "mappings": { "dynamic": false, "fields": Json::Object(six) } }),
                    vec!["6 fields: a (string), b (string), c (string), d (string) +2"],
                ),
                (
                    "search",
                    json!({ "mappings": { "fields": { "address": { "type": "document", "fields": { "city": { "type": "string" } } } } } }),
                    vec!["1 field: address.city (string)"],
                ),
                ("search", json!({ "mappings": { "dynamic": false } }), vec!["no field mapped"]),
                (
                    "vectorSearch",
                    json!({ "fields": [vector(), { "type": "filter", "path": "genre" }] }),
                    vec!["embedding · 1536 dims · cosine", "filter: genre"],
                ),
                (
                    "vectorSearch",
                    json!({ "fields": [scalar] }),
                    vec!["embedding · 1536 dims · cosine · scalar quantization"],
                ),
                (
                    "vectorSearch",
                    json!({ "fields": [{ "type": "filter", "path": "genre" }] }),
                    vec!["no vector field", "filter: genre"],
                ),
            ];
            for (type_, definition, lines) in rows {
                assert_eq!(search_summary(type_, &document(definition)), lines);
            }
        }

        #[test]
        fn joins_the_lines_with_in_the_definition_column() {
            use crate::index::show::{IndexSectionState, Tone, status_badges, view};
            let state: IndexSectionState = serde_json::from_value(json!({
                "collection": "movies",
                "readOnly": false,
                "now": 0,
                "shown": true,
                "loading": false,
                "changing": false,
                "searchIndexes": {
                    "kind": "indexes",
                    "indexes": [{
                        "name": "titles",
                        "type": "vectorSearch",
                        "status": "READY",
                        "queryable": true,
                        "definition": { "fields": [vector(), { "type": "filter", "path": "genre" }] },
                    }],
                },
            }))
            .unwrap();
            assert_eq!(
                view(&state).unwrap().search.rows[0].definition,
                "embedding · 1536 dims · cosine · filter: genre"
            );
            let ready: crate::index::types::SearchIndexInfo =
                serde_json::from_value(json!({ "name": "x", "type": "search", "status": "READY", "definition": {} }))
                    .unwrap();
            assert_eq!(status_badges(&ready)[0].tone, Tone::Good);
        }
    }
}
