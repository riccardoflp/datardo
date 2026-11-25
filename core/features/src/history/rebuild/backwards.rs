//! Ported from `src/features/history/rebuild/backwards.ts`
//! Going back through an update (`history.versions`, rule 3): the document before it is the document after it with what
//! the update changed made unknown. For the older format, a sub-document left with only unknown values becomes unknown
//! as a whole, since the update may have created it; an array the `$v: 2` diff resized is unknown as a whole, since its
//! old length is not known.

use super::forwards::{Mismatch, OPERATOR_KEYS, child_of, child_of_mut, element_key, index_of, is_index};
use crate::history::text::mismatch_text;
use crate::history::types::{is_sub_document, is_unknown, object_of, unknown_value};
use datardo_shared::json::{Json, JsonObject};

/// The document before an update, from the document after it.
///
/// # Errors
///
/// The update is not one the oplog writes.
pub fn revert_update(after: &JsonObject, o: &JsonObject) -> Result<JsonObject, Mismatch> {
    let mut document = after.clone();
    if let Some(diff) = o.get("diff").and_then(Json::as_object) {
        revert_object_diff(&mut document, diff)?;
        return Ok(document);
    }
    if o.keys().any(|key| !OPERATOR_KEYS.contains(&key.as_str())) {
        let keys: Vec<&str> = o.keys().map(String::as_str).collect();
        return Err(Mismatch::new(mismatch_text::unknown_format(&keys.join(", "))));
    }
    let mut root = Json::Object(document);
    for path in object_of(o.get("$set")).keys().chain(object_of(o.get("$unset")).keys()) {
        let parts: Vec<&str> = path.split('.').collect();
        mark_unknown(&mut root, &parts);
    }
    Ok(match root {
        Json::Object(document) => document,
        _ => JsonObject::new(),
    })
}

/// Marks an element unknown, and the `null` the update may have padded the array with before it.
fn mark_element(array: &mut [Json], index: usize) {
    let Some(element) = array.get_mut(index) else {
        return;
    };
    *element = unknown_value();
    if index + 1 != array.len() {
        return;
    }
    for before in (0..index).rev() {
        if !array[before].is_null() {
            return;
        }
        array[before] = unknown_value();
    }
}

/// Whether the containers along a field path are there; `false` when the path is not there.
fn chain_is_there(root: &Json, parts: &[&str]) -> bool {
    let mut node = Some(root);
    for (at, key) in parts.iter().enumerate() {
        let fits = match node {
            Some(Json::Array(_)) => is_index(key),
            _ => is_sub_document(node),
        };
        if !fits {
            return false;
        }
        if at + 1 < parts.len() {
            node = child_of(node, key);
            if node.is_none() {
                // Missing in the document after: the update did not create it, so the path was not there before either.
                return false;
            }
        }
    }
    true
}

fn container_at<'a>(root: &'a Json, path: &[&str]) -> Option<&'a Json> {
    path.iter().try_fold(root, |node, key| child_of(Some(node), key))
}

fn container_at_mut<'a>(root: &'a mut Json, path: &[&str]) -> Option<&'a mut Json> {
    path.iter().try_fold(root, |node, key| child_of_mut(node, key))
}

fn set_in_container(container: &mut Json, key: &str, value: Json) {
    match container {
        Json::Array(items) => {
            if let Some(element) = index_of(key).and_then(|index| items.get_mut(index)) {
                *element = value;
            }
        }
        Json::Object(fields) => {
            fields.insert(key.to_owned(), value);
        }
        _ => {}
    }
}

/// Makes the value at a field path unknown, and the sub-documents left with unknown values only.
fn mark_unknown(root: &mut Json, parts: &[&str]) {
    let Some((key, path)) = parts.split_last() else {
        return;
    };
    if !chain_is_there(root, parts) {
        return;
    }
    let Some(container) = container_at_mut(root, path) else {
        return;
    };
    match container {
        Json::Array(items) => {
            if let Some(index) = index_of(key).filter(|index| *index < items.len()) {
                mark_element(items, index);
            }
            return;
        }
        Json::Object(fields) => {
            fields.insert((*key).to_owned(), unknown_value());
        }
        _ => return,
    }
    for at in (1..parts.len()).rev() {
        let all_unknown = match container_at(root, &parts[..at]) {
            Some(Json::Object(fields)) => fields.values().all(|value| is_unknown(Some(value))),
            _ => false,
        };
        if !all_unknown {
            return;
        }
        let Some(parent) = container_at_mut(root, &parts[..at - 1]) else {
            return;
        };
        set_in_container(parent, parts[at - 1], unknown_value());
    }
}

/// Undoes a `$v: 2` diff in place: what it updated, deleted or added becomes unknown; changes inside are walked.
fn revert_object_diff(document: &mut JsonObject, diff: &JsonObject) -> Result<(), Mismatch> {
    for section in ["u", "d", "i"] {
        for field in object_of(diff.get(section)).keys() {
            document.insert(field.clone(), unknown_value());
        }
    }
    for (key, value) in diff {
        if key == "d" || key == "u" || key == "i" {
            continue;
        }
        let Some(field) = key.strip_prefix('s') else {
            return Err(Mismatch::new(mismatch_text::unknown_section(key)));
        };
        let current = document.get_mut(field).map(std::mem::take);
        let reverted = revert_sub_diff(current, object_of(Some(value)))?;
        document.insert(field.to_owned(), reverted);
    }
    Ok(())
}

fn revert_sub_diff(value: Option<Json>, diff: &JsonObject) -> Result<Json, Mismatch> {
    if diff.get("a") == Some(&Json::Bool(true)) {
        return match value {
            Some(Json::Array(items)) => revert_array_diff(items, diff),
            _ => Ok(unknown_value()),
        };
    }
    if !is_sub_document(value.as_ref()) {
        return Ok(unknown_value());
    }
    let Some(Json::Object(mut object)) = value else {
        return Ok(unknown_value());
    };
    revert_object_diff(&mut object, diff)?;
    Ok(Json::Object(object))
}

/// Undoes an array diff in place; a resized array is unknown as a whole.
fn revert_array_diff(mut array: Vec<Json>, diff: &JsonObject) -> Result<Json, Mismatch> {
    if diff.contains_key("l") {
        return Ok(unknown_value());
    }
    for (key, value) in diff {
        if key == "a" {
            continue;
        }
        let Some((letter, digits)) = element_key(key) else {
            return Err(Mismatch::new(mismatch_text::unknown_array_section(key)));
        };
        // A position past those of any array is past this one.
        let Some(index) = digits.parse::<usize>().ok().filter(|index| *index < array.len()) else {
            continue;
        };
        if letter == 'u' {
            mark_element(&mut array, index);
        } else {
            let element = std::mem::take(&mut array[index]);
            array[index] = revert_sub_diff(Some(element), object_of(Some(value)))?;
        }
    }
    Ok(Json::Array(array))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Json) -> JsonObject {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn makes_unknown_what_an_update_of_the_older_format_changed() {
        let unknown = unknown_value();
        let after = object(json!({ "a": 1, "sub": { "x": 1 }, "items": [1, null, null, 4], "keep": 2 }));
        let o = object(json!({ "$set": { "sub.x": 2, "items.3": 4 }, "$unset": { "a": true } }));
        assert_eq!(
            revert_update(&after, &o).map(Json::Object),
            Ok(json!({ "a": unknown, "sub": unknown, "items": [1, unknown, unknown, unknown], "keep": 2 }))
        );
    }

    #[test]
    fn makes_unknown_what_a_v2_diff_changed() {
        let unknown = unknown_value();
        let after = object(json!({ "b": 3, "items": [1, { "q": 2 }], "sized": [1], "c": 4 }));
        let o = object(json!({
            "$v": 2,
            "diff": { "d": { "a": false }, "u": { "b": 3 }, "i": { "c": 4 }, "sitems": { "a": true, "s1": { "u": { "q": 2 } } }, "ssized": { "a": true, "l": 1 } }
        }));
        assert_eq!(
            revert_update(&after, &o).map(Json::Object),
            Ok(json!({ "b": unknown, "items": [1, { "q": unknown }], "sized": unknown, "c": unknown, "a": unknown }))
        );
        let o = object(json!({ "diff": { "x": {} } }));
        assert_eq!(revert_update(&after, &o), Err(Mismatch::new("Unknown diff section x")));
    }
}
