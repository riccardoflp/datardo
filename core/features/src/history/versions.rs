//! Ported from `src/features/history/versions.ts`
//! Feature: history.versions
//!
//! Rebuilds the document as it was after each write, from the writes read and the document as it is now. Each version is
//! rebuilt forwards from the last insert, replacement, delete or drop when there is one, and otherwise backwards from
//! the current document, with the values the oplog does not tell left unknown. A stretch rebuilt forwards that
//! disagrees with what is known backwards is dropped whole, and the result reports a conflict.

use super::diff::version_diff;
use super::rebuild::backwards::revert_update;
use super::rebuild::forwards::apply_update;
use super::text::mismatch_text;
use super::types::{
    DocumentHistory, DocumentVersion, DocumentWrite, KnownDocument, VersionDocument, VersionState, WriteKind, in_order,
    is_sub_document, is_unknown, joined_path, key_of, write_kind,
};
use super::update_changes::update_changes;
use datardo_shared::js::{js_entries, json_text};
use datardo_shared::json::{Json, JsonObject};
use std::collections::BTreeSet;

/// A state rebuilt forwards, with the number of the stretch it belongs to.
#[derive(Clone)]
struct Forward {
    state: KnownDocument,
    stretch: usize,
}

impl Forward {
    fn unknown(stretch: usize) -> Self {
        Self { state: KnownDocument::Unknown, stretch }
    }
}

/// The field paths of the unknown values of a value: `status`, `items.1`, or `(document)` for the whole.
#[must_use]
pub fn unknown_paths(value: &Json, path: &str) -> Vec<String> {
    if is_unknown(Some(value)) {
        return vec![if path.is_empty() { "(document)".to_owned() } else { path.to_owned() }];
    }
    match value {
        Json::Array(items) => items
            .iter()
            .enumerate()
            .flat_map(|(index, item)| unknown_paths(item, &joined_path(path, &index.to_string())))
            .collect(),
        Json::Object(object) if is_sub_document(Some(value)) => js_entries(object)
            .into_iter()
            .flat_map(|(key, item)| unknown_paths(item, &joined_path(path, key)))
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether an exact value fits a partial one: equal where known; an unknown value is anything, or missing.
fn agrees(exact: &Json, partial: &Json) -> bool {
    if is_unknown(Some(partial)) {
        return true;
    }
    if let Json::Array(partial) = partial {
        return matches!(exact, Json::Array(exact) if array_agrees(exact, partial));
    }
    if let Json::Object(partial_object) = partial
        && is_sub_document(Some(partial))
    {
        return match exact {
            Json::Object(exact_object) if is_sub_document(Some(exact)) => document_agrees(exact_object, partial_object),
            _ => false,
        };
    }
    json_text(exact) == json_text(partial)
}

fn array_agrees(exact: &[Json], partial: &[Json]) -> bool {
    let mut known = partial.len();
    while known > 0 && is_unknown(partial.get(known - 1)) {
        known -= 1;
    }
    exact.len() >= known
        && exact.len() <= partial.len()
        && exact.iter().zip(partial).all(|(item, other)| agrees(item, other))
}

fn document_agrees(exact: &JsonObject, partial: &JsonObject) -> bool {
    for (key, value) in js_entries(partial) {
        let fits = match exact.get(key.as_str()) {
            Some(item) => agrees(item, value),
            None => is_unknown(Some(value)),
        };
        if !fits {
            return false;
        }
    }
    exact.keys().all(|key| partial.contains_key(key))
}

/// A replacement's document: `o`, with the `_id` of `o2` when `o` has none.
fn replacement_of(write: &DocumentWrite) -> JsonObject {
    let id = write.o2.as_ref().and_then(|o2| o2.get("_id"));
    match id {
        Some(id) if !write.o.contains_key("_id") => {
            let mut document = JsonObject::new();
            document.insert("_id".to_owned(), id.clone());
            for (key, value) in &write.o {
                document.insert(key.clone(), value.clone());
            }
            document
        }
        _ => write.o.clone(),
    }
}

/// The state after one write, going forwards from the state before it, and why it did not fit when it did not.
fn forward_step(before: &Forward, write: &DocumentWrite, next: usize) -> (Forward, Option<String>) {
    let state = |state: KnownDocument| Forward { state, stretch: next };
    match write_kind(write) {
        WriteKind::Insert => (state(KnownDocument::Document { document: write.o.clone() }), None),
        WriteKind::Replace => (state(KnownDocument::Document { document: replacement_of(write) }), None),
        WriteKind::Delete | WriteKind::Drop => (state(KnownDocument::Absent), None),
        WriteKind::Renamed => (state(KnownDocument::Unknown), None),
        WriteKind::Update => update_forwards(before, write, next),
    }
}

fn update_forwards(before: &Forward, write: &DocumentWrite, next: usize) -> (Forward, Option<String>) {
    match &before.state {
        KnownDocument::Absent => (Forward::unknown(next), Some(mismatch_text::UPDATE_AFTER_DELETE.to_owned())),
        KnownDocument::Unknown => (Forward::unknown(next), None),
        KnownDocument::Document { document } => match apply_update(document, &write.o) {
            Ok(document) => (Forward { state: KnownDocument::Document { document }, stretch: before.stretch }, None),
            Err(mismatch) => (Forward::unknown(next), Some(mismatch.message)),
        },
    }
}

/// Forwards: unknown before the oldest write; each insert, replacement, delete or drop starts a stretch.
fn forwards(writes: &[DocumentWrite]) -> (Vec<Forward>, Vec<Option<String>>) {
    let mut states = vec![Forward::unknown(0)];
    let mut mismatches = vec![None];
    for write in writes {
        let before = states.last().cloned().unwrap_or_else(|| Forward::unknown(0));
        let (state, mismatch) = forward_step(&before, write, states.len());
        states.push(state);
        mismatches.push(mismatch);
    }
    (states, mismatches)
}

/// The state before one write, going back from the state after it.
fn backward_step(after: &KnownDocument, write: &DocumentWrite) -> KnownDocument {
    let kind = write_kind(write);
    if kind == WriteKind::Insert {
        return KnownDocument::Absent;
    }
    match after {
        KnownDocument::Document { document } if kind == WriteKind::Update => match revert_update(document, &write.o) {
            Ok(document) => KnownDocument::Document { document },
            Err(_) => KnownDocument::Unknown,
        },
        _ => KnownDocument::Unknown,
    }
}

/// Backwards from the current document: the state after each write, the last one first.
fn backwards(writes: &[DocumentWrite], current: Option<&JsonObject>) -> Vec<KnownDocument> {
    let mut states = vec![KnownDocument::Unknown; writes.len() + 1];
    let mut after =
        current.map_or(KnownDocument::Absent, |document| KnownDocument::Document { document: document.clone() });
    for index in (0..=writes.len()).rev() {
        let before = match index.checked_sub(1).and_then(|previous| writes.get(previous)) {
            Some(write) => backward_step(&after, write),
            None => KnownDocument::Unknown,
        };
        if let Some(slot) = states.get_mut(index) {
            *slot = std::mem::replace(&mut after, before);
        }
    }
    states
}

/// The stretches rebuilt forwards that disagree with what is known backwards at some point.
fn wrong_stretches(forward: &[Forward], backward: &[KnownDocument]) -> BTreeSet<usize> {
    let mut wrong = BTreeSet::new();
    for (index, state) in forward.iter().enumerate() {
        let Some(known) = backward.get(index) else {
            continue;
        };
        let differs = match (&state.state, known) {
            (KnownDocument::Unknown, _) | (_, KnownDocument::Unknown) => continue,
            (KnownDocument::Document { document }, KnownDocument::Document { document: known }) => {
                !agrees(&Json::Object(document.clone()), &Json::Object(known.clone()))
            }
            (KnownDocument::Absent, KnownDocument::Absent) => false,
            _ => true,
        };
        if differs {
            wrong.insert(state.stretch);
        }
    }
    wrong
}

/// What is shown of a state: its state name, its document and its unknown field paths.
#[must_use]
pub fn version_document(state: &KnownDocument) -> VersionDocument {
    match state {
        KnownDocument::Absent => VersionDocument { state: VersionState::Absent, document: None, unknown: None },
        KnownDocument::Unknown => VersionDocument { state: VersionState::Unknown, document: None, unknown: None },
        KnownDocument::Document { document } => {
            let unknown = unknown_paths(&Json::Object(document.clone()), "");
            if unknown.is_empty() {
                VersionDocument { state: VersionState::Exact, document: Some(document.clone()), unknown: None }
            } else {
                VersionDocument {
                    state: VersionState::Partial,
                    document: Some(document.clone()),
                    unknown: Some(unknown),
                }
            }
        }
    }
}

fn version_of(
    write: &DocumentWrite,
    before: &KnownDocument,
    after: &KnownDocument,
    mismatch: Option<String>,
) -> DocumentVersion {
    let kind = write_kind(write);
    let changes = if kind == WriteKind::Update { update_changes(&write.o) } else { None };
    let shown = version_document(after);
    DocumentVersion {
        state: shown.state,
        document: shown.document,
        unknown: shown.unknown,
        write: write.clone(),
        kind,
        key: key_of(write),
        changes,
        diff: version_diff(before, after),
        mismatch,
    }
}

/// Feature: history.versions — the versions, oldest first, from the writes in any order and the document as it is now
/// (`None` when it does not exist), as canonical Extended JSON.
#[must_use]
pub fn document_history(writes: &[DocumentWrite], current: Option<&JsonObject>) -> DocumentHistory {
    let ordered = in_order(writes);
    let (forward, mismatches) = forwards(&ordered);
    let backward = backwards(&ordered, current);
    let wrong = wrong_stretches(&forward, &backward);
    let states: Vec<KnownDocument> = forward
        .iter()
        .enumerate()
        .map(|(index, state)| {
            if state.state != KnownDocument::Unknown && !wrong.contains(&state.stretch) {
                state.state.clone()
            } else {
                backward.get(index).cloned().unwrap_or(KnownDocument::Unknown)
            }
        })
        .collect();
    let unknown = KnownDocument::Unknown;
    let versions = ordered
        .iter()
        .enumerate()
        .map(|(index, write)| {
            version_of(
                write,
                states.get(index).unwrap_or(&unknown),
                states.get(index + 1).unwrap_or(&unknown),
                mismatches.get(index + 1).cloned().flatten(),
            )
        })
        .collect();
    DocumentHistory {
        versions,
        before: version_document(states.first().unwrap_or(&unknown)),
        conflict: !wrong.is_empty(),
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    mod history_versions {
        use super::super::*;
        use crate::history::testing::{recorded_id, recorded_writes, write};
        use crate::history::types::Op;
        use serde_json::json;

        fn int(value: i64) -> Json {
            json!({ "$numberInt": value.to_string() })
        }

        fn object(value: Json) -> JsonObject {
            value.as_object().cloned().unwrap_or_default()
        }

        #[test]
        fn rebuilds_every_version_from_the_insert_all_exact_the_last_no_document() {
            let history = document_history(&recorded_writes(), None);
            use VersionState::{Absent, Exact};
            assert_eq!(
                history.versions.iter().map(|each| each.state).collect::<Vec<_>>(),
                vec![Exact, Exact, Exact, Exact, Exact, Exact, Absent]
            );
            assert_eq!(history.before.state, Absent);
            assert!(!history.conflict);
            let paid = history.versions[1].document.as_ref().unwrap();
            assert_eq!(paid.get("status"), Some(&json!("paid")));
            assert!(!paid.contains_key("note"));
            let items = history.versions[3].document.as_ref().unwrap().get("items").unwrap();
            assert_eq!(items.as_array().map(Vec::len), Some(2));
            assert_eq!(
                history.versions[4].document,
                Some(object(json!({ "_id": recorded_id(), "status": "replaced", "qty": { "$numberDouble": "1.0" } })))
            );
        }

        #[test]
        fn marks_partial_the_versions_before_the_replacement_when_the_insert_is_no_longer_in_the_oplog() {
            let writes: Vec<DocumentWrite> =
                recorded_writes().into_iter().filter(|each| each.op != Op::Insert && each.op != Op::Delete).collect();
            let current =
                object(json!({ "_id": recorded_id(), "status": "shipped", "qty": { "$numberDouble": "1.0" } }));
            let history = document_history(&writes, Some(&current));
            let states: Vec<VersionState> = history.versions.iter().map(|each| each.state).collect();
            assert_eq!(&states[states.len() - 2..], &[VersionState::Exact, VersionState::Exact]);
            assert!(states[..3].iter().all(|state| matches!(state, VersionState::Partial | VersionState::Unknown)));
        }

        #[test]
        fn says_why_an_update_does_not_fit_the_version_before() {
            let writes = vec![
                write(json!({ "t": 1, "op": "i", "o": { "_id": int(7), "a": int(1) } })),
                write(json!({ "t": 2, "op": "d", "o": { "_id": int(7) } })),
                write(
                    json!({ "t": 3, "op": "u", "o": { "$v": int(2), "diff": { "u": { "a": int(2) } } }, "o2": { "_id": int(7) } }),
                ),
            ];
            assert_eq!(
                document_history(&writes, None).versions[2].mismatch.as_deref(),
                Some("An update of a document that was deleted")
            );
        }

        #[test]
        fn keeps_the_fields_named_proto_constructor_and_to_string_inside_the_document() {
            let set = json!({ "$set": { "__proto__.polluted": "x", "constructor.prototype.polluted": "y" } });
            let after = object(json!({
                "_id": int(1), "__proto__": { "polluted": "x" }, "constructor": { "prototype": { "polluted": "y" } }
            }));
            let writes = vec![
                write(json!({ "t": 1, "op": "i", "o": { "_id": int(1) } })),
                write(json!({ "t": 2, "op": "u", "o": set, "o2": { "_id": int(1) } })),
            ];
            let history = document_history(&writes, Some(&after));
            assert_eq!(history.versions[1].state, VersionState::Exact);
            assert_eq!(history.versions[1].document, Some(after));

            let before = object(json!({ "_id": int(1), "__proto__": { "p": int(1) }, "toString": int(2) }));
            let after = object(json!({ "_id": int(1), "__proto__": { "p": int(2) }, "constructor": int(3) }));
            let diff = json!({ "s__proto__": { "u": { "p": int(2) } }, "d": { "toString": false }, "i": { "constructor": int(3) } });
            let update =
                write(json!({ "t": 2, "op": "u", "o": { "$v": int(2), "diff": diff }, "o2": { "_id": int(1) } }));
            let insert = write(json!({ "t": 1, "op": "i", "o": before }));
            let forwards = document_history(&[insert, update.clone()], Some(&after));
            assert_eq!(forwards.versions[1].document, Some(after.clone()));
            let backwards = document_history(std::slice::from_ref(&update), Some(&after));
            assert!(backwards.before.unknown.unwrap_or_default().contains(&"__proto__.p".to_owned()));
            let inside = json!({ "$v": int(2), "diff": { "s__proto__": { "u": { "p": int(2) } } } });
            let writes = vec![
                write(json!({ "t": 1, "op": "i", "o": { "_id": int(1) } })),
                write(json!({ "t": 2, "op": "u", "o": inside, "o2": { "_id": int(1) } })),
            ];
            assert_eq!(
                document_history(&writes, None).versions[1].mismatch.as_deref(),
                Some("The diff changes __proto__, which the document doesn't have")
            );
        }
    }
}
