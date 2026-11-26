//! Ported from `src/features/history/diff.ts`
//! Feature: history.diff
//!
//! Says, field by field, what changed from one version to the next, with the mark of an unknown value where one is not
//! known. Sub-documents are compared field by field and arrays of the same length element by element; the order of the
//! fields does not count, every BSON type does: `Int32(1)` and `Double(1)` differ, and since they look the same the row
//! carries their type names. This is the comparison of `compare.equality` with the order of fields ignored, written
//! here until that card is built.

use super::document_writes::id_key;
use super::types::{DiffRow, DiffSide, KnownDocument, is_sub_document, is_typed_object, is_unknown, joined_path};
use datardo_shared::js::js_keys;
use datardo_shared::js::{js_entries, json_text};
use datardo_shared::json::{Json, JsonObject};

/// The most rows a comparison gives.
pub const MOST_ROWS: usize = 200;

/// The name of the BSON type of a value: `int`, `double`, `string`, `object`.
#[must_use]
pub fn type_name(value: &Json) -> String {
    match value {
        Json::Null => "null".to_owned(),
        Json::Array(_) => "array".to_owned(),
        Json::Object(object) => {
            let first = js_keys(object).into_iter().next();
            let name = match first.map(String::as_str) {
                Some(key) if is_typed_object(object) => match key {
                    "$numberInt" => "int",
                    "$numberLong" => "long",
                    "$numberDouble" => "double",
                    "$numberDecimal" => "decimal",
                    "$date" => "date",
                    "$timestamp" => "timestamp",
                    "$oid" => "objectId",
                    "$binary" => "binData",
                    "$regularExpression" => "regex",
                    "$symbol" => "symbol",
                    _ => "object",
                },
                _ => "object",
            };
            name.to_owned()
        }
        Json::Bool(_) => "boolean".to_owned(),
        Json::Number(_) => "number".to_owned(),
        Json::String(_) => "string".to_owned(),
    }
}

/// Orders two texts as JavaScript's `<` does: by UTF-16 code units.
fn utf16_order(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// The value with the fields of its sub-documents in order of name, so that their order does not count.
fn sorted(value: &Json) -> Json {
    match value {
        Json::Array(items) => Json::Array(items.iter().map(sorted).collect()),
        Json::Object(object) if !is_typed_object(object) => {
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort_by(|a, b| utf16_order(a, b));
            Json::Object(
                keys.into_iter()
                    .map(|key| (key.clone(), sorted(object.get(key.as_str()).unwrap_or(&Json::Null))))
                    .collect(),
            )
        }
        _ => value.clone(),
    }
}

fn is_same(a: &Json, b: &Json) -> bool {
    json_text(&sorted(a)) == json_text(&sorted(b))
}

fn has_unknown(value: &Json) -> bool {
    if is_unknown(Some(value)) {
        return true;
    }
    match value {
        Json::Array(items) => items.iter().any(has_unknown),
        Json::Object(object) if is_sub_document(Some(value)) => object.values().any(has_unknown),
        _ => false,
    }
}

fn side(value: Option<&Json>) -> Option<DiffSide> {
    let value = value?;
    Some(if is_unknown(Some(value)) { DiffSide::Unknown } else { DiffSide::Value { value: value.clone() } })
}

fn row(path: &str, before: Option<&Json>, after: Option<&Json>) -> DiffRow {
    DiffRow {
        path: if path.is_empty() { "(document)".to_owned() } else { path.to_owned() },
        before: side(before),
        after: side(after),
        types: None,
    }
}

/// The keys of two documents: those of the first, then those only the second has.
fn keys_of<'a>(a: &'a JsonObject, b: &'a JsonObject) -> Vec<&'a String> {
    let mut keys = js_keys(a);
    keys.extend(js_keys(b).into_iter().filter(|key| !a.contains_key(key.as_str())));
    keys
}

/// One field of two sub-documents without unknown values: missing on one side, or compared.
fn compare_fields(a: &JsonObject, b: &JsonObject, key: &str, path: &str, rows: &mut Vec<DiffRow>) {
    let before = a.get(key);
    let after = b.get(key);
    if rows.len() >= MOST_ROWS {
        return;
    }
    match (before, after) {
        (Some(before), Some(after)) => compare_known(before, after, path, rows),
        _ => rows.push(row(path, before, after)),
    }
}

/// Two values without unknown values inside, compared as a whole.
fn compare_known(a: &Json, b: &Json, path: &str, rows: &mut Vec<DiffRow>) {
    if rows.len() >= MOST_ROWS || is_same(a, b) {
        return;
    }
    if let (Json::Object(first), Json::Object(second)) = (a, b)
        && is_sub_document(Some(a))
        && is_sub_document(Some(b))
    {
        for key in keys_of(first, second) {
            compare_fields(first, second, key, &joined_path(path, key), rows);
        }
        return;
    }
    if let (Json::Array(first), Json::Array(second)) = (a, b)
        && first.len() == second.len()
    {
        for (index, (item, other)) in first.iter().zip(second).enumerate() {
            compare_known(item, other, &joined_path(path, &index.to_string()), rows);
        }
        return;
    }
    let looks_same = id_key(a) == id_key(b);
    let mut found = row(path, Some(a), Some(b));
    if looks_same {
        found.types = Some((type_name(a), type_name(b)));
    }
    rows.push(found);
}

/// Two values (`None` when missing), field by field; unknown values are compared with nothing.
fn compare_values(a: Option<&Json>, b: Option<&Json>, path: &str, rows: &mut Vec<DiffRow>) {
    if rows.len() >= MOST_ROWS || (a.is_none() && b.is_none()) {
        return;
    }
    let (Some(first), Some(second)) = (a, b) else {
        if !(is_unknown(a) && is_unknown(b)) {
            rows.push(row(path, a, b));
        }
        return;
    };
    if is_unknown(a) || is_unknown(b) {
        if !(is_unknown(a) && is_unknown(b)) {
            rows.push(row(path, a, b));
        }
        return;
    }
    if !has_unknown(first) && !has_unknown(second) {
        compare_known(first, second, path, rows);
        return;
    }
    if let (Json::Object(one), Json::Object(other)) = (first, second)
        && is_sub_document(a)
        && is_sub_document(b)
    {
        for key in keys_of(one, other) {
            compare_values(one.get(key.as_str()), other.get(key.as_str()), &joined_path(path, key), rows);
        }
        return;
    }
    if let (Json::Array(one), Json::Array(other)) = (first, second)
        && one.len() == other.len()
    {
        for (index, (item, next)) in one.iter().zip(other).enumerate() {
            compare_values(Some(item), Some(next), &joined_path(path, &index.to_string()), rows);
        }
        return;
    }
    rows.push(row(path, a, b));
}

/// Feature: history.diff — the rows of what changed from the version `before` to the version `after`.
#[must_use]
pub fn version_diff(before: &KnownDocument, after: &KnownDocument) -> Vec<DiffRow> {
    let next = match after {
        KnownDocument::Unknown => return Vec::new(),
        KnownDocument::Document { document } => document.clone(),
        KnownDocument::Absent => JsonObject::new(),
    };
    let previous = match before {
        KnownDocument::Unknown => {
            return js_entries(&next)
                .into_iter()
                .filter(|(_, value)| !is_unknown(Some(value)))
                .take(MOST_ROWS)
                .map(|(key, value)| DiffRow {
                    path: key.clone(),
                    before: Some(DiffSide::Unknown),
                    after: Some(DiffSide::Value { value: value.clone() }),
                    types: None,
                })
                .collect();
        }
        KnownDocument::Document { document } => document.clone(),
        KnownDocument::Absent => JsonObject::new(),
    };
    let mut rows = Vec::new();
    compare_values(Some(&Json::Object(previous)), Some(&Json::Object(next)), "", &mut rows);
    rows
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    mod history_diff {
        use super::super::*;
        use crate::history::types::unknown_value;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn int(value: i64) -> Json {
            json!({ "$numberInt": value.to_string() })
        }

        fn doc(document: Json) -> KnownDocument {
            KnownDocument::Document { document: document.as_object().cloned().unwrap_or_default() }
        }

        fn paths(before: &KnownDocument, after: &KnownDocument) -> Vec<String> {
            version_diff(before, after).into_iter().map(|row| row.path).collect()
        }

        #[test]
        fn gives_the_fields_added_removed_and_changed_with_for_what_is_not_known() {
            let rows = version_diff(
                &doc(json!({ "_id": int(7), "a": int(1), "b": "x", "c": unknown_value() })),
                &doc(json!({ "_id": int(7), "a": int(2), "c": "y", "d": true })),
            );
            assert_eq!(rows.iter().map(|row| row.path.as_str()).collect::<Vec<_>>(), vec!["a", "b", "c", "d"]);
            assert_eq!(rows.iter().find(|row| row.path == "b").and_then(|row| row.after.clone()), None);
            assert_eq!(
                rows.iter().find(|row| row.path == "c").and_then(|row| row.before.clone()),
                Some(DiffSide::Unknown)
            );
        }

        #[test]
        fn says_the_two_types_when_values_look_the_same() {
            let rows = version_diff(&doc(json!({ "qty": int(1) })), &doc(json!({ "qty": { "$numberDouble": "1.0" } })));
            assert_eq!(
                to_json(&rows),
                json!([{
                    "path": "qty",
                    "before": { "kind": "value", "value": int(1) },
                    "after": { "kind": "value", "value": { "$numberDouble": "1.0" } },
                    "types": ["int", "double"],
                }])
            );
        }

        #[test]
        fn gives_the_rows_of_each_example_of_the_card() {
            let absent = KnownDocument::Absent;
            let unknown = KnownDocument::Unknown;
            assert_eq!(paths(&absent, &doc(json!({ "_id": int(1), "a": int(1) }))), vec!["_id", "a"]);
            assert_eq!(paths(&doc(json!({ "_id": int(1), "a": int(1) })), &absent), vec!["_id", "a"]);
            assert_eq!(paths(&unknown, &doc(json!({ "_id": int(1), "a": int(5) }))), vec!["_id", "a"]);
            assert!(paths(&doc(json!({ "_id": int(1) })), &unknown).is_empty());
            assert!(
                paths(
                    &doc(json!({ "_id": int(1), "a": int(1), "b": int(2) })),
                    &doc(json!({ "_id": int(1), "b": int(2), "a": int(1) }))
                )
                .is_empty()
            );
            assert_eq!(
                paths(
                    &doc(json!({ "_id": int(1), "tags": ["a"] })),
                    &doc(json!({ "_id": int(1), "tags": ["a", "b"] }))
                ),
                vec!["tags"]
            );
            let unknown_both = doc(
                json!({ "_id": int(1), "status": unknown_value(), "qty": unknown_value(), "note": unknown_value() }),
            );
            assert_eq!(
                paths(
                    &unknown_both,
                    &doc(json!({ "_id": int(1), "status": "paid", "qty": unknown_value(), "note": unknown_value() }))
                ),
                vec!["status"]
            );
            assert_eq!(
                paths(
                    &doc(json!({ "_id": int(1), "qty": unknown_value(), "note": unknown_value() })),
                    &doc(json!({ "_id": int(1), "qty": int(3) }))
                ),
                vec!["qty", "note"]
            );
        }

        #[test]
        fn walks_arrays_of_the_same_length_element_by_element_and_stops_at_200_rows() {
            let items = |qty: i64| json!([{ "qty": int(1) }, { "qty": int(1) }, { "qty": int(qty) }]);
            assert_eq!(
                paths(&doc(json!({ "items": items(1) })), &doc(json!({ "items": items(2) }))),
                vec!["items.2.qty"]
            );
            let many = |value: i64| Json::Object((0..300).map(|index| (format!("f{index}"), int(value))).collect());
            assert_eq!(version_diff(&doc(many(1)), &doc(many(2))).len(), 200);
        }
    }
}
