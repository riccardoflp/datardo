//! Ported from `src/features/playground/results/relaxed.ts`
//! A value of canonical Extended JSON as relaxed Extended JSON, for **Copy as JSON** (`playground.results`): numbers
//! that JSON can hold exactly as plain numbers, dates between 1970 and 9999 as ISO text, every other type as it is.
//! Follows the relaxed format of MongoDB's Extended JSON v2 specification.

use crate::query::mongosh::ejson::{js_entries, js_iso_string, js_string_to_number, json_quoted};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::text_units::js_number_text;

/// The largest integer a JavaScript number holds exactly (`Number.MAX_SAFE_INTEGER`).
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// The last millisecond of the year 9999.
const LAST_OF_9999: f64 = 253_402_300_799_999.0;

/// `{ [wrapper]: inner ?? null }`.
fn wrapped(wrapper: &str, inner: Option<&Json>) -> Json {
    let mut object = JsonObject::new();
    object.insert(wrapper.to_owned(), inner.cloned().unwrap_or(Json::Null));
    Json::Object(object)
}

/// `Number(digits)` of a text, `NaN` for anything else.
fn number_of_text(digits: Option<&Json>) -> f64 {
    match digits {
        Some(Json::String(text)) => js_string_to_number(text),
        _ => f64::NAN,
    }
}

fn is_safe_integer(number: f64) -> bool {
    number.is_finite() && number.trunc() == number && number.abs() <= MAX_SAFE_INTEGER
}

fn relaxed_number(digits: Option<&Json>, wrapper: &str) -> Json {
    let number = number_of_text(digits);
    if !number.is_finite() || (wrapper == "$numberLong" && !is_safe_integer(number)) {
        return wrapped(wrapper, digits);
    }
    // `Object.is(number, -0)`: a negative zero stays typed.
    if number == 0.0 && number.is_sign_negative() { wrapped(wrapper, digits) } else { js_number(number) }
}

fn relaxed_date(inner: Option<&Json>) -> Json {
    let milliseconds = match inner {
        Some(Json::Object(object)) => object.get("$numberLong"),
        _ => None,
    };
    let time = number_of_text(milliseconds);
    if !time.is_finite() || time < 0.0 || time > LAST_OF_9999 {
        return wrapped("$date", inner);
    }
    match js_iso_string(time) {
        Some(text) => wrapped("$date", Some(&Json::String(text))),
        None => wrapped("$date", inner),
    }
}

/// The value as relaxed Extended JSON.
#[must_use]
pub fn relaxed_value(value: &Json) -> Json {
    let object = match value {
        Json::Array(items) => return Json::Array(items.iter().map(relaxed_value).collect()),
        Json::Object(object) => object,
        _ => return value.clone(),
    };
    let entries = js_entries(object);
    if let [(first, item)] = entries.as_slice() {
        if matches!(first.as_str(), "$numberInt" | "$numberDouble" | "$numberLong") {
            return relaxed_number(Some(item), first);
        }
        if first.as_str() == "$date" {
            return relaxed_date(Some(item));
        }
        if first.starts_with('$') {
            return value.clone();
        }
    }
    Json::Object(entries.into_iter().map(|(key, item)| (key.clone(), relaxed_value(item))).collect())
}

/// The value as relaxed Extended JSON text, indented by two spaces.
#[must_use]
pub fn relaxed_text(value: &Json) -> String {
    let mut text = String::new();
    write_json(&relaxed_value(value), "", &mut text);
    text
}

/// A value as `JSON.stringify(value, null, 2)` writes it: numbers as JavaScript writes them, the keys of an object in
/// JavaScript's order.
fn write_json(value: &Json, indent: &str, text: &mut String) {
    match value {
        Json::Null => text.push_str("null"),
        Json::Bool(flag) => text.push_str(if *flag { "true" } else { "false" }),
        Json::Number(number) => text.push_str(&js_number_text(number.as_f64().unwrap_or(f64::NAN))),
        Json::String(item) => text.push_str(&json_quoted(item)),
        Json::Array(items) if items.is_empty() => text.push_str("[]"),
        Json::Array(items) => {
            let inner = format!("{indent}  ");
            text.push('[');
            for (index, item) in items.iter().enumerate() {
                text.push_str(if index == 0 { "\n" } else { ",\n" });
                text.push_str(&inner);
                write_json(item, &inner, text);
            }
            text.push('\n');
            text.push_str(indent);
            text.push(']');
        }
        Json::Object(object) if object.is_empty() => text.push_str("{}"),
        Json::Object(object) => {
            let inner = format!("{indent}  ");
            text.push('{');
            for (index, (key, item)) in js_entries(object).into_iter().enumerate() {
                text.push_str(if index == 0 { "\n" } else { ",\n" });
                text.push_str(&inner);
                text.push_str(&json_quoted(key));
                text.push_str(": ");
                write_json(item, &inner, text);
            }
            text.push('\n');
            text.push_str(indent);
            text.push('}');
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Deserialize)]
    struct Case {
        value: Json,
        text: String,
    }

    mod playground_results {
        use super::*;

        #[test]
        fn shows_the_documents_as_mongosh_text_with_json_and_copies_them_as_relaxed_extended_json() {
            // The part of the test that is this module's: the view's copy is `playground.results`'s.
            assert_eq!(relaxed_text(&json!({ "n": { "$numberInt": "5" } })), "{\n  \"n\": 5\n}");
            assert_eq!(
                relaxed_text(&json!([{ "_id": { "$oid": "64b7f0c2a1b2c3d4e5f60718" } }])),
                "[\n  {\n    \"_id\": {\n      \"$oid\": \"64b7f0c2a1b2c3d4e5f60718\"\n    }\n  }\n]"
            );
        }
    }

    mod relaxed {
        use super::*;

        #[test]
        fn writes_what_the_typescript_writes_for_every_value_of_the_fixture() {
            let cases: Vec<Case> =
                serde_json::from_str(include_str!("../../../tests/fixtures/playground/relaxed.json")).unwrap();
            for case in cases {
                assert_eq!(relaxed_text(&case.value), case.text, "{}", case.value);
            }
        }

        #[test]
        fn puts_the_indexes_of_an_object_first_as_javascript_does() {
            let value: Json = serde_json::from_str(r#"{ "b": 1, "2": { "$numberInt": "2" }, "1": [] }"#).unwrap();
            assert_eq!(relaxed_text(&value), "{\n  \"1\": [],\n  \"2\": 2,\n  \"b\": 1\n}");
            let keys: Vec<String> = relaxed_value(&value).as_object().unwrap().keys().cloned().collect();
            assert_eq!(keys, ["1", "2", "b"]);
        }
    }
}
