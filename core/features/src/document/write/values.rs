//! Ported from `src/features/document/write/values.ts`
//! The values of documents as the document area reads them: canonical Extended JSON (R5.5), where a value of a BSON
//! type is a wrapper (`{ $oid: "…" }`, `{ $numberLong: "7" }`) and a sub-document is any other object.

use crate::aggregate::mongosh::format::{Layout, PRETTY_WIDTH, formatted_value, is_typed_value};
use datardo_shared::js::{js_entries, json_text, string_to_number};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_trim;

/// Whether a value is a sub-document: an object that is not the wrapper of a BSON type.
#[must_use]
pub fn is_document_value(value: &Json) -> bool {
    value.is_object() && !is_typed_value(value)
}

/// The sub-document a value is, or `None` when it is not one.
#[must_use]
pub fn document_value(value: &Json) -> Option<&JsonObject> {
    if is_typed_value(value) { None } else { value.as_object() }
}

/// Whether two values are the same, byte for byte: the same types, the same values, the fields in the same order.
#[must_use]
pub fn is_same_value(first: Option<&Json>, second: Option<&Json>) -> bool {
    match (first, second) {
        (Some(first), Some(second)) => json_text(first) == json_text(second),
        _ => false,
    }
}

/// A value on one line in mongosh syntax: `7`, `ObjectId("65f1…")`, `{ city: "Rome" }`.
#[must_use]
pub fn one_line_text(value: &Json) -> String {
    formatted_value(value, Layout::OneLine)
}

/// A value in mongosh syntax as the inspector, the document tab and the editor of a cell show it (76 columns).
#[must_use]
pub fn pretty_text(value: &Json) -> String {
    formatted_value(value, Layout::Pretty { width: PRETTY_WIDTH, level: None })
}

/// A document in mongosh syntax with one field a line, indented by two spaces at each level, as the document tab, the
/// text of the inspector and the copy of **Duplicate…** write it (as Mongoster wrote them, whatever their width).
#[must_use]
pub fn document_text(document: &Json) -> String {
    formatted_value(document, Layout::Pretty { width: 0, level: None })
}

/// The value at a path of field names and array positions; `None` when it is missing.
#[must_use]
pub fn value_at_path<'a, S: AsRef<str>>(document: &'a Json, path: &[S]) -> Option<&'a Json> {
    path.iter().try_fold(document, |current, segment| child_of(current, segment.as_ref()))
}

fn child_of<'a>(value: &'a Json, segment: &str) -> Option<&'a Json> {
    if let Json::Array(items) = value {
        if segment.is_empty() || !segment.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        return segment.parse::<usize>().ok().and_then(|index| items.get(index));
    }
    document_value(value).and_then(|document| document.get(segment))
}

/// The document without its `_id`, its other fields in their order.
#[must_use]
pub fn without_id(document: &JsonObject) -> JsonObject {
    js_entries(document)
        .into_iter()
        .filter(|(key, _)| key.as_str() != "_id")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// The number of a reply, written as a number or as Extended JSON (`{ $numberInt: "3" }`); `None` otherwise.
#[must_use]
pub fn number_of(value: Option<&Json>) -> Option<f64> {
    let value = value?;
    if let Json::Number(number) = value {
        return number.as_f64();
    }
    let record = value.as_object()?;
    // `??`: the first of them that is neither absent nor null.
    let inner = ["$numberInt", "$numberLong", "$numberDouble"]
        .iter()
        .find_map(|key| record.get(*key).filter(|each| !each.is_null()))?;
    let text = inner.as_str()?;
    let number = string_to_number(text);
    (!js_trim(text).is_empty() && !number.is_nan()).then_some(number)
}

/// A count of a reply of the driver, `deletedCount` of `{ deletedCount: { $numberInt: "3" } }`; 0 when absent.
#[must_use]
pub fn reply_count(reply: Option<&Json>, name: &str) -> f64 {
    reply.and_then(Json::as_object).and_then(|reply| number_of(reply.get(name))).unwrap_or(0.0)
}

/// The documents of a reply that is a list of them (a `find`); empty otherwise.
#[must_use]
pub fn reply_documents(reply: Option<&Json>) -> Vec<&JsonObject> {
    match reply {
        Some(Json::Array(items)) => items.iter().filter_map(Json::as_object).collect(),
        _ => Vec::new(),
    }
}
