//! JSON as the Electron application read and wrote it, so that both read and write the same files byte for byte:
//! `JSON.parse`, `JSON.stringify(value, null, 2)`, and the order in which JavaScript keeps the keys of an object
//! (the keys that are array indices first, in ascending order, then the others in the order they were added).

use datardo_shared::json::{Json, JsonObject};

/// Whether a key is an array index for JavaScript: the canonical decimal form of a whole number below 2³² − 1.
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || (key.len() > 1 && key.starts_with('0')) || !key.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|index| *index != u32::MAX)
}

/// Puts the keys of one object in JavaScript's order: array indices first, ascending, then the others as they are.
pub(crate) fn order_keys(object: &mut JsonObject) {
    if !object.keys().any(|key| array_index(key).is_some()) {
        return;
    }
    let entries = std::mem::take(object);
    let (mut indices, others): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(key, _)| array_index(key).is_some());
    indices.sort_by_key(|(key, _)| array_index(key));
    object.extend(indices);
    object.extend(others);
}

/// A value with every object in it in JavaScript's order of keys.
pub(crate) fn in_js_order(mut value: Json) -> Json {
    order_deep(&mut value);
    value
}

fn order_deep(value: &mut Json) {
    match value {
        Json::Object(object) => {
            order_keys(object);
            object.values_mut().for_each(order_deep);
        }
        Json::Array(items) => items.iter_mut().for_each(order_deep),
        _ => {}
    }
}

/// `JSON.parse` of a text that must hold an object, its keys in JavaScript's order; `None` when it does not.
pub(crate) fn parse_object(text: &str) -> Option<JsonObject> {
    match serde_json::from_str::<Json>(text).ok().map(in_js_order)? {
        Json::Object(object) => Some(object),
        _ => None,
    }
}

/// `JSON.stringify(value, null, 2)`.
pub(crate) fn pretty(value: &Json) -> String {
    serde_json::to_string_pretty(&in_js_order(value.clone())).unwrap_or_default()
}

/// `JSON.stringify(value)`.
pub(crate) fn compact(value: &Json) -> String {
    serde_json::to_string(&in_js_order(value.clone())).unwrap_or_default()
}

/// Whether a value is an object (not an array, not `null`).
pub(crate) fn as_object(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

/// A field that is text.
pub(crate) fn text<'a>(object: &'a JsonObject, field: &str) -> Option<&'a str> {
    object.get(field).and_then(Json::as_str)
}

/// A field that is a finite number (JSON holds no other).
pub(crate) fn number(object: &JsonObject, field: &str) -> Option<f64> {
    object.get(field).and_then(Json::as_f64).filter(|number| number.is_finite())
}

/// A field that is `true` or `false`.
pub(crate) fn flag(object: &JsonObject, field: &str) -> Option<bool> {
    object.get(field).and_then(Json::as_bool)
}

/// The object with one field set at its end, or removed when `value` is `None`; the order of the others is kept, as
/// `Object.fromEntries` of the other entries and this one gives it.
pub(crate) fn with_field(object: &JsonObject, name: &str, value: Option<Json>) -> JsonObject {
    let mut after = object.clone();
    after.shift_remove(name);
    if let Some(value) = value {
        after.insert(name.to_owned(), value);
        order_keys(&mut after);
    }
    after
}

/// The fields of an object but those named.
pub(crate) fn without(object: &JsonObject, names: &[&str]) -> JsonObject {
    object
        .iter()
        .filter(|(key, _)| !names.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// `{ ...first, ...second }`: the fields of `second` over those of `first`, a field of both kept where `first` had it.
pub(crate) fn spread(first: &JsonObject, second: &JsonObject) -> JsonObject {
    let mut merged = first.clone();
    for (key, value) in second {
        merged.insert(key.clone(), value.clone());
    }
    order_keys(&mut merged);
    merged
}

/// A serializable value as a JSON object; an empty one for a value that is not an object, which the stored types never
/// are.
pub(crate) fn object_of<T: serde::Serialize>(value: &T) -> JsonObject {
    match serde_json::to_value(value) {
        Ok(Json::Object(object)) => object,
        _ => JsonObject::new(),
    }
}

/// Whether a text names a file of the data folder by an id: letters, digits, `_` and `-` only.
pub(crate) fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_that_are_array_indices_come_first_as_in_javascript() {
        let object = parse_object(r#"{"shop":1,"3":2,"01":3,"0":4,"4294967295":5,"4294967294":6}"#).unwrap_or_default();
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(keys, ["0", "3", "4294967294", "shop", "01", "4294967295"]);
    }

    #[test]
    fn writes_as_json_stringify_with_two_spaces() {
        let value = serde_json::json!({ "version": 1, "a": [], "b": {}, "c": [1, "x\u{1f}\n"] });
        assert_eq!(
            pretty(&value),
            "{\n  \"version\": 1,\n  \"a\": [],\n  \"b\": {},\n  \"c\": [\n    1,\n    \"x\\u001f\\n\"\n  ]\n}"
        );
    }
}
