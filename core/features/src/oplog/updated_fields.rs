//! Ported from `src/features/oplog/updated-fields.ts`
//! Feature: oplog.updated-fields. The `f` of an update event: the fields a Meteor app reads again, computed as
//! redis-oplog's `getFields` does.

use crate::js_like::{is_whole_number_text, js_entries};
use datardo_shared::json::{Json, JsonObject};

/// A path cut at its first part that is a position or starts with `$`: `items.1.qty`, `tags.$` → `items`, `tags`.
#[must_use]
pub fn cut_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('.').collect();
    let at = parts
        .iter()
        .enumerate()
        .position(|(index, part)| index > 0 && (is_whole_number_text(part, false) || part.starts_with('$')));
    match at {
        None => path.to_owned(),
        Some(at) => parts.get(..at).unwrap_or_default().join("."),
    }
}

fn pipeline_fields(stages: &[Json]) -> Option<Vec<String>> {
    let mut fields = Vec::new();
    for stage in stages {
        let first = stage.as_object().and_then(|stage| js_entries(stage).into_iter().next());
        match first {
            Some((operator, Json::Object(body))) if operator == "$set" || operator == "$addFields" => {
                fields.extend(js_entries(body).into_iter().map(|(key, _)| cut_path(key)));
            }
            Some((operator, body)) if operator == "$unset" => {
                let names: Vec<&Json> = match body {
                    Json::Array(items) => items.iter().collect(),
                    other => vec![other],
                };
                fields.extend(names.into_iter().filter_map(Json::as_str).map(cut_path));
            }
            _ => return None,
        }
    }
    Some(fields)
}

fn operator_fields(update: &JsonObject) -> Vec<String> {
    let mut fields = Vec::new();
    for (operator, body) in js_entries(update) {
        if !operator.starts_with('$') {
            fields.push(operator.clone());
        } else if let Json::Object(body) = body {
            let entries = js_entries(body);
            fields.extend(entries.iter().map(|(key, _)| cut_path(key)));
            // $rename changes the new names too.
            if operator == "$rename" {
                fields.extend(entries.iter().filter_map(|(_, to)| to.as_str()).map(cut_path));
            }
        }
    }
    fields
}

/// Each once, in the order first met, without `_id`.
fn once_without_id(fields: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for field in fields {
        if field != "_id" && !kept.contains(&field) {
            kept.push(field);
        }
    }
    kept
}

/// Feature: oplog.updated-fields. The fields an update by operators, a replacement or an update pipeline changes;
/// `None` when a pipeline stage hides them (`$project`, `$replaceWith`, …). `_id` is never one; each comes once.
#[must_use]
pub fn updated_fields(update: Option<&Json>) -> Option<Vec<String>> {
    let fields = match update {
        None | Some(Json::Null) => return Some(Vec::new()),
        Some(Json::Array(stages)) => pipeline_fields(stages),
        Some(Json::Object(update)) => Some(operator_fields(update)),
        Some(_) => Some(Vec::new()),
    };
    fields.map(once_without_id)
}

/// Every key of the documents given, once, but `_id`; `null` and missing documents are skipped.
#[must_use]
pub fn document_fields(documents: &[Option<&Json>]) -> Vec<String> {
    let keys = documents
        .iter()
        .filter_map(|document| document.and_then(Json::as_object))
        .flat_map(|document| js_entries(document).into_iter().map(|(key, _)| key.clone()))
        .collect();
    once_without_id(keys)
}
