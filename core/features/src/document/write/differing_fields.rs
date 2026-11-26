//! Ported from `src/features/document/write/differing-fields.ts`
//! How many fields differ between two documents whose fields are all known, counted as `history.diff` counts its rows
//! (M27): sub-documents field by field whatever their order, arrays of the same length element by element, anything
//! else as a whole, every BSON type counting. Until `history.diff` is written, `document.restore-version` counts with
//! this.

use super::values::document_value;
use datardo_shared::js::json_text;
use datardo_shared::json::{Json, JsonObject};

/// The value written with the fields of every sub-document in one order, so that the order does not count.
fn orderless(value: &Json) -> Json {
    if let Json::Array(items) = value {
        return Json::Array(items.iter().map(orderless).collect());
    }
    let Some(document) = document_value(value) else {
        return value.clone();
    };
    let mut keys: Vec<&String> = document.keys().collect();
    // `sort()` compares the texts by their UTF-16 code units.
    keys.sort_by(|first, second| first.encode_utf16().cmp(second.encode_utf16()));
    let ordered: JsonObject =
        keys.into_iter().map(|key| (key.clone(), orderless(document.get(key).unwrap_or(&Json::Null)))).collect();
    Json::Object(ordered)
}

fn is_same_whatever(first: &Json, second: &Json) -> bool {
    json_text(&orderless(first)) == json_text(&orderless(second))
}

fn differences(first: Option<&Json>, second: Option<&Json>) -> u64 {
    let (Some(first), Some(second)) = (first, second) else {
        return u64::from(first.is_some() != second.is_some());
    };
    if let (Some(first), Some(second)) = (document_value(first), document_value(second)) {
        let mut keys: Vec<&String> = first.keys().collect();
        keys.extend(second.keys().filter(|key| !first.contains_key(*key)));
        return keys.into_iter().map(|key| differences(first.get(key), second.get(key))).sum();
    }
    if let (Json::Array(first), Json::Array(second)) = (first, second)
        && first.len() == second.len()
    {
        return first.iter().zip(second).map(|(item, other)| differences(Some(item), Some(other))).sum();
    }
    u64::from(!is_same_whatever(first, second))
}

/// The number of fields that differ between two documents; 0 when they differ only in the order of their fields.
#[must_use]
pub fn differing_fields(before: &Json, after: &Json) -> u64 {
    differences(Some(before), Some(after))
}
