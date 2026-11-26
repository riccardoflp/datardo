//! Ported from `src/features/undo/kept.ts`
//! Feature: undo.kept — after the write, an operation keeps only what the write really changed, and counts it as
//! inserted, updated or deleted.

use super::types::{DocumentRecord, Fingerprint, KeyFingerprint, KeyImage, KeyName, KeyRecord, OperationRecords};
use datardo_shared::json::Json;
use serde::Serialize;

/// Two expiry times closer than this are the same: two reads of an untouched key are not a change (Datardo's choice).
pub const EXPIRY_TOLERANCE_MS: f64 = 1000.0;

/// A document read before and after the write, with the fingerprint of what it was before.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentCandidate {
    /// Its `_id`.
    pub id: Json,
    /// As it was before; `null` when the write inserted it.
    pub before: Option<Json>,
    /// Its fingerprint after; `null` when it no longer exists.
    pub after: Option<Fingerprint>,
    /// The fingerprint of what it was before.
    pub before_fingerprint: Option<Fingerprint>,
}

/// A key read before and after the write, with the fingerprint and expiry of what it was before.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyCandidate {
    /// Its name.
    pub key: KeyName,
    /// As it was before; `null` when the write created it.
    pub before: Option<KeyImage>,
    /// Its fingerprint after.
    pub after: Option<KeyFingerprint>,
    /// The fingerprint of what it was before.
    pub before_fingerprint: Option<KeyFingerprint>,
}

/// The records of a write before they are kept.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Candidates {
    /// Documents.
    Documents {
        /// The documents.
        docs: Vec<DocumentCandidate>,
    },
    /// Keys.
    Keys {
        /// The keys.
        keys: Vec<KeyCandidate>,
    },
}

/// What an operation keeps, and how many it inserted, updated and deleted (created, changed, deleted for keys).
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Kept {
    /// The records kept.
    pub records: OperationRecords,
    /// How many were inserted (created).
    pub inserted: u64,
    /// How many were updated (changed).
    pub updated: u64,
    /// How many were deleted.
    pub deleted: u64,
}

/// Whether two key fingerprints differ: their dumps, or their expiries by more than [`EXPIRY_TOLERANCE_MS`].
#[must_use]
pub fn keys_differ(one: Option<&KeyFingerprint>, other: Option<&KeyFingerprint>) -> bool {
    let (Some(one), Some(other)) = (one, other) else {
        return one.is_some() || other.is_some();
    };
    if one.sha1 != other.sha1 {
        return true;
    }
    match (one.expires_at, other.expires_at) {
        (Some(one), Some(other)) => (one - other).abs() > EXPIRY_TOLERANCE_MS,
        (one, other) => one.is_some() || other.is_some(),
    }
}

fn is_document_kept(record: &DocumentCandidate) -> bool {
    if record.before.is_none() { record.after.is_some() } else { record.after != record.before_fingerprint }
}

fn is_key_kept(record: &KeyCandidate) -> bool {
    if record.before.is_none() {
        record.after.is_some()
    } else {
        keys_differ(record.before_fingerprint.as_ref(), record.after.as_ref())
    }
}

/// The numbers of the records: (inserted, updated, deleted), from whether each was there before and after.
fn counts(records: impl Iterator<Item = (bool, bool)> + Clone) -> (u64, u64, u64) {
    let count = |test: fn(&(bool, bool)) -> bool| records.clone().filter(test).count() as u64;
    (
        count(|(before, _)| !before),
        count(|(before, after)| *before && *after),
        count(|(before, after)| *before && !after),
    )
}

/// Feature: undo.kept. The records kept and their numbers; no record kept means no operation.
#[must_use]
pub fn kept_records(records: &Candidates) -> Kept {
    match records {
        Candidates::Documents { docs } => {
            let docs: Vec<DocumentRecord> = docs
                .iter()
                .filter(|each| is_document_kept(each))
                .map(|each| DocumentRecord {
                    id: each.id.clone(),
                    before: each.before.clone(),
                    after: each.after.clone(),
                })
                .collect();
            let (inserted, updated, deleted) =
                counts(docs.iter().map(|each| (each.before.is_some(), each.after.is_some())));
            Kept { records: OperationRecords::Documents { docs }, inserted, updated, deleted }
        }
        Candidates::Keys { keys } => {
            let keys: Vec<KeyRecord> = keys
                .iter()
                .filter(|each| is_key_kept(each))
                .map(|each| KeyRecord { key: each.key.clone(), before: each.before.clone(), after: each.after.clone() })
                .collect();
            let (inserted, updated, deleted) =
                counts(keys.iter().map(|each| (each.before.is_some(), each.after.is_some())));
            Kept { records: OperationRecords::Keys { keys }, inserted, updated, deleted }
        }
    }
}

/// Whether nothing is kept: the write changed nothing, and no operation is recorded.
#[must_use]
pub fn is_nothing_kept(kept: &Kept) -> bool {
    match &kept.records {
        OperationRecords::Documents { docs } => docs.is_empty(),
        OperationRecords::Keys { keys } => keys.is_empty(),
    }
}

/// The fingerprint of a key read at `read_at`: its dump's SHA-1, and when its expiry falls from its `PTTL`.
#[must_use]
pub fn key_fingerprint_of(sha1: &str, pttl: f64, read_at: f64) -> KeyFingerprint {
    KeyFingerprint { sha1: sha1.to_owned(), expires_at: (pttl >= 0.0).then_some(read_at + pttl) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const KEY: &str = "b3JkZXJzOjQy";
    const READ_AT: f64 = 1_000_000.0;

    fn image() -> KeyImage {
        KeyImage { dump: "AAEC".into(), pttl: -1.0, type_: "string".into() }
    }

    fn doc(before: Option<Json>, before_fingerprint: Option<&str>, after: Option<&str>) -> DocumentCandidate {
        DocumentCandidate {
            id: json!(1),
            before,
            before_fingerprint: before_fingerprint.map(str::to_owned),
            after: after.map(str::to_owned),
        }
    }

    fn key_of(before: Option<KeyImage>, was: Option<KeyFingerprint>, after: Option<KeyFingerprint>) -> KeyCandidate {
        KeyCandidate { key: KEY.into(), before, before_fingerprint: was, after }
    }

    fn documents_kept(docs: Vec<DocumentCandidate>) -> Kept {
        kept_records(&Candidates::Documents { docs })
    }

    fn keys_kept(keys: Vec<KeyCandidate>) -> Kept {
        kept_records(&Candidates::Keys { keys })
    }

    fn persistent(sha1: &str) -> KeyFingerprint {
        KeyFingerprint { sha1: sha1.into(), expires_at: None }
    }

    mod undo_kept {
        use super::*;

        #[test]
        fn keeps_a_document_updated_and_not_one_already_as_the_write_left_it() {
            assert_eq!(
                documents_kept(vec![doc(Some(json!({ "status": "a" })), Some("sha-a"), Some("sha-b"))]).updated,
                1
            );
            assert!(is_nothing_kept(&documents_kept(vec![doc(
                Some(json!({ "status": "a" })),
                Some("sha-a"),
                Some("sha-a")
            )])));
        }

        #[test]
        fn keeps_neither_an_insert_deleted_before_the_read_after_and_keeps_a_deletion() {
            assert!(is_nothing_kept(&documents_kept(vec![doc(None, None, None)])));
            let kept = documents_kept(vec![doc(Some(json!({ "_id": 1 })), Some("sha-a"), None)]);
            assert_eq!((kept.deleted, kept.inserted, kept.updated), (1, 0, 0));
        }

        #[test]
        fn records_3_updated_for_an_update_many_that_matches_5_and_modifies_3() {
            let docs = vec![
                doc(Some(json!({ "n": 1 })), Some("sha-1"), Some("sha-1b")),
                doc(Some(json!({ "n": 2 })), Some("sha-2"), Some("sha-2b")),
                doc(Some(json!({ "n": 3 })), Some("sha-3"), Some("sha-3b")),
                doc(Some(json!({ "n": 4 })), Some("sha-4"), Some("sha-4")),
                doc(Some(json!({ "n": 5 })), Some("sha-5"), Some("sha-5")),
            ];
            let kept = documents_kept(docs);
            assert_eq!((kept.inserted, kept.updated, kept.deleted), (0, 3, 0));
            let OperationRecords::Documents { docs } = &kept.records else { unreachable!() };
            assert_eq!(docs.len(), 3);
        }

        #[test]
        fn records_nothing_for_an_update_that_changes_nothing() {
            assert!(is_nothing_kept(&documents_kept(vec![doc(Some(json!({ "n": 1 })), Some("sha-1"), Some("sha-1"))])));
        }

        #[test]
        fn counts_a_reordered_replacement_and_an_int32_that_became_a_double_as_changes_their_bson_bytes_differ() {
            // { a: 1, b: 2 } and { b: 2, a: 1 }, or Int32 1 and Double 1, have different BSON bytes, so different SHA-1s.
            let kept = documents_kept(vec![doc(Some(json!({ "a": 1, "b": 2 })), Some("sha-ab"), Some("sha-ba"))]);
            assert_eq!(kept.updated, 1);
        }

        #[test]
        fn keeps_keys_changed_created_and_deleted_and_not_one_with_the_same_dump_and_expiry() {
            assert_eq!(keys_kept(vec![key_of(Some(image()), Some(persistent("a")), Some(persistent("b")))]).updated, 1);
            assert!(is_nothing_kept(&keys_kept(vec![key_of(
                Some(image()),
                Some(persistent("a")),
                Some(persistent("a"))
            )])));
            assert_eq!(keys_kept(vec![key_of(Some(image()), Some(persistent("a")), None)]).deleted, 1);
            assert_eq!(keys_kept(vec![key_of(None, None, Some(persistent("a")))]).inserted, 1);
        }

        #[test]
        fn keeps_a_key_whose_expiry_is_gone_or_appeared_with_the_same_dump() {
            let expiring = key_fingerprint_of("a", 60_000.0, READ_AT);
            assert_eq!(
                keys_kept(vec![key_of(Some(image()), Some(expiring.clone()), Some(persistent("a")))]).updated,
                1
            );
            assert_eq!(keys_kept(vec![key_of(Some(image()), Some(persistent("a")), Some(expiring))]).updated, 1);
        }

        #[test]
        fn records_1_changed_for_expire_on_a_persistent_key_and_nothing_for_persist_on_one_already_persistent() {
            let persistent = key_fingerprint_of("a", -1.0, READ_AT);
            let expired = key_fingerprint_of("a", 60_000.0, READ_AT + 5.0);
            assert_eq!(keys_kept(vec![key_of(Some(image()), Some(persistent.clone()), Some(expired))]).updated, 1);
            let again = key_fingerprint_of("a", -1.0, READ_AT + 5.0);
            assert!(is_nothing_kept(&keys_kept(vec![key_of(Some(image()), Some(persistent), Some(again))])));
        }

        #[test]
        fn does_not_count_two_reads_of_an_untouched_key_with_60_seconds_left_300_ms_apart_as_a_change() {
            let first = key_fingerprint_of("a", 60_000.0, READ_AT);
            let second = key_fingerprint_of("a", 59_700.0, READ_AT + 300.0);
            assert!(is_nothing_kept(&keys_kept(vec![key_of(Some(image()), Some(first), Some(second))])));
        }
    }
}
