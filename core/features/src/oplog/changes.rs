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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn int(value: i32) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    fn events(before: &Json, after: &Json) -> Json {
        let list = |value: &Json| value.as_array().cloned().unwrap_or_default();
        serde_json::to_value(change_events(&list(before), &list(after))).unwrap_or_default()
    }

    mod oplog_changes {
        use super::*;

        #[test]
        fn gives_the_events_of_each_case() {
            let (one, two, three, four) = (int(1), int(2), int(3), int(4));
            let cases = [
                (
                    "an update, an insert and a removal",
                    json!([{ "_id": one, "a": one }, { "_id": two, "a": one }]),
                    json!([{ "_id": one, "a": two, "b": one }, { "_id": three }]),
                    json!([{ "e": "u", "id": one, "fields": ["a", "b"] }, { "e": "i", "id": three }, { "e": "r", "id": two }]),
                ),
                ("nothing changed", json!([{ "_id": one, "a": one }]), json!([{ "_id": one, "a": one }]), json!([])),
                (
                    "an Int32 that became a Double",
                    json!([{ "_id": one, "n": { "$numberInt": "1" } }]),
                    json!([{ "_id": one, "n": { "$numberDouble": "1.0" } }]),
                    json!([{ "e": "u", "id": one, "fields": ["n"] }]),
                ),
                (
                    "the same document twice after",
                    json!([]),
                    json!([{ "_id": four }, { "_id": four }]),
                    json!([{ "e": "i", "id": four }]),
                ),
            ];
            for (name, before, after, expected) in cases {
                assert_eq!(events(&before, &after), expected, "{name}");
            }
        }
    }
}
