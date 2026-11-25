//! Ported from `src/features/query/mongosh/object-text.ts`
//! The object of a field of the bar, for the features that change one entry of it and write it again
//! (`query.add-condition`, `query.add-sort`, `query.add-projection`).

use crate::query::mongosh::ejson::{JsonObject, js_ordered, subdocument};
use crate::query::parse::parsed_value;
use crate::query::text;
use datardo_shared::json::Json;
use datardo_shared::text_units::js_trim;

/// A text changed, or why it could not be.
pub type Changed = Result<String, String>;

/// The object of a text: empty for an empty text; the error of `query.parse`, or *must be an object*.
///
/// # Errors
/// The message of why the text is not an object.
pub fn object_of_text(written: &str, now: f64) -> Result<JsonObject, String> {
    if js_trim(written).is_empty() {
        return Ok(JsonObject::new());
    }
    let parsed = parsed_value(written, now, &|| "000000000000000000000000".to_owned());
    match parsed {
        Err(error) => Err(error.message),
        Ok(value) => subdocument(Some(&value)).cloned().ok_or_else(|| text::parse::NOT_OBJECT.to_owned()),
    }
}

/// The object with one entry set: in its place when the key is there, after the others when not.
#[must_use]
pub fn with_entry(object: &JsonObject, key: &str, value: Json) -> JsonObject {
    let mut entries = object.clone();
    entries.insert(key.to_owned(), value);
    js_ordered(entries)
}

/// The object without the entries whose key is refused.
#[must_use]
pub fn without_entries(object: &JsonObject, drop: impl Fn(&str, &Json) -> bool) -> JsonObject {
    js_ordered(
        object
            .iter()
            .filter(|(key, value)| !drop(key, value))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}
