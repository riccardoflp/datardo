//! Ported from `src/features/history/own-writes.ts`
//! Feature: history.own-writes
//!
//! Tells which writes found in the oplog were made from Datardo, by matching them with the operations of the undo
//! history that wrote the same document. The undo history (`undo.record`) gives the operations it recorded on one
//! document between two times ([`recorded_span`]), each with its title, its time and what it did to the document:
//! that is [`RecordedOperation`], the input this card takes from it.

use super::types::{DocumentVersion, WriteKind};
use datardo_shared::json::serialize_js_number;
use serde::{Deserialize, Serialize};

/// How long before a write's wall clock time an operation may have been recorded: the clocks differ.
pub const BEFORE_MS: f64 = 60_000.0;

/// How long after a write's wall clock time an operation may have been recorded: it is recorded when it starts.
pub const AFTER_MS: f64 = 300_000.0;

/// What an operation of the undo history did to the document.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordedChange {
    /// It inserted it.
    Inserted,
    /// It updated it.
    Updated,
    /// It deleted it.
    Deleted,
}

/// An operation of the undo history on one document, as the undo history gives it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RecordedOperation {
    /// Its title in the undo history: *Edit qty of 1*.
    pub title: String,
    /// When it was recorded, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// What it did.
    pub did: RecordedChange,
}

/// The times to ask the undo history for.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct RecordedSpan {
    /// From, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub from: f64,
    /// To, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub to: f64,
}

/// What an operation must have done to match a write of each kind; drops and renames never match.
fn expected(kind: WriteKind) -> Option<RecordedChange> {
    match kind {
        WriteKind::Insert => Some(RecordedChange::Inserted),
        WriteKind::Update | WriteKind::Replace => Some(RecordedChange::Updated),
        WriteKind::Delete => Some(RecordedChange::Deleted),
        WriteKind::Drop | WriteKind::Renamed => None,
    }
}

/// The versions that can be Datardo's: with a wall clock time, and not a drop or a rename.
fn timed_versions(versions: &[DocumentVersion]) -> Vec<&DocumentVersion> {
    versions.iter().filter(|version| version.write.wall.is_some() && expected(version.kind).is_some()).collect()
}

/// The times to ask the undo history for: from 60 seconds before the oldest wall clock time of the versions to 300
/// seconds after the newest; `None` when no version can be Datardo's.
#[must_use]
pub fn recorded_span(versions: &[DocumentVersion]) -> Option<RecordedSpan> {
    let times: Vec<f64> = timed_versions(versions).iter().map(|version| version.write.wall.unwrap_or(0.0)).collect();
    if times.is_empty() {
        return None;
    }
    let from = times.iter().copied().fold(f64::INFINITY, f64::min);
    let to = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Some(RecordedSpan { from: from - BEFORE_MS, to: to + AFTER_MS })
}

/// The nearest operation in time that did what the version's write did, within its bounds.
fn nearest(version: &DocumentVersion, left: &[RecordedOperation]) -> Option<usize> {
    let wall = version.write.wall.unwrap_or(0.0);
    let mut best: Option<usize> = None;
    for (index, operation) in left.iter().enumerate() {
        let fits = Some(operation.did) == expected(version.kind)
            && operation.time >= wall - BEFORE_MS
            && operation.time <= wall + AFTER_MS;
        let closer = best.is_none_or(|best| (operation.time - wall).abs() < (left[best].time - wall).abs());
        if fits && closer {
            best = Some(index);
        }
    }
    best
}

/// Feature: history.own-writes — the title of the operation of the undo history that made each write, by the key of
/// its version (`history.versions`), in the order they were matched. The writes are taken oldest first; each takes the
/// nearest operation in time among those left, and an operation is used once. A write without a match is not
/// Datardo's, as far as it can tell.
#[must_use]
pub fn own_writes(versions: &[DocumentVersion], recorded: &[RecordedOperation]) -> Vec<(String, String)> {
    let mut titles: Vec<(String, String)> = Vec::new();
    let mut left = recorded.to_vec();
    let mut oldest_first = timed_versions(versions);
    oldest_first.sort_by(|a, b| {
        let (a, b) = (a.write.wall.unwrap_or(0.0), b.write.wall.unwrap_or(0.0));
        a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
    });
    for version in oldest_first {
        if let Some(index) = nearest(version, &left) {
            let operation = left.remove(index);
            match titles.iter_mut().find(|(key, _)| *key == version.key) {
                Some(title) => title.1 = operation.title,
                None => titles.push((version.key.clone(), operation.title)),
            }
        }
    }
    titles
}

/// The title [`own_writes`] found for the version of a key.
#[must_use]
pub fn title_of<'a>(titles: &'a [(String, String)], key: &str) -> Option<&'a str> {
    titles.iter().find(|(each, _)| each == key).map(|(_, title)| title.as_str())
}

#[cfg(test)]
mod tests {
    mod history_own_writes {
        use super::super::*;
        use crate::history::testing::recorded_writes;
        use crate::history::versions::document_history;

        #[test]
        fn matches_the_writes_with_the_operations_of_the_undo_history_nearest_in_time_that_did_the_same() {
            let history = document_history(&recorded_writes(), None);
            let update = history.versions.get(1);
            let wall = update.and_then(|update| update.write.wall).unwrap_or(0.0);
            let titles = own_writes(
                &history.versions,
                &[
                    RecordedOperation {
                        title: "Edit status of 65f1c0de".to_owned(),
                        time: wall + 2000.0,
                        did: RecordedChange::Updated,
                    },
                    RecordedOperation {
                        title: "Delete a document".to_owned(),
                        time: wall - 10.0 * 60_000.0,
                        did: RecordedChange::Deleted,
                    },
                ],
            );
            let key = update.map(|update| update.key.clone()).unwrap_or_default();
            assert_eq!(title_of(&titles, &key), Some("Edit status of 65f1c0de"));
            assert_eq!(
                titles.iter().map(|(_, title)| title.as_str()).collect::<Vec<_>>(),
                vec!["Edit status of 65f1c0de"]
            );
        }

        #[test]
        fn asks_the_undo_history_for_the_times_around_the_writes() {
            let history = document_history(&recorded_writes(), None);
            let walls: Vec<f64> = history.versions.iter().map(|each| each.write.wall.unwrap_or(0.0)).collect();
            let least = walls.iter().copied().fold(f64::INFINITY, f64::min);
            let most = walls.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            assert_eq!(
                recorded_span(&history.versions),
                Some(RecordedSpan { from: least - 60_000.0, to: most + 300_000.0 })
            );
            assert_eq!(recorded_span(&[]), None);
        }
    }
}
