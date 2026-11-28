//! Ported from `src/features/index/search-summary.ts`
//! Feature: index.search-summary
//!
//! The lines the **Definition** column shows for a search index: what it maps, and with which analyzers; for a vector
//! search index, its vector fields and its filter fields.

use crate::index::types::{JsonDocument, as_document, json_text_of};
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
