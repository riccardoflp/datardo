//! Ported from `src/features/history/rebuild/forwards.ts`
//! Applying an update's oplog entry to the document before it, as the server does (`history.versions`, rule 2): `$set`
//! and `$unset` by field path, or the `$v: 2` diff section by section. A `$set` beyond the end of an array pads it with
//! `null`; a `$unset` of an element of an array leaves `null` in its place. Where the update cannot be applied, a
//! [`Mismatch`] says why, and the version is not rebuilt.

use crate::history::text::mismatch_text;
use crate::history::types::{is_sub_document, number_of, object_of};
use datardo_shared::json::{Json, JsonObject};
use std::collections::BTreeMap;

/// An update that does not fit the document as it is known: the message says why.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Mismatch {
    /// Why.
    pub message: String,
}

impl Mismatch {
    /// A mismatch with its message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into() }
    }
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Mismatch {}

/// The keys an update of the older format may have.
pub const OPERATOR_KEYS: [&str; 3] = ["$v", "$set", "$unset"];

/// Whether a key is a position of an array, as `/^\d+$/` reads it.
pub(crate) fn is_index(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_digit())
}

/// A position, as `Number` reads digits; `None` past the positions an array can have here.
pub(crate) fn index_of(key: &str) -> Option<usize> {
    if is_index(key) { key.parse().ok() } else { None }
}

pub(crate) fn is_container(value: Option<&Json>) -> bool {
    matches!(value, Some(Json::Array(_))) || is_sub_document(value)
}

/// The document after an update's `o`.
///
/// # Errors
///
/// The update does not fit the document.
pub fn apply_update(document: &JsonObject, o: &JsonObject) -> Result<JsonObject, Mismatch> {
    if let Some(diff) = o.get("diff").and_then(Json::as_object) {
        return apply_object_diff(document, diff);
    }
    if o.keys().any(|key| !OPERATOR_KEYS.contains(&key.as_str())) {
        let keys: Vec<&str> = o.keys().map(String::as_str).collect();
        return Err(Mismatch::new(mismatch_text::unknown_format(&keys.join(", "))));
    }
    let mut after = Json::Object(document.clone());
    for (path, value) in object_of(o.get("$set")) {
        let parts: Vec<&str> = path.split('.').collect();
        set_path(&mut after, &parts, 0, value.clone())?;
    }
    for path in object_of(o.get("$unset")).keys() {
        let parts: Vec<&str> = path.split('.').collect();
        unset_path(&mut after, &parts);
    }
    Ok(match after {
        Json::Object(after) => after,
        _ => JsonObject::new(),
    })
}

/// Sets the value at `parts[at..]` under `node`: the containers of a step created when missing, an array padded up to
/// the position.
fn set_path(node: &mut Json, parts: &[&str], at: usize, value: Json) -> Result<(), Mismatch> {
    let key = parts.get(at).copied().unwrap_or("");
    let last = at + 1 >= parts.len();
    let cannot_hold = || Mismatch::new(mismatch_text::cannot_hold_fields(&parts.get(..=at).unwrap_or(parts).join(".")));
    let child = match node {
        Json::Array(items) => {
            let Some(position) = index_of(key) else {
                return Err(Mismatch::new(mismatch_text::not_an_index(key)));
            };
            while items.len() < position {
                items.push(Json::Null);
            }
            if last {
                if position == items.len() {
                    items.push(value);
                } else {
                    items[position] = value;
                }
                return Ok(());
            }
            if position == items.len() {
                items.push(Json::Object(JsonObject::new()));
            }
            &mut items[position]
        }
        Json::Object(fields) => {
            if last {
                fields.insert(key.to_owned(), value);
                return Ok(());
            }
            let child = fields.entry(key.to_owned()).or_insert(Json::Null);
            if child.is_null() {
                *child = Json::Object(JsonObject::new());
            }
            child
        }
        _ => return Err(cannot_hold()),
    };
    if !is_container(Some(child)) {
        return Err(cannot_hold());
    }
    set_path(child, parts, at + 1, value)
}

/// The value at the next step of a field path.
#[must_use]
pub fn child_of<'a>(node: Option<&'a Json>, key: &str) -> Option<&'a Json> {
    match node {
        Some(Json::Array(items)) => index_of(key).and_then(|index| items.get(index)),
        Some(Json::Object(fields)) if is_sub_document(node) => fields.get(key),
        _ => None,
    }
}

/// The value at the next step of a field path, to change it.
pub(crate) fn child_of_mut<'a>(node: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    if !matches!(node, Json::Array(_)) && !is_sub_document(Some(node)) {
        return None;
    }
    match node {
        Json::Array(items) => index_of(key).and_then(|index| items.get_mut(index)),
        Json::Object(fields) => fields.get_mut(key),
        _ => None,
    }
}

fn unset_path(root: &mut Json, parts: &[&str]) {
    let Some((last, before)) = parts.split_last() else {
        return;
    };
    let mut node = root;
    for key in before {
        let Some(child) = child_of_mut(node, key) else {
            return;
        };
        if !is_container(Some(child)) {
            return;
        }
        node = child;
    }
    if let Json::Array(items) = node {
        if let Some(index) = index_of(last).filter(|index| *index < items.len()) {
            items[index] = Json::Null;
        }
    } else if is_container(Some(node)) {
        // A field that is not there is left as it is, as the server does.
        if let Json::Object(fields) = node {
            fields.shift_remove(*last);
        }
    }
}

/// The sections `s<field>` of a diff, by field, in their order.
fn sub_diffs_of(diff: &JsonObject) -> Result<Vec<(String, &JsonObject)>, Mismatch> {
    let mut sections = Vec::new();
    for (key, value) in diff {
        if key == "d" || key == "u" || key == "i" {
            continue;
        }
        let Some(field) = key.strip_prefix('s') else {
            return Err(Mismatch::new(mismatch_text::unknown_section(key)));
        };
        sections.push((field.to_owned(), object_of(Some(value))));
    }
    Ok(sections)
}

/// The `$v: 2` diff of a sub-document: `d` deletes, `u` updates in place, `i` adds at the end, `s<field>` inside.
fn apply_object_diff(document: &JsonObject, diff: &JsonObject) -> Result<JsonObject, Mismatch> {
    let deleted = object_of(diff.get("d"));
    let updated = object_of(diff.get("u"));
    let inserted = object_of(diff.get("i"));
    let inside = sub_diffs_of(diff)?;
    let changed = deleted.keys().chain(updated.keys()).chain(inside.iter().map(|(field, _)| field));
    for field in changed {
        if !document.contains_key(field) {
            return Err(Mismatch::new(mismatch_text::missing_field(field)));
        }
    }
    let mut after = JsonObject::new();
    for (field, value) in document {
        if deleted.contains_key(field) || inserted.contains_key(field) {
            continue;
        }
        let sub = inside.iter().find(|(each, _)| each == field).map(|(_, sub)| *sub);
        let changed = match (updated.get(field), sub) {
            (Some(updated), _) => updated.clone(),
            (None, None) => value.clone(),
            (None, Some(sub)) => apply_sub_diff(value, sub)?,
        };
        after.insert(field.clone(), changed);
    }
    for (field, value) in inserted {
        after.insert(field.clone(), value.clone());
    }
    Ok(after)
}

fn apply_sub_diff(value: &Json, diff: &JsonObject) -> Result<Json, Mismatch> {
    if diff.get("a") == Some(&Json::Bool(true)) {
        let Json::Array(items) = value else {
            return Err(Mismatch::new(mismatch_text::NOT_AN_ARRAY));
        };
        return apply_array_diff(items, diff);
    }
    match value {
        Json::Object(object) if is_sub_document(Some(value)) => apply_object_diff(object, diff).map(Json::Object),
        _ => Err(Mismatch::new(mismatch_text::NOT_A_SUB_DOCUMENT)),
    }
}

enum ElementChange<'a> {
    Update(&'a Json),
    Inside(&'a JsonObject),
}

/// A key `u<n>` or `s<n>` of an array diff: the letter and the position.
pub(crate) fn element_key(key: &str) -> Option<(char, &str)> {
    let mut letters = key.chars();
    let letter = letters.next().filter(|letter| *letter == 'u' || *letter == 's')?;
    let digits = letters.as_str();
    is_index(digits).then_some((letter, digits))
}

fn element_changes(diff: &JsonObject) -> Result<BTreeMap<usize, ElementChange<'_>>, Mismatch> {
    let mut changes = BTreeMap::new();
    for (key, value) in diff {
        if key == "a" || key == "l" {
            continue;
        }
        let unknown = || Mismatch::new(mismatch_text::unknown_array_section(key));
        let (letter, digits) = element_key(key).ok_or_else(unknown)?;
        // A position past those of any array is not read as one.
        let index: usize = digits.parse().map_err(|_| unknown())?;
        let change =
            if letter == 'u' { ElementChange::Update(value) } else { ElementChange::Inside(object_of(Some(value))) };
        changes.insert(index, change);
    }
    Ok(changes)
}

/// The `$v: 2` diff of an array: `l` the new length, `u<n>` a new element, `s<n>` inside one; new slots are `null`.
fn apply_array_diff(array: &[Json], diff: &JsonObject) -> Result<Json, Mismatch> {
    let changes = element_changes(diff)?;
    #[allow(clippy::cast_precision_loss)]
    let largest = changes.keys().map(|index| index + 1).fold(array.len(), usize::max) as f64;
    let length = number_of(diff.get("l")).unwrap_or(largest);
    let mut after = Vec::new();
    let mut index = 0usize;
    #[allow(clippy::cast_precision_loss)]
    while (index as f64) < length {
        let change = changes.get(&index);
        if matches!(change, Some(ElementChange::Inside(_))) && index >= array.len() {
            return Err(Mismatch::new(mismatch_text::missing_element(index)));
        }
        after.push(element_after(array.get(index), change)?);
        index += 1;
    }
    Ok(Json::Array(after))
}

fn element_after(element: Option<&Json>, change: Option<&ElementChange<'_>>) -> Result<Json, Mismatch> {
    match change {
        None => Ok(element.cloned().unwrap_or(Json::Null)),
        Some(ElementChange::Update(value)) => Ok((*value).clone()),
        Some(ElementChange::Inside(diff)) => apply_sub_diff(element.unwrap_or(&Json::Null), diff),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Json) -> JsonObject {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn sets_and_unsets_by_field_path_padding_arrays() {
        let document = object(json!({ "a": 1, "items": [1], "sub": { "x": 1 } }));
        let o = object(
            json!({ "$set": { "items.3": 4, "sub.y": 2, "new.deep": true }, "$unset": { "a": true, "items.0": true } }),
        );
        assert_eq!(
            apply_update(&document, &o).map(Json::Object),
            Ok(json!({ "items": [null, null, null, 4], "sub": { "x": 1, "y": 2 }, "new": { "deep": true } }))
        );
        let o = object(json!({ "$set": { "a.b": 1 } }));
        assert_eq!(apply_update(&document, &o), Err(Mismatch::new("a can't hold fields")));
        let o = object(json!({ "$set": { "items.x": 1 } }));
        assert_eq!(apply_update(&document, &o), Err(Mismatch::new("x is not an index of an array")));
    }

    #[test]
    fn applies_a_v2_diff_section_by_section() {
        let document = object(json!({ "a": 1, "b": 2, "items": [1, { "q": 1 }], "sub": { "x": 1 } }));
        let o = object(json!({
            "$v": 2,
            "diff": { "d": { "a": false }, "u": { "b": 3 }, "i": { "c": 4 }, "sitems": { "a": true, "s1": { "u": { "q": 2 } }, "u2": 9 }, "ssub": { "i": { "y": 1 } } }
        }));
        assert_eq!(
            apply_update(&document, &o).map(Json::Object),
            Ok(json!({ "b": 3, "items": [1, { "q": 2 }, 9], "sub": { "x": 1, "y": 1 }, "c": 4 }))
        );
        let o = object(json!({ "diff": { "u": { "z": 1 } } }));
        assert_eq!(
            apply_update(&document, &o),
            Err(Mismatch::new("The diff changes z, which the document doesn't have"))
        );
        let o = object(json!({ "diff": { "sitems": { "a": true, "s5": { "u": { "q": 1 } } } } }));
        assert_eq!(
            apply_update(&document, &o),
            Err(Mismatch::new("The diff changes the element 5, which the array doesn't have"))
        );
        let o = object(json!({ "$v": 2, "other": 1 }));
        assert_eq!(apply_update(&document, &o), Err(Mismatch::new("Unknown update format: $v, other")));
    }
}
