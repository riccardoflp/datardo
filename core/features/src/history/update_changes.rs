//! Ported from `src/features/history/update-changes.ts`
//! Feature: history.update-changes
//!
//! Reads from the `o` of an update's oplog entry the field paths it set, those it unset and the arrays it resized, for
//! the **changes** column: from the `$v: 2` diff, or from `$set` and `$unset` of the older format. A replacement has
//! none.

use super::text::changes_text;
use super::types::{UpdateChanges, has_operators, number_of, object_of};
use crate::javascript::json_text;
use datardo_shared::json::JsonObject;
use datardo_shared::text_units::js_number_text;

/// Whether a key is `u` followed by digits.
fn is_element_update(key: &str) -> bool {
    key.strip_prefix('u').is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Walks one section of a `$v: 2` diff, its field paths after `prefix`.
fn walk(diff: &JsonObject, prefix: &str, into: &mut UpdateChanges) {
    for (key, value) in diff {
        if key == "u" || key == "i" {
            into.set.extend(object_of(Some(value)).keys().map(|field| format!("{prefix}{field}")));
        } else if key == "d" {
            into.unset.extend(object_of(Some(value)).keys().map(|field| format!("{prefix}{field}")));
        } else if key == "l" {
            let array = prefix.strip_suffix('.').unwrap_or(prefix);
            let length = number_of(Some(value)).map_or_else(|| json_text(value), js_number_text);
            into.truncated.push(changes_text::resized_to(array, &length));
        } else if is_element_update(key) {
            into.set.push(format!("{prefix}{}", &key[1..]));
        } else if let Some(field) = key.strip_prefix('s').filter(|field| !field.is_empty()) {
            walk(object_of(Some(value)), &format!("{prefix}{field}."), into);
        }
    }
}

/// Feature: history.update-changes — what an update set, unset and resized; `None` for a replacement.
#[must_use]
pub fn update_changes(o: &JsonObject) -> Option<UpdateChanges> {
    let mut into = UpdateChanges::default();
    if let Some(diff) = o.get("diff").and_then(|diff| diff.as_object()) {
        walk(diff, "", &mut into);
    } else if has_operators(o) {
        into.set.extend(object_of(o.get("$set")).keys().cloned());
        into.unset.extend(object_of(o.get("$unset")).keys().cloned());
    } else {
        return None;
    }
    Some(into)
}

/// The text of the **changes** column of an update: *set a, b · unset c · resized items to 2*, or *no change*.
#[must_use]
pub fn update_changes_text(changes: &UpdateChanges) -> String {
    let mut parts = Vec::new();
    if !changes.set.is_empty() {
        parts.push(changes_text::set(&changes.set.join(", ")));
    }
    if !changes.unset.is_empty() {
        parts.push(changes_text::unset(&changes.unset.join(", ")));
    }
    if !changes.truncated.is_empty() {
        parts.push(changes_text::resized(&changes.truncated.join(", ")));
    }
    if parts.is_empty() { changes_text::NO_CHANGE.to_owned() } else { parts.join(" · ") }
}

#[cfg(test)]
mod history_update_changes {
    use super::*;
    use serde_json::json;

    fn int(value: i64) -> serde_json::Value {
        json!({ "$numberInt": value.to_string() })
    }

    fn changes_of(o: serde_json::Value) -> String {
        let o = o.as_object().cloned().unwrap_or_default();
        update_changes(&o).map(|changes| update_changes_text(&changes)).unwrap_or_default()
    }

    #[test]
    fn reads_the_fields_an_update_set_and_unset_and_the_arrays_it_resized() {
        assert_eq!(
            changes_of(json!({ "$v": int(2), "diff": { "d": { "note": false }, "u": { "status": "paid" } } })),
            "set status · unset note"
        );
        assert_eq!(
            changes_of(json!({ "$v": int(2), "diff": { "sitems": { "a": true, "l": int(2) } } })),
            "resized items to 2"
        );
        assert_eq!(
            changes_of(json!({
                "$v": int(2),
                "diff": { "i": { "address": { "city": "Rome" } }, "sitems": { "a": true, "s1": { "u": { "qty": int(5) } } } },
            })),
            "set address, items.1.qty"
        );
    }

    #[test]
    fn reads_the_update_operators_of_the_oldest_servers_and_says_when_nothing_changed() {
        assert_eq!(
            changes_of(json!({ "$set": { "status": "paid" }, "$unset": { "note": true } })),
            "set status · unset note"
        );
        assert_eq!(changes_of(json!({ "$v": int(2), "diff": {} })), "no change");
    }
}
