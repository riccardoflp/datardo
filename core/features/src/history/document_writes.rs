//! Ported from `src/features/history/document-writes.ts`
//! Feature: history.document-writes
//!
//! Turns one oplog entry into the writes it made to one document: the entry itself, those of its `applyOps` (a
//! transaction, or one command writing several documents), or a drop or rename of the collection. The `_id` is matched
//! by its key ([`id_key`]), which is the same for the `_id` values MongoDB holds equal: `1`, `1.0` and
//! `NumberLong(1)` are one `_id`.

use super::types::{
    CollectionCommand, DocumentWrite, Op, WriteGroup, is_record, is_typed_object, number_of, object_of,
};
use crate::aggregate::mongosh::format::{Layout, formatted_value};
use crate::javascript::number_of_text;
use crate::js_like::json_text;
use crate::schema::js::date_parse;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_number_text;

const NUMBER_KEYS: [&str; 3] = ["$numberInt", "$numberLong", "$numberDouble"];

/// The largest integer a JavaScript number holds exactly, `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// Whether a text is digits with an optional minus, as `/^-?\d+$/u` reads it.
fn is_long_digits(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// `BigInt(digits).toString()` of digits with an optional minus: no leading zeros, no `-0`.
fn big_int_text(text: &str) -> String {
    let (minus, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text),
    };
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return "0".to_owned();
    }
    if minus { format!("-{digits}") } else { digits.to_owned() }
}

/// A number's text that is the same for equal values of `Int32`, `Int64` and `Double`.
fn number_text(key: &str, digits: &str) -> String {
    if key == "$numberLong" && is_long_digits(digits) {
        return big_int_text(digits);
    }
    let number = number_of_text(digits);
    if number.is_finite() && number.fract() == 0.0 && number.abs() > MAX_SAFE_INTEGER {
        // `BigInt(number).toString()`: the exact digits of the double.
        return format!("{number:.0}");
    }
    if number == 0.0 { "0".to_owned() } else { js_number_text(number) }
}

/// The value with its numbers by value, the order of its fields kept.
fn by_value(value: &Json) -> Json {
    match value {
        Json::Array(items) => Json::Array(items.iter().map(by_value).collect()),
        Json::Object(object) => {
            if object.len() == 1
                && let Some((key, Json::String(inner))) = object.iter().next()
                && NUMBER_KEYS.contains(&key.as_str())
            {
                let mut number = JsonObject::new();
                number.insert("$number".to_owned(), Json::String(number_text(key, inner)));
                return Json::Object(number);
            }
            if is_typed_object(object) {
                return value.clone();
            }
            Json::Object(object.iter().map(|(name, item)| (name.clone(), by_value(item))).collect())
        }
        _ => value.clone(),
    }
}

/// The key of an `_id`: the same text for the `_id` values MongoDB holds equal.
#[must_use]
pub fn id_key(id: &Json) -> String {
    json_text(&by_value(id))
}

/// A value in mongosh syntax on one line, as `query.format` writes it.
fn mongosh_text(value: &Json) -> String {
    formatted_value(value, Layout::OneLine)
}

/// The seconds and the order of an oplog timestamp (`{ $timestamp: { t, i } }`); zero for what is missing.
#[must_use]
pub fn timestamp_of(value: Option<&Json>) -> (f64, f64) {
    let inner = object_of(object_of(value).get("$timestamp"));
    (number_of(inner.get("t")).unwrap_or(0.0), number_of(inner.get("i")).unwrap_or(0.0))
}

/// A date of Extended JSON (`{ $date: { $numberLong: "…" } }`) in milliseconds since 1970.
#[must_use]
pub fn date_of(value: Option<&Json>) -> Option<f64> {
    let inner = object_of(value).get("$date");
    let milliseconds = match inner {
        Some(Json::String(text)) => Some(date_parse(text)),
        _ => number_of(inner),
    };
    milliseconds.filter(|milliseconds| !milliseconds.is_nan())
}

fn text_of(value: Option<&Json>) -> Option<&str> {
    value.and_then(Json::as_str)
}

/// The database and the name of a collection's namespace, as `slice` cuts it at the first dot.
fn split_namespace(collection: &str) -> (String, String) {
    match collection.find('.') {
        Some(dot) => (collection[..dot].to_owned(), collection[dot + 1..].to_owned()),
        None => {
            // `slice(0, -1)` and `slice(0)` when there is no dot.
            let mut database: Vec<char> = collection.chars().collect();
            database.pop();
            (database.into_iter().collect(), collection.to_owned())
        }
    }
}

/// What a command on `<database>.$cmd` did to the collection `<database>.<collection>`; `None` if nothing.
fn collection_command(entry: &JsonObject, collection: &str) -> Option<CollectionCommand> {
    let (database, name) = split_namespace(collection);
    if text_of(entry.get("ns")) != Some(format!("{database}.$cmd").as_str()) {
        return None;
    }
    let o = object_of(entry.get("o"));
    if text_of(o.get("drop")) == Some(name.as_str()) {
        return Some(CollectionCommand::CollectionDropped);
    }
    if o.contains_key("dropDatabase") {
        return Some(CollectionCommand::DatabaseDropped);
    }
    if text_of(o.get("renameCollection")) == Some(collection) {
        return Some(CollectionCommand::RenamedTo { to: text_of(o.get("to")).unwrap_or_default().to_owned() });
    }
    if text_of(o.get("to")) == Some(collection) {
        let from = text_of(o.get("renameCollection")).unwrap_or_default().to_owned();
        return Some(CollectionCommand::RenamedFrom { from });
    }
    None
}

/// The operation of an insert, update or delete.
fn op_of(value: Option<&Json>) -> Option<Op> {
    match text_of(value) {
        Some("i") => Some(Op::Insert),
        Some("u") => Some(Op::Update),
        Some("d") => Some(Op::Delete),
        _ => None,
    }
}

/// Whether an insert, update or delete is on the collection and on the document whose `_id` has the key.
fn is_of_document(operation: &JsonObject, collection: &str, key: &str) -> bool {
    let Some(op) = op_of(operation.get("op")) else {
        return false;
    };
    if text_of(operation.get("ns")) != Some(collection) {
        return false;
    }
    let holder = if op == Op::Update { operation.get("o2") } else { operation.get("o") };
    object_of(holder).get("_id").is_some_and(|id| id_key(id) == key)
}

/// Whether the operations of an `applyOps` are a transaction: the entry has a session and is not one of the batched
/// writes of one command, whose operations carry a `stmtId` or whose entry is marked with `multiOpType`.
fn is_transaction(entry: &JsonObject, inner: &[&JsonObject]) -> bool {
    if !entry.contains_key("lsid") || entry.contains_key("multiOpType") {
        return false;
    }
    !inner.iter().any(|operation| operation.contains_key("stmtId"))
}

fn is_non_zero_time(prev_op_time: Option<&Json>) -> bool {
    let (t, i) = timestamp_of(object_of(prev_op_time).get("ts"));
    t != 0.0 || i != 0.0
}

/// A write with what every write of an entry has (its timestamp and its wall clock time), at a position.
fn base_of(entry: &JsonObject, position: f64, op: Op, o: JsonObject) -> DocumentWrite {
    let (t, i) = timestamp_of(entry.get("ts"));
    DocumentWrite {
        t,
        i,
        position,
        wall: date_of(entry.get("wall")),
        op,
        o,
        o2: None,
        group: None,
        partial: None,
        prepared: None,
        session: None,
        transaction_number: None,
        migration: None,
        command: None,
    }
}

/// The write of an insert, update or delete, with its `o2` and its session.
fn operation_write(entry: &JsonObject, operation: &JsonObject, position: f64, op: Op) -> DocumentWrite {
    let mut write = base_of(entry, position, op, object_of(operation.get("o")).clone());
    write.o2 = operation.get("o2").map(|o2| object_of(Some(o2)).clone());
    write.session = object_of(entry.get("lsid")).get("id").map(mongosh_text);
    write.transaction_number = entry.get("txnNumber").map(mongosh_text);
    write
}

fn apply_ops_writes(entry: &JsonObject, collection: &str, key: &str) -> Vec<DocumentWrite> {
    let o = object_of(entry.get("o"));
    let inner: Vec<&JsonObject> = o
        .get("applyOps")
        .and_then(Json::as_array)
        .map(|items| items.iter().map(Some).map(object_of).collect())
        .unwrap_or_default();
    let group = if is_transaction(entry, &inner) { WriteGroup::Transaction } else { WriteGroup::Batch };
    let partial = entry.get("partialTxn") == Some(&Json::Bool(true)) || is_non_zero_time(entry.get("prevOpTime"));
    let prepared = o.get("prepare") == Some(&Json::Bool(true));
    let entry_migrates = entry.get("fromMigrate") == Some(&Json::Bool(true));
    let mut writes = Vec::new();
    for (position, operation) in inner.iter().enumerate() {
        if !is_of_document(operation, collection, key) {
            continue;
        }
        let Some(op) = op_of(operation.get("op")) else {
            continue;
        };
        #[allow(clippy::cast_precision_loss, reason = "a position in an applyOps is far below 2^53")]
        let mut write = operation_write(entry, operation, position as f64, op);
        write.group = Some(group);
        write.partial = partial.then_some(true);
        write.prepared = prepared.then_some(true);
        let migrates = entry_migrates || operation.get("fromMigrate") == Some(&Json::Bool(true));
        write.migration = migrates.then_some(true);
        writes.push(write);
    }
    writes
}

/// Feature: history.document-writes — the writes of an oplog entry (canonical Extended JSON) to the document of the
/// collection `<database>.<collection>` whose `_id` has the key `key` ([`id_key`]).
#[must_use]
pub fn document_writes(entry: &Json, collection: &str, key: &str) -> Vec<DocumentWrite> {
    let object = object_of(Some(entry));
    let is_command = text_of(object.get("op")) == Some("c");
    if is_command && matches!(object_of(object.get("o")).get("applyOps"), Some(Json::Array(_))) {
        return apply_ops_writes(object, collection, key);
    }
    if is_command {
        return collection_command(object, collection).map_or_else(Vec::new, |command| {
            let mut write = base_of(object, -1.0, Op::Command, object_of(object.get("o")).clone());
            write.command = Some(command);
            vec![write]
        });
    }
    if !is_record(Some(entry)) || !is_of_document(object, collection, key) {
        return Vec::new();
    }
    let Some(op) = op_of(object.get("op")) else {
        return Vec::new();
    };
    let mut write = operation_write(object, object, -1.0, op);
    write.migration = (object.get("fromMigrate") == Some(&Json::Bool(true))).then_some(true);
    vec![write]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    mod history_document_writes {
        use super::super::*;
        use crate::history::testing::{RECORDED_COLLECTION, recorded_entries, recorded_id, recorded_writes};
        use crate::history::types::{WriteKind, write_kind};
        use serde_json::json;

        fn int(value: i64) -> Json {
            json!({ "$numberInt": value.to_string() })
        }

        fn ts(t: i64) -> Json {
            json!({ "$timestamp": { "t": t, "i": 1 } })
        }

        fn key() -> String {
            id_key(&int(7))
        }

        #[test]
        fn reads_the_writes_of_the_recorded_document_in_every_way_it_was_written() {
            let writes = recorded_writes();
            let kinds: Vec<WriteKind> = writes.iter().map(write_kind).collect();
            use WriteKind::{Delete, Insert, Replace, Update};
            assert_eq!(kinds, vec![Delete, Update, Replace, Update, Update, Update, Insert]);
            assert!(writes.iter().all(|each| each.wall.is_some()));
        }

        #[test]
        fn marks_the_update_made_inside_a_transaction_with_its_session_and_its_transaction_number() {
            let writes = recorded_writes();
            let in_transaction = &writes[1];
            assert_eq!(in_transaction.group, Some(WriteGroup::Transaction));
            assert_eq!(in_transaction.position, 0.0);
            assert!(in_transaction.session.as_deref().unwrap().starts_with("UUID(\""));
            assert_eq!(in_transaction.transaction_number.as_deref(), Some("NumberLong(6)"));
            assert_eq!(in_transaction.partial, None);
        }

        #[test]
        fn leaves_out_the_other_document_written_by_the_same_transaction() {
            let transaction = &recorded_entries()[1];
            assert_eq!(document_writes(transaction, RECORDED_COLLECTION, &id_key(&recorded_id())).len(), 1);
        }

        #[test]
        fn tells_a_batch_a_large_and_a_prepared_transaction_and_a_chunk_migration() {
            let operation = json!({ "op": "u", "ns": "shop.orders", "o": { "$v": int(2), "diff": { "u": { "a": 1 } } }, "o2": { "_id": int(7) } });
            let mut with_statement = operation.clone();
            with_statement["stmtId"] = int(0);
            let batch = json!({ "op": "c", "ns": "admin.$cmd", "ts": ts(5), "o": { "applyOps": [with_statement] }, "lsid": { "id": 1 } });
            assert_eq!(document_writes(&batch, "shop.orders", &key())[0].group, Some(WriteGroup::Batch));
            let mut large = batch.clone();
            large["o"] = json!({ "applyOps": [operation] });
            large["partialTxn"] = json!(true);
            large["txnNumber"] = json!({ "$numberLong": "3" });
            let found = &document_writes(&large, "shop.orders", &key())[0];
            assert_eq!(found.group, Some(WriteGroup::Transaction));
            assert_eq!(found.partial, Some(true));
            let mut prepared = batch.clone();
            prepared["o"] = json!({ "applyOps": [operation], "prepare": true });
            assert_eq!(document_writes(&prepared, "shop.orders", &key())[0].prepared, Some(true));
            let mut migration = operation.clone();
            migration["ts"] = ts(6);
            migration["fromMigrate"] = json!(true);
            assert_eq!(document_writes(&migration, "shop.orders", &key())[0].migration, Some(true));
        }

        #[test]
        fn reads_a_drop_and_the_renames_of_the_collection_and_nothing_of_another_collection() {
            let dropped = json!({ "op": "c", "ns": "shop.$cmd", "ts": ts(1), "o": { "drop": "orders" } });
            assert_eq!(
                document_writes(&dropped, "shop.orders", &key())[0].command,
                Some(CollectionCommand::CollectionDropped)
            );
            let renamed_away = json!({ "op": "c", "ns": "shop.$cmd", "ts": ts(2), "o": { "renameCollection": "shop.orders", "to": "shop.old" } });
            assert_eq!(
                document_writes(&renamed_away, "shop.orders", &key())[0].command,
                Some(CollectionCommand::RenamedTo { to: "shop.old".to_owned() })
            );
            let renamed_into = json!({ "op": "c", "ns": "shop.$cmd", "ts": ts(3), "o": { "renameCollection": "shop.new", "to": "shop.orders" } });
            let into = &document_writes(&renamed_into, "shop.orders", &key())[0];
            assert_eq!(write_kind(into), WriteKind::Renamed);
            let other = json!({ "op": "c", "ns": "shop.$cmd", "ts": ts(4), "o": { "drop": "others" } });
            assert!(document_writes(&other, "shop.orders", &key()).is_empty());
        }

        #[test]
        fn tells_the_id_apart_by_value_not_by_the_type_of_a_number() {
            assert_eq!(id_key(&int(7)), id_key(&json!({ "$numberLong": "7" })));
            assert_ne!(id_key(&int(7)), id_key(&json!("7")));
        }
    }
}
