//! Ported from `src/features/undo/writes-of.ts`
//! Feature: undo.writes-of — which recorded operations wrote one document between two times, and what each did to
//! it: the document history uses it to say that a write in the oplog was made by Datardo.

use super::types::{DocumentRecord, OperationRecords, UndoEntry, same_value_key};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::state::undo::UndoPlace;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// What an operation did to the document.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WriteKind {
    /// It inserted it.
    Inserted,
    /// It updated it.
    Updated,
    /// It deleted it.
    Deleted,
}

/// One of Datardo's writes to the document.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DatardoWrite {
    /// The operation's title.
    pub title: String,
    /// When it was recorded.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// What it did to the document.
    pub kind: WriteKind,
}

/// The collection of a connection the document is in.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DocumentPlace {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// The records of the operations' files, by operation; an operation whose file can't be read is not listed.
pub type RecordsByOperation = HashMap<String, OperationRecords>;

/// The operations of the history and the records of their files.
#[derive(Clone, Copy, Debug)]
pub struct History<'a> {
    /// The operations, newest first.
    pub operations: &'a [UndoEntry],
    /// The records of their files.
    pub records: &'a RecordsByOperation,
}

/// The times a write is looked for between, both included.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TimeRange {
    /// From.
    pub from: f64,
    /// To.
    pub to: f64,
}

fn is_on_place(entry: &UndoEntry, place: &DocumentPlace) -> bool {
    match &entry.place {
        UndoPlace::Mongodb { database, collection } => {
            entry.connection == place.connection && *database == place.database && *collection == place.collection
        }
        UndoPlace::Redis { .. } => false,
    }
}

fn document_in<'a>(records: Option<&'a OperationRecords>, key: &str) -> Option<&'a DocumentRecord> {
    match records? {
        OperationRecords::Documents { docs } => docs.iter().find(|each| same_value_key(&each.id) == key),
        OperationRecords::Keys { .. } => None,
    }
}

fn kind_of(record: &DocumentRecord, own: bool) -> WriteKind {
    if record.before.is_none() {
        return if own { WriteKind::Inserted } else { WriteKind::Deleted };
    }
    if record.after.is_none() {
        return if own { WriteKind::Deleted } else { WriteKind::Inserted };
    }
    WriteKind::Updated
}

/// Feature: undo.writes-of. An operation not undone is read from its own records; an undone one from its undo, where
/// the document went the other way; one whose undo was undone too, or whose file can't be read, is left out. The
/// `_id` is compared with its type.
#[must_use]
pub fn writes_of(history: History<'_>, place: &DocumentPlace, id: &Json, range: TimeRange) -> Vec<DatardoWrite> {
    let key = same_value_key(id);
    history
        .operations
        .iter()
        .filter_map(|entry| {
            if !is_on_place(entry, place) || entry.time < range.from || entry.time > range.to {
                return None;
            }
            let source = if entry.undone.is_none() {
                entry
            } else {
                history
                    .operations
                    .iter()
                    .find(|each| each.undo_of.as_ref() == Some(&entry.id) && each.undone.is_none() && each.size > 0)?
            };
            let record = document_in(history.records.get(source.id.as_str()), &key)?;
            Some(DatardoWrite {
                title: entry.title.clone(),
                time: entry.time,
                kind: kind_of(record, source.id == entry.id),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::testing::{assert_json, entry};
    use serde_json::json;

    fn place() -> DocumentPlace {
        DocumentPlace { connection: "c-local".into(), database: "shop".into(), collection: "orders".into() }
    }

    const RANGE: TimeRange = TimeRange { from: 0.0, to: 9_007_199_254_740_991.0 };

    fn one(before: Option<Json>, after: Option<&str>) -> OperationRecords {
        OperationRecords::Documents {
            docs: vec![DocumentRecord { id: json!(1), before, after: after.map(str::to_owned) }],
        }
    }

    fn doc() -> Option<Json> {
        Some(json!({ "_id": 1, "status": "a" }))
    }

    fn op(id: &str, title: &str, more: &Json) -> UndoEntry {
        let mut overrides = json!({ "id": id, "title": title, "time": 1000 });
        if let (Some(fields), Some(more)) = (overrides.as_object_mut(), more.as_object()) {
            fields.extend(more.clone());
        }
        entry(&overrides)
    }

    fn records(entries: Vec<(&str, OperationRecords)>) -> RecordsByOperation {
        entries.into_iter().map(|(id, records)| (id.to_owned(), records)).collect()
    }

    fn writes(operations: &[UndoEntry], records: &RecordsByOperation, within: TimeRange) -> Vec<DatardoWrite> {
        writes_of(History { operations, records }, &place(), &json!(1), within)
    }

    mod undo_writes_of {
        use super::*;

        #[test]
        fn reads_an_operation_not_undone_from_its_own_file_delete_document_1_is_deleted() {
            let found =
                writes(&[op("d", "Delete document 1", &json!({}))], &records(vec![("d", one(doc(), None))]), RANGE);
            assert_json(&found, &json!([{ "title": "Delete document 1", "time": 1000, "kind": "deleted" }]));
        }

        #[test]
        fn reads_an_undone_operation_from_its_undo_insert_document_is_inserted_edit_status_of_1_is_updated() {
            let insert = op("i", "Insert document", &json!({ "undone": 2000, "size": 0 }));
            let undo_insert = op("ui", "Undo: Insert document", &json!({ "undoOf": "i", "time": 2000 }));
            let found = writes(&[undo_insert, insert], &records(vec![("ui", one(doc(), None))]), RANGE);
            assert_json(
                &found.iter().find(|each| each.title == "Insert document"),
                &json!({ "title": "Insert document", "time": 1000, "kind": "inserted" }),
            );
            let edit = op("e", "Edit status of 1", &json!({ "undone": 2000, "size": 0 }));
            let undo_edit = op("ue", "Undo: Edit status of 1", &json!({ "undoOf": "e", "time": 2000 }));
            let found = writes(&[undo_edit, edit], &records(vec![("ue", one(doc(), Some("sha")))]), RANGE);
            assert_eq!(
                found.iter().find(|each| each.title == "Edit status of 1").map(|each| each.kind),
                Some(WriteKind::Updated)
            );
        }

        #[test]
        fn leaves_out_an_operation_whose_undo_was_undone_too() {
            let many = op("m", "Update many", &json!({ "undone": 2000, "size": 0 }));
            let undo_many =
                op("um", "Undo: Update many", &json!({ "undoOf": "m", "undone": 3000, "size": 0, "time": 2000 }));
            let found = writes(&[undo_many, many], &RecordsByOperation::new(), RANGE);
            assert!(found.iter().all(|each| each.title != "Update many"));
        }

        #[test]
        fn shows_a_deletion_restored_by_an_undo_as_datardo_s_and_the_undo_as_datardo_s_too() {
            let deletion = op("d", "Delete document 1", &json!({ "undone": 2000, "size": 0 }));
            let undo = op("u", "Undo: Delete document 1", &json!({ "undoOf": "d", "time": 2000 }));
            let found = writes(&[undo, deletion], &records(vec![("u", one(None, Some("sha")))]), RANGE);
            assert_json(
                &found,
                &json!([
                    { "title": "Undo: Delete document 1", "time": 2000, "kind": "inserted" },
                    { "title": "Delete document 1", "time": 1000, "kind": "deleted" },
                ]),
            );
        }

        #[test]
        fn does_not_count_an_operation_on_the_same_collection_of_another_connection() {
            let found = writes(
                &[op("d", "Delete", &json!({ "connection": "c-other" }))],
                &records(vec![("d", one(doc(), None))]),
                RANGE,
            );
            assert!(found.is_empty());
        }

        #[test]
        fn does_not_count_an_operation_one_millisecond_after_the_range() {
            let found = writes(
                &[op("d", "Delete", &json!({ "time": 1001 }))],
                &records(vec![("d", one(doc(), None))]),
                TimeRange { from: 0.0, to: 1000.0 },
            );
            assert!(found.is_empty());
        }
    }
}
