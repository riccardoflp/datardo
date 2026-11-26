//! Ported from `src/features/undo/details.ts`
//! Feature: undo.details — expanding a row of the **Undo history** page shows, for each document or key of the
//! operation, how it is now and how it will be after the undo.

use super::changed_since::{DocumentNow, KeyNow, Now, RecordKey, changed_since, now_by_record};
use super::reads::operation::{OPERATION_READ, OperationRead, operation_args, operation_read_of};
use super::state::history::{entry_by_id, undo_of};
use super::text::{details_text, revert_text};
use super::types::{
    DocumentRecord, KeyImage, KeyRecord, UndoEntry, base64_bytes, entry_engine, fields_of, key_name_text, operation_id,
    same_value_key, unit_of,
};
use crate::task::show::size_text;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply, refuse};
use datardo_shared::js::{js_keys, math_round};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::state::connections::saved_connection;
use std::collections::HashSet;

pub use datardo_shared::state::undo::{DetailItem, DetailsBox, FieldRow, KeyCell, KeyCells};

/// At most 100 documents or keys are shown.
pub const DETAILS_SHOWN: usize = 100;

/// The box while the reads run.
#[must_use]
pub fn loading_box() -> DetailsBox {
    DetailsBox::Loading { text: details_text::LOADING.to_owned() }
}

/// Feature: undo.details. `args.operation` is the operation; the refusals are shown in the box.
///
/// # Errors
/// Never.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let entry = fields_of(args)
        .get("operation")
        .and_then(Json::as_str)
        .and_then(|id| entry_by_id(undo_of(&context.state), &operation_id(id)));
    let Some(entry) = entry else {
        return Ok(ReadStart::Outcome(refuse("undo.details/gone", revert_text::GONE)));
    };
    if entry.undone.is_some() {
        return Ok(ReadStart::Outcome(refuse("undo.details/already-undone", revert_text::ALREADY_UNDONE)));
    }
    if saved_connection(&context.state.connections, &entry.connection).is_none() {
        return Ok(ReadStart::Outcome(refuse(
            "undo.details/no-connection",
            revert_text::no_connection(&entry.connection_name),
        )));
    }
    #[allow(clippy::cast_precision_loss)]
    let first = DETAILS_SHOWN as f64;
    Ok(ReadStart::Request(ReadRequest::App {
        action: OPERATION_READ.to_owned(),
        args: operation_args(&entry.id, Some(first)),
    }))
}

/// Feature: undo.details. The file's first 100 records and how they are now, as an [`OperationRead`] in JSON;
/// `null` when the answer is not one.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let reply = replies.first().map_or(Json::Null, Reply::to_json);
    Ok(operation_read_of(&reply).map_or(Json::Null, |read| to_json(&read)))
}

/// The read `undo.details`.
pub const DETAILS: ReadFeature = ReadFeature { id: "undo.details", request, parse, after: None };

/// The fields of a value that is a document: an object whose keys do not start with `$`.
fn plain_document(value: &Json) -> Option<&JsonObject> {
    match value {
        Json::Object(fields) if !fields.keys().any(|key| key.starts_with('$')) => Some(fields),
        _ => None,
    }
}

/// The fields of two documents compared in order and by type, nested documents by their paths.
#[must_use]
pub fn field_rows(now: &Json, after: &Json, path: &str) -> Vec<FieldRow> {
    let (Some(now), Some(after)) = (plain_document(now), plain_document(after)) else {
        return vec![];
    };
    let mut fields: Vec<&String> = Vec::new();
    for field in js_keys(now).into_iter().chain(js_keys(after)) {
        if !fields.contains(&field) {
            fields.push(field);
        }
    }
    fields
        .into_iter()
        .flat_map(|field| {
            let name = if path.is_empty() { field.clone() } else { format!("{path}.{field}") };
            let left = now.get(field);
            let right = after.get(field);
            if let (Some(left), Some(right)) = (left, right)
                && plain_document(left).is_some()
                && plain_document(right).is_some()
            {
                return field_rows(left, right, &name);
            }
            if left.map(same_value_key) == right.map(same_value_key) {
                return vec![];
            }
            vec![row(name, left, right)]
        })
        .collect()
}

fn row(field: String, now: Option<&Json>, after: Option<&Json>) -> FieldRow {
    let text = |value: Option<&Json>| {
        value.map_or_else(|| details_text::MISSING.to_owned(), |value| mongosh_value(value, WHOLE_VALUE))
    };
    FieldRow {
        field,
        now: text(now),
        after: text(after),
        now_tooltip: now.is_none().then(|| details_text::MISSING_NOW.to_owned()),
        after_tooltip: after.is_none().then(|| details_text::MISSING_AFTER.to_owned()),
    }
}

fn document_what(record: &DocumentRecord) -> &'static str {
    if record.before.is_none() {
        return details_text::INSERTED;
    }
    if record.after.is_none() { details_text::DELETED } else { details_text::UPDATED }
}

fn document_item(record: &DocumentRecord, now: Option<&DocumentNow>, changed: bool) -> DetailItem {
    let current = now.map(|now| &now.document);
    let note = match (&record.before, current) {
        (None, None) => Some(details_text::ALREADY_DELETED),
        (None, Some(_)) => None,
        (Some(before), Some(current)) if same_value_key(current) == same_value_key(before) => {
            Some(details_text::ALREADY_AS_IT_WAS)
        }
        (Some(_), _) => None,
    };
    let fields = match (current, &record.before) {
        (None, None) => vec![],
        (Some(current), Some(before)) => field_rows(current, before, ""),
        (current, before) => vec![row(details_text::WHOLE_DOCUMENT.to_owned(), current, before.as_ref())],
    };
    DetailItem {
        name: mongosh_value(&record.id, WHOLE_VALUE),
        what: document_what(record).to_owned(),
        changed_since: changed,
        note: note.map(str::to_owned),
        fields: Some(fields),
        key: None,
    }
}

/// The side of a key's cell: now, or after the undo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeySide {
    /// Now.
    Now,
    /// After the undo.
    After,
}

/// `string · 1.2 KB · no expiry`, or `—` for a key missing on that side.
#[must_use]
pub fn key_cell(image: Option<&KeyImage>, side: KeySide) -> KeyCell {
    let Some(image) = image else {
        return KeyCell {
            text: details_text::MISSING.to_owned(),
            tooltip: Some(
                match side {
                    KeySide::Now => details_text::MISSING_NOW,
                    KeySide::After => details_text::MISSING_AFTER,
                }
                .to_owned(),
            ),
        };
    };
    let expiry = if image.pttl < 0.0 {
        details_text::NO_EXPIRY.to_owned()
    } else {
        details_text::expires_in(math_round(image.pttl / 1000.0))
    };
    KeyCell { text: format!("{} · {} · {expiry}", image.type_, size_text(base64_bytes(&image.dump))), tooltip: None }
}

fn key_what(record: &KeyRecord) -> &'static str {
    if record.before.is_none() {
        return details_text::CREATED;
    }
    if record.after.is_none() { details_text::DELETED_KEY } else { details_text::CHANGED }
}

fn key_item(record: &KeyRecord, now: Option<&KeyNow>, changed: bool) -> DetailItem {
    let as_it_was = match (&record.before, now) {
        (Some(before), Some(now)) => now.image.dump == before.dump && (now.image.pttl < 0.0) == (before.pttl < 0.0),
        _ => false,
    };
    let note = if record.before.is_none() && now.is_none() {
        Some(details_text::ALREADY_DELETED)
    } else if as_it_was {
        Some(details_text::ALREADY_AS_IT_WAS)
    } else {
        None
    };
    DetailItem {
        name: key_name_text(&record.key),
        what: key_what(record).to_owned(),
        changed_since: changed,
        note: note.map(str::to_owned),
        fields: None,
        key: Some(KeyCells {
            now: key_cell(now.map(|now| &now.image), KeySide::Now),
            after: key_cell(record.before.as_ref(), KeySide::After),
        }),
    }
}

/// What the expanded row shows from the read: the documents or keys, what the undo does to each, what changed since.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn details_box(entry: &UndoEntry, read: Option<&OperationRead>) -> DetailsBox {
    let Some(read) = read else {
        return loading_box();
    };
    let OperationRead::Read { records, total, current } = read else {
        return DetailsBox::Refused { text: revert_text::GONE.to_owned() };
    };
    let unit = unit_of(entry_engine(entry));
    let found = changed_since(records, current);
    let changed: HashSet<&String> = found.changed.iter().collect();
    let now = now_by_record(current);
    let items: Vec<DetailItem> = match records {
        super::types::OperationRecords::Documents { docs } => docs
            .iter()
            .take(DETAILS_SHOWN)
            .map(|record| {
                let key = record.record_key();
                let found = match now.get(&key) {
                    Some(Now::Document(found)) => Some(*found),
                    _ => None,
                };
                document_item(record, found, changed.contains(&key))
            })
            .collect(),
        super::types::OperationRecords::Keys { keys } => keys
            .iter()
            .take(DETAILS_SHOWN)
            .map(|record| {
                let key = record.record_key();
                let found = match now.get(&key) {
                    Some(Now::Key(found)) => Some(*found),
                    _ => None,
                };
                key_item(record, found, changed.contains(&key))
            })
            .collect(),
    };
    let shown = items.len() as f64;
    DetailsBox::Shown {
        first: (*total > shown).then(|| details_text::first_of(shown, *total, unit)),
        changed: (!changed.is_empty()).then(|| details_text::some_changed(changed.len() as f64, unit)),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::changed_since::Current;
    use crate::undo::testing::{
        NOW, app_state_with, assert_json, assert_match, cache, context_of, entry, key_entry, local, undo_with,
    };
    use crate::undo::types::{KeyFingerprint, OperationRecords, fingerprint};
    use datardo_shared::connection::ConnectionView;
    use datardo_shared::state::undo::UndoState;
    use datardo_shared::target::Target;
    use serde_json::json;

    const KEY: &str = "b3JkZXJzOjQy";

    #[allow(clippy::cast_precision_loss)]
    fn read(records: OperationRecords, current: Current, total: Option<f64>) -> OperationRead {
        let count = match &records {
            OperationRecords::Documents { docs } => docs.len(),
            OperationRecords::Keys { keys } => keys.len(),
        };
        OperationRead::Read { records, total: total.unwrap_or(count as f64), current }
    }

    fn doc(id: i64, before: Option<Json>, after: Option<&str>) -> DocumentRecord {
        DocumentRecord { id: json!(id), before, after: after.map(fingerprint) }
    }

    fn items(details: &DetailsBox) -> &[DetailItem] {
        match details {
            DetailsBox::Shown { items, .. } => items,
            _ => panic!("not shown"),
        }
    }

    fn requested(undo: UndoState, connections: &[ConnectionView]) -> Json {
        let context = context_of("undo.details", app_state_with(undo, connections), NOW, Target::App);
        match request(&context, &json!({ "operation": "op-1" })).unwrap() {
            ReadStart::Outcome(outcome) => to_json(&outcome),
            ReadStart::Request(request) => to_json(&request),
        }
    }

    mod undo_details {
        use super::*;

        #[test]
        fn shows_at_most_100_and_says_how_many_there_are() {
            let docs = (0..100).map(|index| doc(index, Some(json!({ "_id": index })), Some(&format!("sha-{index}"))));
            let details = details_box(
                &entry(&json!({})),
                Some(&read(
                    OperationRecords::Documents { docs: docs.collect() },
                    Current::Documents { docs: vec![] },
                    Some(2500.0),
                )),
            );
            assert_match(&details, &json!({ "kind": "shown", "first": "First 100 of 2,500 documents." }));
            let keys = details_box(
                &key_entry(&json!({})),
                Some(&read(
                    OperationRecords::Keys { keys: vec![KeyRecord { key: KEY.into(), before: None, after: None }] },
                    Current::Keys { keys: vec![] },
                    Some(2500.0),
                )),
            );
            assert_match(&keys, &json!({ "first": "First 1 of 2,500 keys." }));
        }

        #[test]
        fn shows_each_document_by_its_id_and_what_the_operation_did_and_marks_one_changed_since() {
            let records = OperationRecords::Documents {
                docs: vec![
                    doc(1, None, Some("sha-1")),
                    doc(2, Some(json!({ "_id": 2, "a": 1 })), Some("sha-2")),
                    doc(3, Some(json!({ "_id": 3, "a": 1 })), None),
                ],
            };
            let current = Current::Documents {
                docs: vec![
                    DocumentNow {
                        id: json!(1),
                        document: json!({ "_id": 1, "a": 1 }),
                        fingerprint: fingerprint("sha-1"),
                    },
                    DocumentNow {
                        id: json!(2),
                        document: json!({ "_id": 2, "a": 2 }),
                        fingerprint: fingerprint("sha-2-since"),
                    },
                ],
            };
            let details = details_box(&entry(&json!({})), Some(&read(records, current, None)));
            let rows: Vec<(&str, &str, bool)> = items(&details)
                .iter()
                .map(|item| (item.name.as_str(), item.what.as_str(), item.changed_since))
                .collect();
            assert_eq!(
                rows,
                [
                    ("1", "inserted: the undo deletes it", false),
                    ("2", "updated: the undo restores it", true),
                    ("3", "deleted: the undo inserts it again", false),
                ]
            );
            let DetailsBox::Shown { changed, .. } = &details else { panic!("not shown") };
            assert_eq!(
                changed.as_deref(),
                Some("1 document changed after the operation: undoing overwrites those changes too.")
            );
        }

        #[test]
        fn shows_each_key_and_what_the_operation_did() {
            let image = || KeyImage { dump: "AAEC".into(), pttl: -1.0, type_: "string".into() };
            let records = OperationRecords::Keys {
                keys: vec![
                    KeyRecord {
                        key: KEY.into(),
                        before: None,
                        after: Some(KeyFingerprint { sha1: fingerprint("x"), expires_at: None }),
                    },
                    KeyRecord {
                        key: "YQ==".into(),
                        before: Some(image()),
                        after: Some(KeyFingerprint { sha1: fingerprint("y"), expires_at: None }),
                    },
                    KeyRecord { key: "Yg==".into(), before: Some(image()), after: None },
                ],
            };
            let details =
                details_box(&key_entry(&json!({})), Some(&read(records, Current::Keys { keys: vec![] }, None)));
            let rows: Vec<(&str, &str)> =
                items(&details).iter().map(|item| (item.name.as_str(), item.what.as_str())).collect();
            assert_eq!(
                rows,
                [
                    ("orders:42", "created: the undo deletes it"),
                    ("a", "changed: the undo restores it"),
                    ("b", "deleted: the undo creates it again"),
                ]
            );
        }

        #[test]
        fn compares_the_fields_by_type_with_for_a_value_missing_on_one_side_and_a_missing_document_as_one_row() {
            let rows = field_rows(
                &json!({ "_id": 1, "n": { "$numberInt": "1" }, "gone": 1 }),
                &json!({ "_id": 1, "n": { "$numberDouble": "1.0" }, "back": 2 }),
                "",
            );
            assert_eq!(rows.len(), 3);
            assert_eq!(rows[0].field, "n");
            assert_eq!((rows[0].now_tooltip.as_ref(), rows[0].after_tooltip.as_ref()), (None, None));
            assert_json(
                &rows[1],
                &json!({ "field": "gone", "now": "1", "after": "—", "afterTooltip": "Missing after the undo" }),
            );
            assert_json(&rows[2], &json!({ "field": "back", "now": "—", "after": "2", "nowTooltip": "Missing now" }));
            let details = details_box(
                &entry(&json!({})),
                Some(&read(
                    OperationRecords::Documents { docs: vec![doc(3, Some(json!({ "_id": 3 })), None)] },
                    Current::Documents { docs: vec![] },
                    None,
                )),
            );
            assert_json(
                &items(&details)[0].fields,
                &json!([{ "field": "(document)", "now": "—", "after": "{ _id: 3 }", "nowTooltip": "Missing now" }]),
            );
        }

        #[test]
        fn shows_a_key_as_its_type_the_size_of_its_dump_and_its_expiry_never_its_value() {
            let image = KeyImage { dump: "A".repeat(1640), pttl: -1.0, type_: "string".into() };
            assert_json(&key_cell(Some(&image), KeySide::Now), &json!({ "text": "string · 1.2 KB · no expiry" }));
            assert_json(&key_cell(None, KeySide::After), &json!({ "text": "—", "tooltip": "Missing after the undo" }));
        }

        #[test]
        fn says_a_document_already_as_the_undo_leaves_it_or_an_insert_already_deleted() {
            let records = OperationRecords::Documents {
                docs: vec![doc(2, Some(json!({ "_id": 2, "a": 1 })), Some("sha-2")), doc(1, None, Some("sha-1"))],
            };
            let current = Current::Documents {
                docs: vec![DocumentNow {
                    id: json!(2),
                    document: json!({ "_id": 2, "a": 1 }),
                    fingerprint: fingerprint("sha-old"),
                }],
            };
            let details = details_box(&entry(&json!({})), Some(&read(records, current, None)));
            let notes: Vec<Option<&str>> = items(&details).iter().map(|item| item.note.as_deref()).collect();
            assert_eq!(notes, [Some("Already as it was: the undo changes nothing."), Some("Already deleted.")]);
        }

        #[test]
        fn says_loading_while_the_reads_run_and_shows_a_refusal_in_the_box() {
            assert_eq!(details_box(&entry(&json!({})), None), loading_box());
            assert_match(&loading_box(), &json!({ "text": "Loading…" }));
            let all = [local(), cache()];
            assert_match(
                &requested(undo_with(vec![]), &all),
                &json!({ "kind": "refuse", "code": "undo.details/gone" }),
            );
            assert_match(
                &requested(undo_with(vec![entry(&json!({ "undone": 1 }))]), &all),
                &json!({ "kind": "refuse", "code": "undo.details/already-undone" }),
            );
            assert_match(
                &requested(undo_with(vec![entry(&json!({}))]), &[cache()]),
                &json!({ "kind": "refuse", "code": "undo.details/no-connection" }),
            );
            assert_eq!(
                requested(undo_with(vec![entry(&json!({}))]), &all),
                json!({ "kind": "app", "action": OPERATION_READ, "args": { "operation": "op-1", "first": 100 } })
            );
        }
    }
}
