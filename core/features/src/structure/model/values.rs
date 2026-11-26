//! Ported from `src/features/structure/model/values.ts`
//! How the structure area compares values of Extended JSON: numbers by value whatever their BSON type (an index key
//! `1` is the same as `1.0`, an `expireAfterSeconds` of `NumberLong(60)` the same as `60`), and the options of an
//! object without regard to their order, except where the order is part of what is compared (the keys of an index).

use crate::query::mongosh::ejson::{json_object, number_of, subdocument};
use datardo_shared::js::{js_entries, js_ordered, json_quoted};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::{group_thousands, js_number_text};

/// The document or definition a value is: a JSON object that is not a typed value.
#[must_use]
pub fn document_of(value: Option<&Json>) -> Option<&JsonObject> {
    subdocument(value)
}

/// Whether a value is a JSON object that is a document or a definition, not a typed value.
#[must_use]
pub fn is_document(value: Option<&Json>) -> bool {
    document_of(value).is_some()
}

/// The number a value holds when it is a number of any BSON type.
#[must_use]
pub fn number_value(value: Option<&Json>) -> Option<f64> {
    match value {
        None | Some(Json::Null) => None,
        Some(Json::Object(object)) if object.contains_key("$numberDecimal") => None,
        Some(_) => number_of(value),
    }
}

/// The text of a value with numbers written by value and, with `sorted`, the fields of objects sorted by name.
fn value_text(value: Option<&Json>, sorted: bool) -> String {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return "null".to_owned();
    };
    if let Some(number) = number_value(Some(value)) {
        return format!("#{}", js_number_text(number));
    }
    match value {
        Json::Array(items) => {
            format!("[{}]", items.iter().map(|item| value_text(Some(item), sorted)).collect::<Vec<_>>().join(","))
        }
        Json::Object(object) => {
            let mut keys: Vec<&String> = js_entries(object).into_iter().map(|(key, _)| key).collect();
            if sorted {
                // `sort()` of JavaScript compares the UTF-16 code units.
                keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            }
            let fields: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{}:{}", json_quoted(key), value_text(object.get(key), sorted)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Json::String(text) => json_quoted(text),
        Json::Bool(flag) => flag.to_string(),
        // Numbers and `null` are written above.
        Json::Number(_) | Json::Null => "null".to_owned(),
    }
}

/// The text that is the same for two values that compare equal, the order of fields left aside.
#[must_use]
pub fn stable_text(value: Option<&Json>) -> String {
    value_text(value, true)
}

/// The text that is the same for two values that compare equal, the order of fields counting.
#[must_use]
pub fn ordered_text(value: Option<&Json>) -> String {
    value_text(value, false)
}

/// Whether two values compare equal, the order of fields left aside; a missing value is `null`.
#[must_use]
pub fn is_same(left: Option<&Json>, right: Option<&Json>) -> bool {
    stable_text(left) == stable_text(right)
}

/// An object without some of its fields.
#[must_use]
pub fn without(object: &JsonObject, names: &[&str]) -> JsonObject {
    js_entries(object)
        .into_iter()
        .filter(|(key, _)| !names.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// An object with the fields of `rest` after those of `first`, as `{ ...first, ...rest }` makes it: a field of both
/// keeps its place and takes the value of `rest`.
#[must_use]
pub fn spread(first: JsonObject, rest: &JsonObject) -> JsonObject {
    let mut object = first;
    for (key, value) in js_entries(rest) {
        object.insert(key.clone(), value.clone());
    }
    js_ordered(object)
}

/// The object a value is, or an empty one.
#[must_use]
pub fn object_or_empty(value: Option<&Json>) -> JsonObject {
    json_object(value).cloned().unwrap_or_default()
}

/// `Int32` as canonical Extended JSON.
#[must_use]
pub fn int(value: i64) -> Json {
    serde_json::json!({ "$numberInt": value.to_string() })
}

/// `1 search index`, `2 search indexes`, `3 indexes`, `1,204 documents`.
#[must_use]
pub fn plural(count: u64, word: &str) -> String {
    let ending = if word.ends_with('x') { "es" } else { "s" };
    #[allow(clippy::cast_precision_loss)]
    let grouped = group_thousands(count as f64);
    format!("{grouped} {word}{}", if count == 1 { "" } else { ending })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compares_numbers_by_value_and_fields_without_their_order() {
        assert!(is_same(Some(&json!({ "a": 1, "b": { "$numberLong": "2" } })), Some(&json!({ "b": 2.0, "a": 1 }))));
        assert!(!is_same(Some(&json!({ "$numberDecimal": "1" })), Some(&json!(1))));
        assert_ne!(ordered_text(Some(&json!({ "a": 1, "b": 2 }))), ordered_text(Some(&json!({ "b": 2, "a": 1 }))));
        assert_eq!(stable_text(None), "null");
        assert_eq!(plural(1, "index"), "1 index");
        assert_eq!(plural(1204, "document"), "1,204 documents");
    }

    #[test]
    fn writes_the_texts_of_values_as_the_typescript_did() {
        for entry in crate::structure::testing::fixture()["values"].as_array().into_iter().flatten() {
            assert_eq!(stable_text(Some(&entry["value"])), entry["stable"]);
            assert_eq!(ordered_text(Some(&entry["value"])), entry["ordered"]);
        }
    }
}
