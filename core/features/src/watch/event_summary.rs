//! Ported from `src/features/watch/event-summary.ts`
//! Feature: watch.event-summary
//!
//! Reads from a change event, as canonical Extended JSON, what its line of the list shows: its number, time, type,
//! collection, `_id` and **changes**, the fields an update set, removed and truncated, the documents before and after
//! when it has them, and its resume token. The change event itself is kept as it came.

use super::text::summary_text;
use super::types::{TruncatedArray, WatchEvent};
use crate::aggregate::mongosh::format::{Layout, formatted_value};
use crate::history::document_writes::{date_of, timestamp_of};
use crate::history::types::{number_of, object_of};
use crate::javascript::utf16_length;
use crate::js_like::js_entries;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_slice;

/// The characters of a document under **changes**, before `…`.
pub const SUMMARY_MOST: usize = 200;

/// A value in mongosh syntax on one line.
#[must_use]
pub fn one_line(value: &Json) -> String {
    formatted_value(value, Layout::OneLine)
}

/// The text cut after 200 characters (UTF-16 code units, as JavaScript counts them), with `…`.
#[must_use]
pub fn cut(text: &str) -> String {
    if utf16_length(text) > SUMMARY_MOST { format!("{}…", js_slice(text, SUMMARY_MOST)) } else { text.to_owned() }
}

/// The time: `wallTime`, the seconds of `clusterTime`, or the moment it was received.
fn time_of(change: &JsonObject, received_at: f64) -> f64 {
    if let Some(wall) = date_of(change.get("wallTime")) {
        return wall;
    }
    match change.get("clusterTime") {
        None => received_at,
        Some(cluster) => timestamp_of(Some(cluster)).0 * 1000.0,
    }
}

/// `<db>.<coll>`, or only the database.
#[must_use]
pub fn namespace_of(ns: Option<&Json>) -> String {
    let fields = object_of(ns);
    let database = fields.get("db").and_then(Json::as_str).unwrap_or_default();
    match fields.get("coll").and_then(Json::as_str) {
        Some(collection) => format!("{database}.{collection}"),
        None => database.to_owned(),
    }
}

/// A size as the list holds it: a whole count from 0 (a size that is not one is cut to it).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn size_of(value: f64) -> u64 {
    value as u64
}

fn truncated_of(value: Option<&Json>) -> Vec<TruncatedArray> {
    let list = value.and_then(Json::as_array).map_or(&[][..], Vec::as_slice);
    list.iter()
        .map(|each| {
            let fields = object_of(Some(each));
            TruncatedArray {
                field: fields.get("field").and_then(Json::as_str).unwrap_or_default().to_owned(),
                size: size_of(number_of(fields.get("newSize")).unwrap_or(0.0)),
            }
        })
        .collect()
}

fn texts_of(value: Option<&Json>) -> Vec<String> {
    let list = value.and_then(Json::as_array).map_or(&[][..], Vec::as_slice);
    list.iter().filter_map(Json::as_str).map(str::to_owned).collect()
}

/// The parts of an update: the fields set with their values, removed and truncated.
#[derive(Default)]
struct UpdateParts {
    updated: Option<JsonObject>,
    removed: Option<Vec<String>>,
    truncated: Option<Vec<TruncatedArray>>,
}

/// The update's parts; none for another change event.
fn update_of(change: &JsonObject) -> UpdateParts {
    let Some(Json::Object(description)) = change.get("updateDescription") else {
        return UpdateParts::default();
    };
    UpdateParts {
        updated: Some(object_of(description.get("updatedFields")).clone()),
        removed: Some(texts_of(description.get("removedFields"))),
        truncated: Some(truncated_of(description.get("truncatedArrays"))),
    }
}

fn changes_of(change: &JsonObject, r#type: &str, update: &UpdateParts) -> String {
    if r#type == "update" {
        let set = update
            .updated
            .as_ref()
            .map(|fields| js_entries(fields).into_iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let unset = update.removed.as_deref().unwrap_or_default().join(", ");
        let truncated = update
            .truncated
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|each| each.field.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let texts = [
            (summary_text::set(&set), set.is_empty()),
            (summary_text::unset(&unset), unset.is_empty()),
            (summary_text::truncated(&truncated), truncated.is_empty()),
        ];
        return texts.into_iter().filter(|(_, empty)| !empty).map(|(text, _)| text).collect::<Vec<_>>().join(" · ");
    }
    if (r#type == "insert" || r#type == "replace")
        && let Some(document @ Json::Object(_)) = change.get("fullDocument")
    {
        return cut(&one_line(document));
    }
    if r#type == "rename"
        && let Some(to) = change.get("to")
    {
        return summary_text::renamed(&namespace_of(Some(to)));
    }
    String::new()
}

/// The document of a field, when it is one.
fn document_at(change: &JsonObject, key: &str) -> Option<JsonObject> {
    change.get(key).and_then(Json::as_object).cloned()
}

/// Feature: watch.event-summary — the line of a change event, numbered in the page, received at `received_at` (in
/// milliseconds since 1970; TypeScript's default is 0).
#[must_use]
pub fn event_summary(change: &Json, number: u64, received_at: f64) -> WatchEvent {
    let event = object_of(Some(change)).clone();
    let r#type = event.get("operationType").and_then(Json::as_str).unwrap_or_default().to_owned();
    let key = object_of(event.get("documentKey"));
    let update = update_of(&event);
    let changes = changes_of(&event, &r#type, &update);
    WatchEvent {
        number,
        time: time_of(&event, received_at),
        namespace: namespace_of(event.get("ns")),
        id: key.get("_id").map(one_line).unwrap_or_default(),
        changes,
        updated: update.updated,
        removed: update.removed,
        truncated: update.truncated,
        after: document_at(&event, "fullDocument"),
        before: document_at(&event, "fullDocumentBeforeChange"),
        token: event.get("_id").cloned(),
        r#type,
        event,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    mod watch_event_summary {
        use super::super::*;
        use crate::watch::testing::recorded;
        use serde_json::json;

        fn int(value: i64) -> Json {
            json!({ "$numberInt": value.to_string() })
        }

        fn ns() -> Json {
            json!({ "db": "shop", "coll": "orders" })
        }

        fn summary(change: &Json) -> WatchEvent {
            event_summary(change, 1, 5000.0)
        }

        /// The change events recorded from a collection that records pre-images.
        fn recorded_events() -> Vec<WatchEvent> {
            let changes = recorded("watch-change-events");
            changes
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(index, change)| event_summary(change, index as u64 + 1, 5000.0))
                .collect()
        }

        #[test]
        fn gives_the_line_of_each_row_of_the_card() {
            let insert = summary(&json!({
                "operationType": "insert",
                "ns": ns(),
                "documentKey": { "_id": int(7) },
                "fullDocument": { "_id": int(7), "status": "new" },
            }));
            assert_eq!(
                [insert.r#type.as_str(), insert.id.as_str(), insert.changes.as_str(), insert.namespace.as_str()],
                ["insert", "7", "{ _id: 7, status: \"new\" }", "shop.orders"]
            );
            let update = summary(&json!({
                "operationType": "update",
                "ns": ns(),
                "documentKey": { "_id": int(7) },
                "updateDescription": {
                    "updatedFields": { "status": "paid", "items.1.qty": int(5) },
                    "removedFields": ["note"],
                    "truncatedArrays": [],
                },
            }));
            assert_eq!(update.changes, "set status, items.1.qty · unset note");
            let truncated = summary(&json!({
                "operationType": "update",
                "ns": ns(),
                "documentKey": { "_id": int(7) },
                "updateDescription": {
                    "updatedFields": {},
                    "removedFields": [],
                    "truncatedArrays": [{ "field": "tags", "newSize": int(2) }],
                },
            }));
            assert_eq!(truncated.changes, "truncated tags");
            let replace = summary(&json!({
                "operationType": "replace",
                "ns": ns(),
                "documentKey": { "_id": { "$oid": "65f0c1a2b3c4d5e6f7a8b9c0" } },
                "fullDocument": { "a": int(1) },
            }));
            assert_eq!(
                [replace.id.as_str(), replace.changes.as_str()],
                ["ObjectId(\"65f0c1a2b3c4d5e6f7a8b9c0\")", "{ a: 1 }"]
            );
            assert_eq!(
                summary(&json!({ "operationType": "delete", "ns": ns(), "documentKey": { "_id": int(7) } })).changes,
                ""
            );
            let rename = summary(
                &json!({ "operationType": "rename", "ns": ns(), "to": { "db": "shop", "coll": "orders_old" } }),
            );
            assert_eq!([rename.id.as_str(), rename.changes.as_str()], ["", "→ shop.orders_old"]);
            assert_eq!(summary(&json!({ "operationType": "drop", "ns": ns() })).changes, "");
        }

        #[test]
        fn cuts_a_long_document_after_200_characters() {
            let insert = summary(&json!({
                "operationType": "insert",
                "ns": ns(),
                "documentKey": { "_id": int(1) },
                "fullDocument": { "text": "x".repeat(5000) },
            }));
            assert_eq!(utf16_length(&insert.changes), 201);
            assert!(insert.changes.ends_with('…'));
            assert_eq!(insert.after.unwrap()["text"].as_str().unwrap().len(), 5000);
        }

        #[test]
        fn takes_the_time_from_wall_time_then_cluster_time_then_the_moment_it_was_received() {
            let wall = summary(
                &json!({ "operationType": "drop", "wallTime": { "$date": { "$numberLong": "1700000000123" } } }),
            );
            assert_eq!(wall.time, 1_700_000_000_123.0);
            let cluster = summary(
                &json!({ "operationType": "drop", "clusterTime": { "$timestamp": { "t": 1_700_000_000, "i": 3 } } }),
            );
            assert_eq!(cluster.time, 1_700_000_000_000.0);
            assert_eq!(summary(&json!({ "operationType": "drop" })).time, 5000.0);
        }

        #[test]
        fn writes_an_id_that_is_a_long_or_a_sub_document_in_mongosh_syntax() {
            let long = summary(
                &json!({ "operationType": "delete", "documentKey": { "_id": { "$numberLong": "9007199254740993" } } }),
            );
            assert_eq!(long.id, "NumberLong(\"9007199254740993\")");
            let sub = summary(&json!({ "operationType": "delete", "documentKey": { "_id": { "a": int(1) } } }));
            assert_eq!(sub.id, "{ a: 1 }");
        }

        #[test]
        fn reads_the_recorded_change_events_with_their_documents_before_and_after_and_their_resume_tokens() {
            let events = recorded_events();
            let types: Vec<&str> = events.iter().map(|event| event.r#type.as_str()).collect();
            assert_eq!(types, ["insert", "update", "replace", "delete", "rename", "invalidate"]);
            assert_eq!(events[1].changes, "set status, total · unset note");
            let before = events[1].before.as_ref().unwrap();
            assert_eq!((&before["status"], &before["note"]), (&json!("new"), &json!("gift")));
            assert_eq!(events[1].updated.as_ref().unwrap()["total"], json!({ "$numberLong": "5" }));
            assert!(events.iter().all(|event| event.token.is_some()));
            assert_eq!(events[4].changes, "→ history-record.orders_old");
        }
    }
}
