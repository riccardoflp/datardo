//! Ported from `src/features/oplog/changes.ts`
//! Feature: oplog.changes. For writes whose effect isn't known in advance (restoring a version, an undo, a playground
//! `bulkWrite`), the events come from the documents they may have touched, read by `_id` before and after.

use super::types::{OplogEvent, same_value_key};
use super::updated_fields::document_fields;
use datardo_shared::json::{Json, JsonObject};
use std::collections::HashSet;

/// Feature: oplog.changes. A document after whose `_id` wasn't before is an insert; one before whose `_id` isn't after
/// is a removal; one in both is an update of the fields whose values differ, compared as canonical Extended JSON.
/// Inserts and updates come in the order of the documents after, then the removals.
#[must_use]
pub fn change_events(before: &[Json], after: &[Json]) -> Vec<OplogEvent> {
    // A Map keeps the place of a key set first and the value set last.
    let mut was: Vec<(String, &JsonObject)> = Vec::new();
    for document in before.iter().filter_map(Json::as_object) {
        let key = same_value_key(document.get("_id"));
        match was.iter_mut().find(|(each, _)| *each == key) {
            Some(entry) => entry.1 = document,
            None => was.push((key, document)),
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut events = Vec::new();
    for document in after.iter().filter_map(Json::as_object) {
        let key = same_value_key(document.get("_id"));
        if !seen.insert(key.clone()) {
            continue;
        }
        let id = document.get("_id").cloned().unwrap_or(Json::Null);
        let Some((_, old)) = was.iter().find(|(each, _)| *each == key) else {
            events.push(OplogEvent::Inserted { id });
            continue;
        };
        let old_json = Json::Object((*old).clone());
        let new_json = Json::Object(document.clone());
        let fields: Vec<String> = document_fields(&[Some(&old_json), Some(&new_json)])
            .into_iter()
            .filter(|field| same_value_key(old.get(field)) != same_value_key(document.get(field)))
            .collect();
        if !fields.is_empty() {
            events.push(OplogEvent::Updated { id, fields });
        }
    }
    for (key, old) in &was {
        if !seen.contains(key) {
            events.push(OplogEvent::Removed { id: old.get("_id").cloned().unwrap_or(Json::Null) });
        }
    }
    events
}
