//! Ported from `src/features/index/search-form.ts`
//! Feature: index.search-form
//!
//! How the buttons and boxes of the search index dialog write the definition, and how the form reads it back. The
//! definition given is never changed: every result is a new one.

use crate::index::search_summary::{is_document_type, mapped_fields, mappings_of, vector_fields};
use crate::index::types::{JsonDocument, SampledField, as_document};
use datardo_shared::js::{js_entries, serialize_opt_js_number, string_of};
use datardo_shared::json::{Json, js_number};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The value as a list: an array's items, nothing for no value, or the value alone.
fn list_of(value: Option<&Json>) -> Vec<&Json> {
    mappings_of(value)
}

/// The value as a list of values that can be changed: an array's items, or the value alone.
fn list_of_mut(value: &mut Json) -> Vec<&mut Json> {
    match value {
        Json::Array(items) => items.iter_mut().collect(),
        other => vec![other],
    }
}

/// Feature: index.search-form — **Dynamic mapping**: `{ mappings: { dynamic: true } }`.
#[must_use]
pub fn dynamic_definition() -> JsonDocument {
    let mut definition = JsonDocument::new();
    definition.insert("mappings".to_owned(), json!({ "dynamic": true }));
    definition
}

/// Feature: index.search-form — the search types the sampled BSON types map to; empty when none can be indexed.
#[must_use]
pub fn search_field_types(field: Option<&SampledField>) -> Vec<String> {
    let mut types: Vec<String> = Vec::new();
    for type_ in field.map(|field| field.types.as_slice()).unwrap_or_default() {
        let search = match type_.as_str() {
            "string" => "string",
            "int" | "long" | "double" | "decimal" => "number",
            "date" => "date",
            "objectId" => "objectId",
            "bool" => "boolean",
            "object" => "document",
            _ => continue,
        };
        if !types.iter().any(|each| each == search) {
            types.push(search.to_owned());
        }
    }
    types
}

fn mapping_for(field: Option<&SampledField>) -> Json {
    let mut types: Vec<Json> = search_field_types(field)
        .into_iter()
        .map(
            |type_| {
                if type_ == "document" { json!({ "type": type_, "dynamic": true }) } else { json!({ "type": type_ }) }
            },
        )
        .collect();
    match types.len() {
        0 => json!({ "type": "string" }),
        1 => types.remove(0),
        _ => Json::Array(types),
    }
}

fn is_document_mapping(mapping: &Json) -> bool {
    mapping.as_object().is_some_and(|mapping| is_document_type(mapping.get("type")))
}

/// The document mapping of `name` in `fields`, created (or added to its mappings) when missing, with its `fields` an
/// object.
fn document_mapping<'a>(fields: &'a mut JsonDocument, name: &str) -> Option<&'a mut JsonDocument> {
    let current = fields.get(name);
    if !list_of(current).into_iter().any(is_document_mapping) {
        let mapping = json!({ "type": "document", "fields": {} });
        let next = match current {
            None => mapping,
            Some(current) => {
                let mut items: Vec<Json> = list_of(Some(current)).into_iter().cloned().collect();
                items.push(mapping);
                Json::Array(items)
            }
        };
        fields.insert(name.to_owned(), next);
    }
    let mapping = list_of_mut(fields.get_mut(name)?).into_iter().find(|each| is_document_mapping(each))?;
    let mapping = mapping.as_object_mut()?;
    if !mapping.get("fields").is_some_and(Json::is_object) {
        mapping.insert("fields".to_owned(), json!({}));
    }
    Some(mapping)
}

fn with_own_fields(mapping: &Json) -> bool {
    is_document_mapping(mapping)
        && mapping.get("fields").and_then(Json::as_object).is_some_and(|fields| !fields.is_empty())
}

fn map_field(fields: &mut JsonDocument, parts: &[&str], field: Option<&SampledField>) {
    let Some((leaf, parents)) = parts.split_last() else {
        return;
    };
    let mut level = fields;
    for part in parents {
        let Some(next) =
            document_mapping(level, part).and_then(|mapping| mapping.get_mut("fields")).and_then(Json::as_object_mut)
        else {
            return;
        };
        level = next;
    }
    let mapping = mapping_for(field);
    // A document already mapped through its fields maps the rest dynamically too.
    let is_document = mapping.get("type").and_then(Json::as_str) == Some("document");
    let existing = level
        .get_mut(*leaf)
        .and_then(|value| list_of_mut(value).into_iter().find(|each| is_document_mapping(each)))
        .and_then(Json::as_object_mut);
    match existing {
        Some(existing) if is_document => {
            existing.insert("dynamic".to_owned(), Json::Bool(true));
        }
        _ => {
            level.insert((*leaf).to_owned(), mapping);
        }
    }
}

/// Walks down to the field, removes its mapping, and drops what is left empty on the way back up.
fn unmap_field(fields: &mut JsonDocument, parts: &[&str], at: usize) {
    let name = parts.get(at).copied().unwrap_or("");
    if at + 1 == parts.len() {
        if !list_of(fields.get(name)).into_iter().any(with_own_fields) {
            fields.shift_remove(name);
            return;
        }
        let Some(value) = fields.get_mut(name) else {
            return;
        };
        for document in list_of_mut(value).into_iter().filter(|each| with_own_fields(each)) {
            if let Some(document) = document.as_object_mut() {
                document.shift_remove("dynamic");
            }
        }
        return;
    }
    let Some(value) = fields.get_mut(name) else {
        return;
    };
    let mut removed = Vec::new();
    for (index, mapping) in list_of_mut(value).into_iter().enumerate() {
        if !is_document_mapping(mapping) {
            continue;
        }
        let Some(inner) = mapping.get_mut("fields").and_then(Json::as_object_mut) else {
            continue;
        };
        unmap_field(inner, parts, at + 1);
        if inner.is_empty() && mapping.get("dynamic") != Some(&Json::Bool(true)) {
            removed.push(index);
        }
    }
    if removed.is_empty() {
        return;
    }
    let mut rest: Vec<Json> = list_of(fields.get(name))
        .into_iter()
        .enumerate()
        .filter(|(index, _)| !removed.contains(index))
        .map(|(_, mapping)| mapping.clone())
        .collect();
    match rest.len() {
        0 => {
            fields.shift_remove(name);
        }
        1 => {
            fields.insert(name.to_owned(), rest.remove(0));
        }
        _ => {
            fields.insert(name.to_owned(), Json::Array(rest));
        }
    }
}

/// The object under `key`, made one when it is not.
fn object_at<'a>(object: &'a mut JsonDocument, key: &str) -> Option<&'a mut JsonDocument> {
    if !object.get(key).is_some_and(Json::is_object) {
        object.insert(key.to_owned(), json!({}));
    }
    object.get_mut(key).and_then(Json::as_object_mut)
}

/// Feature: index.search-form — the definition with the field `path` mapped (with the types of its sampled values) or
/// no longer mapped: a static mapping, nested fields under `document` mappings of each parent.
#[must_use]
pub fn with_field_mapped(definition: &JsonDocument, path: &str, on: bool, fields: &[SampledField]) -> JsonDocument {
    let mut copy = definition.clone();
    let Some(mappings) = object_at(&mut copy, "mappings") else {
        return copy;
    };
    if on && !mappings.contains_key("dynamic") {
        mappings.insert("dynamic".to_owned(), Json::Bool(false));
    }
    let Some(mapped) = object_at(mappings, "fields") else {
        return copy;
    };
    let parts: Vec<&str> = path.split('.').collect();
    if on {
        map_field(mapped, &parts, fields.iter().find(|field| field.path == path));
    } else {
        unmap_field(mapped, &parts, 0);
    }
    copy
}

/// Whether a sampled field goes in **Static mappings**: not `_id`, not a vector, not only an object.
fn is_static_candidate(field: &SampledField) -> bool {
    let types = search_field_types(Some(field));
    field.path != "_id"
        && field.vector.is_none()
        && !types.is_empty()
        && !(types.len() == 1 && types.first().is_some_and(|type_| type_ == "document"))
}

/// Feature: index.search-form — **Static mappings**: the first 30 sampled fields that can be indexed.
#[must_use]
pub fn static_definition(fields: &[SampledField]) -> JsonDocument {
    let mut definition = JsonDocument::new();
    definition.insert("mappings".to_owned(), json!({ "dynamic": false, "fields": {} }));
    fields
        .iter()
        .filter(|field| is_static_candidate(field))
        .map(|field| field.path.as_str())
        .take(30)
        .fold(definition, |definition, path| with_field_mapped(&definition, path, true, fields))
}

fn visit_mapped(fields: Option<&Json>, prefix: &str, paths: &mut Vec<String>) {
    let Some(fields) = fields.and_then(as_document) else {
        return;
    };
    for (name, value) in js_entries(fields) {
        let mappings = mappings_of(Some(value));
        let with_fields: Vec<&JsonDocument> = mappings
            .iter()
            .filter_map(|mapping| as_document(mapping))
            .filter(|mapping| is_document_type(mapping.get("type")))
            .filter(|mapping| mapping.get("fields").and_then(as_document).is_some_and(|fields| !fields.is_empty()))
            .collect();
        let other = mappings
            .iter()
            .filter_map(|mapping| as_document(mapping))
            .any(|mapping| !is_document_type(mapping.get("type")) || mapping.get("dynamic") == Some(&Json::Bool(true)));
        let path = format!("{prefix}{name}");
        if (with_fields.is_empty() || other) && !paths.contains(&path) {
            paths.push(path);
        }
        for document in with_fields {
            visit_mapped(document.get("fields"), &format!("{prefix}{name}."), paths);
        }
    }
}

/// Feature: index.search-form — the ticked fields of a definition, its mapped paths: a document mapped through fields
/// of its own is ticked only when it also maps the rest dynamically or has another mapping.
#[must_use]
pub fn mapped_paths(definition: &JsonDocument) -> Vec<String> {
    let mut paths = Vec::new();
    visit_mapped(mapped_fields(definition), "", &mut paths);
    paths
}

/// The similarities of a vector field, in the order the form lists them.
pub const SIMILARITIES: [&str; 3] = ["cosine", "euclidean", "dotProduct"];

/// The quantizations of a vector field, in the order the form lists them.
pub const QUANTIZATIONS: [&str; 3] = ["none", "scalar", "binary"];

/// What the vector part of the form shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorForm {
    /// The path of the vector field.
    pub path: String,
    /// Its dimensions.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub num_dimensions: Option<f64>,
    /// Its similarity.
    pub similarity: String,
    /// Its quantization.
    pub quantization: String,
    /// The paths of the filter fields.
    pub filters: Vec<String>,
}

/// Feature: index.search-form — the first vector field and the filter fields of a definition, as the form shows.
#[must_use]
pub fn vector_form(definition: &JsonDocument) -> VectorForm {
    let fields = vector_fields(definition);
    let empty = JsonDocument::new();
    let vector = fields
        .vectors
        .iter()
        .find(|field| field.get("type").and_then(Json::as_str) == Some("vector"))
        .unwrap_or(&empty);
    let text = |key: &str, otherwise: &str| vector.get(key).and_then(Json::as_str).unwrap_or(otherwise).to_owned();
    VectorForm {
        path: text("path", ""),
        num_dimensions: vector.get("numDimensions").and_then(Json::as_f64),
        similarity: text("similarity", "cosine"),
        quantization: text("quantization", "none"),
        filters: fields.filters,
    }
}

/// Feature: index.search-form — the form written into a copy of the definition: its first vector field (other options
/// of it, such as `hnswOptions`, and the other fields kept) and its filter fields, the new ones at the end.
#[must_use]
pub fn with_vector_form(definition: &JsonDocument, form: &VectorForm) -> JsonDocument {
    let mut copy = definition.clone();
    let mut fields: Vec<JsonDocument> =
        list_of(copy.get("fields")).into_iter().filter_map(Json::as_object).cloned().collect();
    let at = fields.iter().position(|field| field.get("type").and_then(Json::as_str) == Some("vector"));
    let mut vector = at.and_then(|at| fields.get(at)).cloned().unwrap_or_default();
    vector.shift_remove("quantization");
    vector.insert("type".to_owned(), Json::from("vector"));
    vector.insert("path".to_owned(), Json::from(form.path.as_str()));
    vector.insert("numDimensions".to_owned(), js_number(form.num_dimensions.unwrap_or(0.0)));
    vector.insert("similarity".to_owned(), Json::from(form.similarity.as_str()));
    if !form.quantization.is_empty() && form.quantization != "none" {
        vector.insert("quantization".to_owned(), Json::from(form.quantization.as_str()));
    }
    match at.and_then(|at| fields.get_mut(at)) {
        Some(slot) => *slot = vector,
        None => fields.insert(0, vector),
    }
    let is_filter = |field: &JsonDocument| field.get("type").and_then(Json::as_str) == Some("filter");
    let kept: Vec<JsonDocument> = fields
        .into_iter()
        .filter(|field| !is_filter(field) || form.filters.contains(&string_of(field.get("path"))))
        .collect();
    let present: Vec<&str> = kept
        .iter()
        .filter(|field| is_filter(field))
        .filter_map(|field| field.get("path").and_then(Json::as_str))
        .collect();
    let added: Vec<Json> = form
        .filters
        .iter()
        .filter(|path| !present.contains(&path.as_str()))
        .map(|path| json!({ "type": "filter", "path": path }))
        .collect();
    let mut all: Vec<Json> = kept.into_iter().map(Json::Object).collect();
    all.extend(added);
    copy.insert("fields".to_owned(), Json::Array(all));
    copy
}

#[cfg(test)]
mod tests {
    mod index_search_form {
        use super::super::*;
        use crate::connection::testing::{assert_json, from_json};

        fn fields() -> Vec<SampledField> {
            from_json(json!([
                { "path": "_id", "types": ["objectId"] },
                { "path": "title", "types": ["string"] },
                { "path": "price", "types": ["int", "double"] },
                { "path": "code", "types": ["string", "int"] },
                { "path": "embedding", "types": ["array"], "vector": { "min": 1536, "max": 1536 } },
                { "path": "address", "types": ["object"] },
                { "path": "address.city", "types": ["string"] },
            ]))
        }

        fn document(value: Json) -> JsonDocument {
            value.as_object().cloned().unwrap_or_default()
        }

        fn empty() -> JsonDocument {
            document(json!({ "mappings": { "dynamic": false, "fields": {} } }))
        }

        fn vector_field() -> Json {
            json!({ "type": "vector", "path": "embedding", "numDimensions": 1536, "similarity": "cosine" })
        }

        fn form(
            path: &str,
            dimensions: Option<f64>,
            similarity: &str,
            quantization: &str,
            filters: &[&str],
        ) -> VectorForm {
            VectorForm {
                path: path.to_owned(),
                num_dimensions: dimensions,
                similarity: similarity.to_owned(),
                quantization: quantization.to_owned(),
                filters: filters.iter().map(|each| (*each).to_owned()).collect(),
            }
        }

        #[test]
        fn gives_the_result_of_each_row_of_the_examples() {
            let fields = fields();
            assert_json(
                &with_field_mapped(&dynamic_definition(), "title", true, &fields),
                &json!({ "mappings": { "dynamic": true, "fields": { "title": { "type": "string" } } } }),
            );
            assert_json(
                &with_field_mapped(&JsonDocument::new(), "price", true, &fields),
                &json!({ "mappings": { "dynamic": false, "fields": { "price": { "type": "number" } } } }),
            );
            assert_json(
                &with_field_mapped(&empty(), "code", true, &fields),
                &json!({ "mappings": { "dynamic": false, "fields": { "code": [{ "type": "string" }, { "type": "number" }] } } }),
            );
            let city = with_field_mapped(&empty(), "address.city", true, &fields);
            assert_json(
                &city,
                &json!({ "mappings": { "dynamic": false,
                    "fields": { "address": { "type": "document", "fields": { "city": { "type": "string" } } } } } }),
            );
            assert_json(&with_field_mapped(&city, "address.city", false, &fields), &Json::Object(empty()));
            assert_json(
                &with_field_mapped(&empty(), "address", true, &fields),
                &json!({ "mappings": { "dynamic": false, "fields": { "address": { "type": "document", "dynamic": true } } } }),
            );
            let some: Vec<SampledField> =
                fields.iter().filter(|field| field.path != "price" && field.path != "code").cloned().collect();
            assert_json(
                &static_definition(&some),
                &json!({ "mappings": { "dynamic": false, "fields": {
                    "title": { "type": "string" },
                    "address": { "type": "document", "fields": { "city": { "type": "string" } } },
                } } }),
            );
            let plain = form("embedding", Some(1536.0), "cosine", "none", &[]);
            let written = with_vector_form(&document(json!({ "fields": [] })), &plain);
            assert_json(&written, &json!({ "fields": [vector_field()] }));
            let mut scalar = vector_field();
            scalar["quantization"] = json!("scalar");
            assert_json(
                &with_vector_form(
                    &written,
                    &VectorForm { quantization: "scalar".to_owned(), filters: vec!["genre".to_owned()], ..plain },
                ),
                &json!({ "fields": [scalar, { "type": "filter", "path": "genre" }] }),
            );
            let mut with_hnsw = vector_field();
            with_hnsw["hnswOptions"] = json!({ "maxEdges": 32 });
            let hnsw = document(json!({ "fields": [with_hnsw] }));
            let mut euclidean = with_hnsw.clone();
            euclidean["similarity"] = json!("euclidean");
            assert_json(
                &with_vector_form(&hnsw, &VectorForm { similarity: "euclidean".to_owned(), ..vector_form(&hnsw) }),
                &json!({ "fields": [euclidean] }),
            );
        }

        #[test]
        fn reads_back_the_ticks_and_the_vector_values_the_form_wrote() {
            let fields = fields();
            let mut definition = empty();
            for path in ["title", "address.city", "price"] {
                definition = with_field_mapped(&definition, path, true, &fields);
            }
            let mut paths = mapped_paths(&definition);
            paths.sort();
            assert_eq!(paths, ["address.city", "price", "title"]);
            let typed = form("embedding", Some(384.0), "dotProduct", "binary", &["genre", "year"]);
            assert_eq!(vector_form(&with_vector_form(&document(json!({ "fields": [] })), &typed)), typed);
        }

        #[test]
        fn never_changes_the_definition_given() {
            let fields = fields();
            let given =
                document(json!({ "mappings": { "dynamic": true, "fields": { "title": { "type": "string" } } } }));
            let copy = given.clone();
            let _ = with_field_mapped(&given, "title", false, &fields);
            let _ = with_field_mapped(&given, "address.city", true, &fields);
            let _ = with_vector_form(&given, &form("embedding", None, "cosine", "none", &[]));
            assert_eq!(given, copy);
        }
    }
}
