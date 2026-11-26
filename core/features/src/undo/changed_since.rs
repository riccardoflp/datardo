//! Ported from `src/features/undo/changed-since.ts`
//! Feature: undo.changed-since — before undoing, Datardo finds what someone changed after the operation, because
//! undoing would overwrite those changes; the answer decides what the undo asks.

use super::kept::keys_differ;
use super::text::revert_text;
use super::types::same_value_key;
use super::types::{DocumentRecord, Fingerprint, KeyFingerprint, KeyImage, KeyName, KeyRecord, OperationRecords};
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A document as it is now: as stored, and its fingerprint.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DocumentNow {
    /// Its `_id`.
    pub id: Json,
    /// As stored.
    pub document: Json,
    /// Its fingerprint.
    pub fingerprint: Fingerprint,
}

/// A key as it is now: its dump, `PTTL` and `TYPE`, and its fingerprint.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct KeyNow {
    /// Its name.
    pub key: KeyName,
    /// Its image.
    pub image: KeyImage,
    /// Its fingerprint.
    pub fingerprint: KeyFingerprint,
}

/// The documents or keys of an operation as they are now; one that does not exist is not listed.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Current {
    /// Documents.
    Documents {
        /// The documents.
        docs: Vec<DocumentNow>,
    },
    /// Keys.
    Keys {
        /// The keys.
        keys: Vec<KeyNow>,
    },
}

/// What the undo asks: nothing, or **Undo all** or **Undo unchanged only**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UndoQuestion {
    /// Nothing.
    None,
    /// **Undo all** or **Undo unchanged only**.
    AllOrUnchanged,
}

/// The records changed since, the question to ask, and the line of the confirmation.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ChangedSince {
    /// The records changed since, by [`RecordKey::record_key`].
    pub changed: Vec<String>,
    /// How many records there are.
    #[serde(serialize_with = "serialize_js_number")]
    pub total: f64,
    /// The question to ask.
    pub question: UndoQuestion,
    /// The line of the confirmation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

/// The answer to **Undo all** or **Undo unchanged only**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UndoChoice {
    /// **Undo all**.
    All,
    /// **Undo unchanged only**.
    Unchanged,
}

/// What names a record of an operation: its `_id` with its type, or its key's name.
pub trait RecordKey {
    /// The name: `JSON.stringify` of the `_id`, or `key:<name>`.
    fn record_key(&self) -> String;
}

/// The name of a document's record, from its `_id`.
#[must_use]
pub fn id_record_key(id: &Json) -> String {
    same_value_key(id)
}

/// The name of a key's record, from its name.
#[must_use]
pub fn key_record_key(key: &str) -> String {
    format!("key:{key}")
}

impl RecordKey for DocumentRecord {
    fn record_key(&self) -> String {
        id_record_key(&self.id)
    }
}

impl RecordKey for DocumentNow {
    fn record_key(&self) -> String {
        id_record_key(&self.id)
    }
}

impl RecordKey for KeyRecord {
    fn record_key(&self) -> String {
        key_record_key(&self.key)
    }
}

impl RecordKey for KeyNow {
    fn record_key(&self) -> String {
        key_record_key(&self.key)
    }
}

/// A document or a key as it is now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Now<'a> {
    /// A document.
    Document(&'a DocumentNow),
    /// A key.
    Key(&'a KeyNow),
}

/// The fingerprints now, by record.
#[must_use]
pub fn now_by_record(current: &Current) -> HashMap<String, Now<'_>> {
    match current {
        Current::Documents { docs } => docs.iter().map(|each| (each.record_key(), Now::Document(each))).collect(),
        Current::Keys { keys } => keys.iter().map(|each| (each.record_key(), Now::Key(each))).collect(),
    }
}

fn changed_keys(records: &OperationRecords, current: &Current) -> Vec<String> {
    let now = now_by_record(current);
    match records {
        OperationRecords::Documents { docs } => docs
            .iter()
            .filter(|record| {
                let found = match now.get(&record.record_key()) {
                    Some(Now::Document(found)) => Some(&found.fingerprint),
                    _ => None,
                };
                found != record.after.as_ref()
            })
            .map(RecordKey::record_key)
            .collect(),
        OperationRecords::Keys { keys } => keys
            .iter()
            .filter(|record| {
                let found = match now.get(&record.record_key()) {
                    Some(Now::Key(found)) => Some(&found.fingerprint),
                    _ => None,
                };
                keys_differ(found, record.after.as_ref())
            })
            .map(RecordKey::record_key)
            .collect(),
    }
}

#[allow(clippy::cast_precision_loss)]
fn line_of(changed: usize, total: usize, unit: &str) -> Option<String> {
    if changed == 0 {
        return None;
    }
    if changed == total {
        return Some(if total == 1 { revert_text::one_changed(unit) } else { revert_text::ALL_CHANGED.to_owned() });
    }
    Some(revert_text::some_changed(changed as f64))
}

/// Feature: undo.changed-since.
#[must_use]
pub fn changed_since(records: &OperationRecords, current: &Current) -> ChangedSince {
    let changed = changed_keys(records, current);
    let (total, unit) = match records {
        OperationRecords::Documents { docs } => (docs.len(), "document"),
        OperationRecords::Keys { keys } => (keys.len(), "key"),
    };
    let line = line_of(changed.len(), total, unit);
    let question =
        if !changed.is_empty() && changed.len() < total { UndoQuestion::AllOrUnchanged } else { UndoQuestion::None };
    #[allow(clippy::cast_precision_loss)]
    ChangedSince { changed, total: total as f64, question, line }
}

/// The confirmation's button: **Undo** when nothing taken changed since (none changed, or **Undo unchanged only**),
/// and **Undo anyway** otherwise.
#[must_use]
pub fn undo_button(found: &ChangedSince, choice: Option<UndoChoice>) -> &'static str {
    if found.changed.is_empty() || choice == Some(UndoChoice::Unchanged) {
        revert_text::UNDO
    } else {
        revert_text::UNDO_ANYWAY
    }
}

/// The line the confirmation shows about what changed since; none after **Undo unchanged only**.
#[must_use]
pub fn changed_line(found: &ChangedSince, choice: Option<UndoChoice>) -> Option<&str> {
    if choice == Some(UndoChoice::Unchanged) { None } else { found.line.as_deref() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::kept::key_fingerprint_of;
    use serde_json::json;

    const KEY: &str = "b3JkZXJzOjQy";
    const RECORDED_AT: f64 = 1_800_000_000_000.0;

    fn image() -> KeyImage {
        KeyImage { dump: "AAEC".into(), pttl: -1.0, type_: "string".into() }
    }

    fn documents(after: Option<&str>) -> OperationRecords {
        documents_before(after, Some(json!({ "_id": 1, "status": "a" })))
    }

    fn documents_before(after: Option<&str>, before: Option<Json>) -> OperationRecords {
        OperationRecords::Documents {
            docs: vec![DocumentRecord { id: json!(1), before, after: after.map(str::to_owned) }],
        }
    }

    fn now(found: Option<&str>) -> Current {
        Current::Documents {
            docs: found
                .map(|found| DocumentNow { id: json!(1), document: json!({ "_id": 1 }), fingerprint: found.into() })
                .into_iter()
                .collect(),
        }
    }

    fn key_records(after: Option<KeyFingerprint>) -> OperationRecords {
        OperationRecords::Keys { keys: vec![KeyRecord { key: KEY.into(), before: Some(image()), after }] }
    }

    fn keys_now(found: Option<KeyFingerprint>) -> Current {
        Current::Keys {
            keys: found
                .map(|fingerprint| KeyNow { key: KEY.into(), image: image(), fingerprint })
                .into_iter()
                .collect(),
        }
    }

    fn changed(records: &OperationRecords, current: &Current) -> bool {
        !changed_since(records, current).changed.is_empty()
    }

    mod undo_changed_since {
        use super::*;

        #[test]
        fn updated_nothing_since() {
            assert!(!changed(&documents(Some("sha-b")), &now(Some("sha-b"))));
        }

        #[test]
        fn updated_someone_set_status_c() {
            assert!(changed(&documents(Some("sha-b")), &now(Some("sha-c"))));
        }

        #[test]
        fn updated_then_replaced_with_the_same_fields_in_another_order() {
            assert!(changed(&documents(Some("sha-b")), &now(Some("sha-b-reordered"))));
        }

        #[test]
        fn inserted_then_someone_deleted_it() {
            assert!(changed(&documents_before(Some("sha-new"), None), &now(None)));
        }

        #[test]
        fn deleted_nothing_since() {
            assert!(!changed(&documents(None), &now(None)));
        }

        #[test]
        fn deleted_then_someone_inserted_the_same_id() {
            assert!(changed(&documents(None), &now(Some("sha-other"))));
        }

        #[test]
        fn set_orders_42_b_nothing_since() {
            assert!(!changed(
                &key_records(Some(key_fingerprint_of("b", -1.0, RECORDED_AT))),
                &keys_now(Some(key_fingerprint_of("b", -1.0, RECORDED_AT + 9000.0)))
            ));
        }

        #[test]
        fn set_orders_42_b_then_append() {
            assert!(changed(
                &key_records(Some(key_fingerprint_of("b", -1.0, RECORDED_AT))),
                &keys_now(Some(key_fingerprint_of("bc", -1.0, RECORDED_AT)))
            ));
        }

        #[test]
        fn set_orders_42_b_ex_60_61_seconds_passed() {
            assert!(changed(&key_records(Some(key_fingerprint_of("b", 60_000.0, RECORDED_AT))), &keys_now(None)));
        }

        #[test]
        fn set_orders_42_b_ex_60_20_seconds_passed() {
            assert!(!changed(
                &key_records(Some(key_fingerprint_of("b", 60_000.0, RECORDED_AT))),
                &keys_now(Some(key_fingerprint_of("b", 40_000.0, RECORDED_AT + 20_000.0)))
            ));
        }

        #[test]
        fn del_orders_42_then_set_orders_42_z() {
            assert!(changed(&key_records(None), &keys_now(Some(key_fingerprint_of("z", -1.0, RECORDED_AT)))));
        }

        #[test]
        fn asks_undo_all_or_undo_unchanged_only_for_an_update_many_of_3_of_which_1_changed_since() {
            let records = OperationRecords::Documents {
                docs: (1..=3)
                    .map(|id| DocumentRecord {
                        id: json!(id),
                        before: Some(json!({ "_id": id })),
                        after: Some(format!("sha-{id}")),
                    })
                    .collect(),
            };
            let current = Current::Documents {
                docs: (1..=3)
                    .map(|id| DocumentNow {
                        id: json!(id),
                        document: json!({ "_id": id }),
                        fingerprint: if id == 2 { "sha-x".into() } else { format!("sha-{id}") },
                    })
                    .collect(),
            };
            let found = changed_since(&records, &current);
            assert_eq!(found.question, UndoQuestion::AllOrUnchanged);
            assert_eq!(
                found.line.as_deref(),
                Some("1 of them changed after the operation: undoing overwrites those changes too.")
            );
        }

        #[test]
        fn confirms_with_undo_anyway_the_undo_of_a_deletion_of_a_document_someone_inserted_again() {
            let found = changed_since(&documents(None), &now(Some("sha-other")));
            assert_eq!(found.question, UndoQuestion::None);
            assert_eq!(
                found.line.as_deref(),
                Some("The document changed after the operation: undoing overwrites those changes too.")
            );
            assert_eq!(undo_button(&found, None), "Undo anyway");
        }

        #[test]
        fn confirms_with_undo_anyway_the_undo_of_del_orders_42_after_someone_set_the_key_again() {
            let found = changed_since(&key_records(None), &keys_now(Some(key_fingerprint_of("z", -1.0, RECORDED_AT))));
            assert_eq!(
                found.line.as_deref(),
                Some("The key changed after the operation: undoing overwrites those changes too.")
            );
            assert_eq!(undo_button(&found, None), "Undo anyway");
        }
    }
}
