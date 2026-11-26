//! Ported from `src/features/monitor/oplog-summary.ts`
//! Feature: monitor.oplog-summary
//!
//! One line per oplog entry: its kind, the `_id` it is about and what it changes, at most 300 characters then `…`.
//! Values are written in mongosh syntax (`query.format`) with their numbers plain. Ported from Mongoster's
//! `src/replication.ts › oplogEntry`, `updatedFields`.

use super::parts::ejson::{JsonRecord, date_of, is_record, plain_numbers, record_of, text_of, timestamp_of};
use crate::js_like::js_entries;
use crate::query::format::{Layout, formatted_value};
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};

/// The longest summary, in characters, before `…`.
pub const LONGEST_SUMMARY: usize = 300;

/// One row of the oplog table (glossary, "oplog entry").
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OplogRow {
    /// The timestamp as `seconds:increment`, which tells entries apart.
    pub key: String,
    /// Its `wall`, else its timestamp's seconds, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// The namespace.
    pub namespace: String,
    /// An oplog kind (`insert`, `update`, `delete`, `noop`, `transaction`, `command`), or the server's own `op` for
    /// another entry.
    pub kind: String,
    /// The `_id` in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// What the entry changes.
    pub summary: String,
    /// The whole entry, for the inspector island.
    pub entry: Json,
}

/// The kind of an `op`: `i` is `insert`.
fn kind_of_op(op: &str) -> Option<&'static str> {
    match op {
        "i" => Some("insert"),
        "u" => Some("update"),
        "d" => Some("delete"),
        "c" => Some("command"),
        "n" => Some("noop"),
        _ => None,
    }
}

/// A value on one line in mongosh syntax, its numbers plain: `{ _id: 7, status: "new" }`.
#[must_use]
pub fn shell_text(value: &Json) -> String {
    formatted_value(&plain_numbers(value), Layout::OneLine, None)
}

/// A text cut at `most` characters with `…`.
#[must_use]
pub fn clipped(summary: &str, most: usize) -> String {
    if summary.chars().count() > most {
        let mut cut: String = summary.chars().take(most).collect();
        cut.push('…');
        cut
    } else {
        summary.to_owned()
    }
}

/// The fields an update sets and removes.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct UpdatedFields {
    /// The fields it sets.
    pub set: Vec<String>,
    /// The fields it removes.
    pub unset: Vec<String>,
}

fn keys_of(value: Option<&Json>) -> Vec<String> {
    record_of(value)
        .map(|record| js_entries(record).into_iter().map(|(key, _)| key.clone()).collect())
        .unwrap_or_default()
}

/// Whether a key is `u` and digits: `u0`.
fn is_array_element_key(key: &str) -> bool {
    key.strip_prefix('u').is_some_and(|digits| !digits.is_empty() && digits.chars().all(|each| each.is_ascii_digit()))
}

fn walk(diff: &JsonRecord, prefix: &str, fields: &mut UpdatedFields) {
    for (key, value) in js_entries(diff) {
        if key == "u" || key == "i" {
            fields.set.extend(keys_of(Some(value)).into_iter().map(|field| format!("{prefix}{field}")));
        } else if key == "d" {
            fields.unset.extend(keys_of(Some(value)).into_iter().map(|field| format!("{prefix}{field}")));
        } else if key == "l" {
            let mut path = prefix.to_owned();
            path.pop();
            fields.set.push(format!("{path} (length)"));
        } else if is_array_element_key(key) {
            fields.set.push(format!("{prefix}{}", &key[1..]));
        } else if let Some(rest) = key.strip_prefix('s') {
            let empty = JsonRecord::new();
            walk(record_of(value).unwrap_or(&empty), &format!("{prefix}{rest}."), fields);
        }
    }
}

fn unique(items: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        if !kept.contains(&item) {
            kept.push(item);
        }
    }
    kept
}

/// The fields an update sets and removes, from its `diff` (`$v: 2`) or its `$set` and `$unset`.
#[must_use]
pub fn updated_fields(change: &JsonRecord) -> UpdatedFields {
    let mut fields = UpdatedFields::default();
    if let Some(diff) = change.get("diff").filter(|diff| is_record(*diff)).and_then(record_of) {
        walk(diff, "", &mut fields);
    } else {
        fields.set.extend(keys_of(change.get("$set")));
        fields.unset.extend(keys_of(change.get("$unset")));
    }
    UpdatedFields { set: unique(fields.set), unset: unique(fields.unset) }
}

/// Whether the `o` of an update holds a whole document (a replacement), not operators or a diff.
fn is_replacement(change: &JsonRecord) -> bool {
    !is_record(change.get("diff"))
        && !change.contains_key("$set")
        && !change.contains_key("$unset")
        && !change.contains_key("$v")
}

fn update_summary(change: &JsonRecord) -> String {
    if is_replacement(change) {
        return format!("replace with {}", shell_text(&Json::Object(change.clone())));
    }
    let fields = updated_fields(change);
    let mut parts = Vec::new();
    if !fields.set.is_empty() {
        parts.push(format!("set {}", fields.set.join(", ")));
    }
    if !fields.unset.is_empty() {
        parts.push(format!("unset {}", fields.unset.join(", ")));
    }
    if parts.is_empty() { "no change".to_owned() } else { parts.join(" · ") }
}

/// What a command of an entry is: its name and the namespace it names, `create shop.orders`.
fn command_label(command: &JsonRecord, namespace: &str) -> (String, String) {
    let name = js_entries(command).first().map(|(key, _)| (*key).clone()).unwrap_or_default();
    let database = namespace.split('.').next().unwrap_or_default();
    let label = match command.get(&name) {
        Some(Json::String(target)) => format!("{name} {database}.{target}"),
        _ => name.clone(),
    };
    (name, label)
}

fn transaction_summary(entry: &JsonRecord, operations: &[Json]) -> String {
    let empty = JsonRecord::new();
    let mut counts: Vec<(String, usize)> = Vec::new();
    for each in operations.iter().map(|operation| record_of(operation).unwrap_or(&empty)) {
        let namespace = text_of(each.get("ns")).unwrap_or_default();
        let op = text_of(each.get("op"));
        let label = if each.get("op").and_then(Json::as_str) == Some("c") {
            command_label(record_of(each.get("o")).unwrap_or(&empty), namespace).1
        } else {
            let kind = op.and_then(kind_of_op).or(op).unwrap_or("?");
            format!("{kind} {namespace}")
        };
        match counts.iter_mut().find(|(known, _)| *known == label) {
            Some((_, count)) => *count += 1,
            None => counts.push((label, 1)),
        }
    }
    let parts: Vec<String> =
        counts.into_iter().map(|(label, count)| if count > 1 { format!("{count} × {label}") } else { label }).collect();
    let previous = timestamp_of(record_of(entry.get("prevOpTime")).and_then(|record| record.get("ts")))
        .map_or(0.0, |timestamp| timestamp.t);
    let larger = if entry.get("partialTxn") == Some(&Json::Bool(true)) || previous > 0.0 {
        " (part of a larger transaction)"
    } else {
        ""
    };
    let noun = if operations.len() == 1 { "operation" } else { "operations" };
    format!("{} {noun}: {}{larger}", operations.len(), parts.join(", "))
}

fn command_summary(change: &JsonRecord, namespace: &str) -> String {
    let (name, label) = command_label(change, namespace);
    let rest: JsonRecord = js_entries(change)
        .into_iter()
        .filter(|(key, _)| **key != name)
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if rest.is_empty() { label } else { format!("{label} {}", shell_text(&Json::Object(rest))) }
}

/// The kind, the `_id` and the summary of an entry.
fn kind_and_summary(entry: &JsonRecord, namespace: &str) -> (String, Option<String>, String) {
    let empty = JsonRecord::new();
    let change = record_of(entry.get("o")).unwrap_or(&empty);
    let op = text_of(entry.get("op")).unwrap_or_default();
    let id_text = |value: Option<&Json>| value.map(shell_text);
    match op {
        "i" => ("insert".to_owned(), id_text(change.get("_id")), shell_text(&Json::Object(change.clone()))),
        "u" => (
            "update".to_owned(),
            id_text(record_of(entry.get("o2")).and_then(|o2| o2.get("_id"))),
            update_summary(change),
        ),
        "d" => ("delete".to_owned(), id_text(change.get("_id")), String::new()),
        "n" => (
            "noop".to_owned(),
            None,
            text_of(change.get("msg")).map_or_else(|| shell_text(&Json::Object(change.clone())), str::to_owned),
        ),
        "c" => match change.get("applyOps") {
            Some(Json::Array(operations)) => ("transaction".to_owned(), None, transaction_summary(entry, operations)),
            _ => ("command".to_owned(), None, command_summary(change, namespace)),
        },
        _ => {
            let kind = if op.is_empty() { "?" } else { op };
            (kind.to_owned(), None, shell_text(&Json::Object(change.clone())))
        }
    }
}

/// Feature: monitor.oplog-summary — the row of an oplog entry.
#[must_use]
pub fn oplog_row(entry: &Json) -> OplogRow {
    let empty = JsonRecord::new();
    let fields = record_of(entry).unwrap_or(&empty);
    let timestamp = timestamp_of(fields.get("ts"));
    let namespace = text_of(fields.get("ns")).unwrap_or_default().to_owned();
    let (kind, id, summary) = kind_and_summary(fields, &namespace);
    let (seconds, increment) = timestamp.map_or((0.0, 0.0), |timestamp| (timestamp.t, timestamp.i));
    OplogRow {
        key: format!(
            "{}:{}",
            datardo_shared::text_units::js_number_text(seconds),
            datardo_shared::text_units::js_number_text(increment)
        ),
        time: date_of(fields.get("wall")).unwrap_or(seconds * 1000.0),
        namespace,
        kind,
        id,
        summary: clipped(&summary, LONGEST_SUMMARY),
        entry: entry.clone(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_oplog_summary {
        use super::super::*;
        use crate::monitor::parts::ejson::list_of;
        use crate::monitor::testing::{date, int, recorded, timestamp};
        use serde_json::json;

        fn row(entry: Json) -> OplogRow {
            let mut fields = serde_json::Map::new();
            fields.insert("ts".to_owned(), timestamp(1_763_366_400, 1));
            if let Json::Object(more) = entry {
                fields.extend(more);
            }
            oplog_row(&Json::Object(fields))
        }

        #[test]
        fn summarizes_an_update_in_the_diff_format_set_status_address_city_unset_temp_token() {
            let found = row(json!({
                "op": "u", "ns": "shop.orders", "o2": { "_id": int(7) },
                "o": { "$v": int(2), "diff": { "u": { "status": "paid" }, "d": { "tempToken": false },
                    "saddress": { "u": { "city": "Rome" } } } },
            }));
            assert_eq!(found.kind, "update");
            assert_eq!(found.id.as_deref(), Some("7"));
            assert_eq!(found.summary, "set status, address.city · unset tempToken");
        }

        #[test]
        fn summarizes_set_and_unset_set_a_unset_b() {
            let found = row(json!({ "op": "u", "o": { "$set": { "a": int(1) }, "$unset": { "b": "" } } }));
            assert_eq!(found.summary, "set a · unset b");
        }

        #[test]
        fn writes_the_elements_and_the_length_of_an_array_set_items_0_items_length() {
            let found =
                row(json!({ "op": "u", "o": { "$v": int(2), "diff": { "sitems": { "a": true, "u0": { "qty": int(2) },
                    "l": int(3) } } } }));
            assert_eq!(found.summary, "set items.0, items (length)");
        }

        #[test]
        fn writes_a_whole_document_as_replace_with() {
            let found = row(json!({ "op": "u", "o2": { "_id": int(7) }, "o": { "_id": int(7), "status": "new" } }));
            assert_eq!(found.summary, "replace with { _id: 7, status: \"new\" }");
        }

        #[test]
        fn writes_a_command_with_its_namespace_and_the_rest_of_o() {
            let found = row(json!({
                "op": "c", "ns": "shop.$cmd",
                "o": { "create": "orders", "idIndex": { "v": int(2), "key": { "_id": int(1) }, "name": "_id_" } },
            }));
            assert_eq!(found.kind, "command");
            assert_eq!(found.summary, "create shop.orders { idIndex: { v: 2, key: { _id: 1 }, name: \"_id_\" } }");
        }

        #[test]
        fn counts_the_operations_of_a_transaction_3_operations_2_insert_shop_orders_update_shop_users() {
            let found = row(json!({
                "op": "c", "ns": "admin.$cmd",
                "o": { "applyOps": [
                    { "op": "i", "ns": "shop.orders", "o": { "_id": int(1) } },
                    { "op": "i", "ns": "shop.orders", "o": { "_id": int(2) } },
                    { "op": "u", "ns": "shop.users", "o2": { "_id": int(3) }, "o": { "$set": { "a": int(1) } } },
                ] },
            }));
            assert_eq!(found.kind, "transaction");
            assert_eq!(found.summary, "3 operations: 2 × insert shop.orders, update shop.users");
        }

        #[test]
        fn gives_a_no_op_its_msg() {
            let found = row(json!({ "op": "n", "o": { "msg": "periodic noop" } }));
            assert_eq!(found.kind, "noop");
            assert_eq!(found.summary, "periodic noop");
        }

        #[test]
        fn cuts_an_inserted_document_of_2_000_characters_at_300_characters_and_and_keeps_the_whole_entry() {
            let entry = json!({ "op": "i", "ns": "shop.notes", "o": { "_id": int(1), "text": "x".repeat(2000) } });
            let found = row(entry.clone());
            assert_eq!(found.summary.chars().count(), 301);
            assert!(found.summary.ends_with('…'));
            assert_eq!(found.entry["o"], entry["o"]);
            assert_eq!(found.entry["ns"], entry["ns"]);
        }

        #[test]
        fn keys_an_entry_with_timestamp_1763366400_3_as_1763366400_3() {
            let found = oplog_row(&json!({ "ts": timestamp(1_763_366_400, 3), "op": "n", "o": {} }));
            assert_eq!(found.key, "1763366400:3");
        }

        #[test]
        fn gives_an_entry_without_wall_the_time_of_its_timestamp_s_seconds_and_one_with_wall_its_wall() {
            let found = oplog_row(&json!({ "ts": timestamp(1_763_366_400, 3), "op": "n", "o": {} }));
            assert!((found.time - 1_763_366_400_000.0).abs() < f64::EPSILON);
            let walled = oplog_row(&json!({ "ts": timestamp(1_763_366_400, 3),
                "wall": date("2026-11-17T14:00:00.250Z"), "op": "n", "o": {} }));
            assert!((walled.time - 1_794_924_000_250.0).abs() < f64::EPSILON);
        }

        #[test]
        fn reads_the_recorded_entries_an_insert_an_update_a_delete_a_transaction_and_a_create() {
            let rows: Vec<OplogRow> = list_of(&recorded("oplog-recent")).iter().map(oplog_row).collect();
            for kind in ["insert", "update", "delete", "transaction", "command"] {
                assert!(rows.iter().any(|each| each.kind == kind), "{kind}");
            }
            assert_eq!(
                rows.iter().find(|each| each.kind == "transaction").map(|each| each.summary.as_str()),
                Some("2 operations: 2 × insert shop.customers")
            );
            assert_eq!(
                rows.iter().find(|each| each.kind == "update").map(|each| each.summary.as_str()),
                Some("set tier · unset name")
            );
        }
    }
}
