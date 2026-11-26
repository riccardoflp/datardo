//! Ported from `src/features/aggregate/mongosh/format.ts`
//! Writes a value, given as canonical Extended JSON, as mongosh syntax that `query.parse` reads back with the
//! same type: `5` an `Int32`, `Double(5)` a `Double`, `NumberLong(5)` an `Int64`, `NumberDecimal("5")` a `Decimal128`.
//!
//! This is the stand-in for `query.format` (M9) that the pipeline editor needs, with the card's function
//! `formattedValue(value, layout)` and its layouts **one line**, **filter** and **pretty**, until the two are merged.
//! The pretty layout is Mongoster's `prettyShell`: a value stays on one line when it fits the width from the
//! indentation of its line, which is what the texts of the aggregate cards show. Widths count UTF-16 code units, as
//! JavaScript's `length` does.

use datardo_shared::js::{LAST_TIME, base64_decode, iso_string, js_number_text, json_quoted, json_text_of, parse_int_hex, string_to_number, utf16_length};
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};

/// How a value is laid out: on one line, or pretty within a width from an indentation of `level` × 2 spaces.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Layout {
    /// On one line.
    OneLine,
    /// A filter: on one line when it fits [`FILTER_WIDTH`], otherwise one top-level field per line.
    Filter,
    /// Pretty within a width.
    Pretty {
        /// The width.
        width: usize,
        /// The indentation, in steps of two spaces; 0 when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        level: Option<usize>,
    },
}

/// The longest filter that stays on one line in the **filter** layout.
pub const FILTER_WIDTH: usize = 70;

/// The width of the pretty layout unless the caller gives another (`query.format`).
pub const PRETTY_WIDTH: usize = 76;

/// Whether a key is `[A-Za-z_$][\w$]*`.
fn is_identifier(key: &str) -> bool {
    let mut bytes = key.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_alphabetic() || first == b'_' || first == b'$')
        && bytes.all(|each| each.is_ascii_alphanumeric() || each == b'_' || each == b'$')
}

/// A key without quotes when it is an identifier, otherwise in double quotes.
#[must_use]
pub fn key_text(key: &str) -> String {
    if is_identifier(key) { key.to_owned() } else { json_quoted(key) }
}

fn hex_of_base64(base64: &str) -> String {
    // `atob` throws on a text that is not base64, out of the formatter; no digits are written here instead.
    base64_decode(base64).map(|bytes| bytes.iter().map(|byte| format!("{byte:02x}")).collect()).unwrap_or_default()
}

fn double_value_text(digits: &str) -> String {
    let number = string_to_number(digits);
    if !number.is_finite() {
        return js_number_text(number);
    }
    if number == 0.0 && number.is_sign_negative() {
        return "Double(-0)".to_owned();
    }
    if number.fract() == 0.0 { format!("Double({})", js_number_text(number)) } else { js_number_text(number) }
}

fn long_text(digits: &str) -> String {
    let number = string_to_number(digits);
    let safe = number.is_finite() && number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0;
    if safe { format!("NumberLong({digits})") } else { format!("NumberLong({})", json_quoted(digits)) }
}

fn date_text(inner: &Json) -> Option<String> {
    let milliseconds = inner.as_object()?.get("$numberLong")?.as_str()?;
    let time = string_to_number(milliseconds);
    if !time.is_finite() || time.abs() > LAST_TIME {
        return Some(format!("new Date({milliseconds})"));
    }
    Some(format!("ISODate({})", json_quoted(&iso_string(time).unwrap_or_default())))
}

fn binary_text(inner: &Json) -> Option<String> {
    let inner = inner.as_object()?;
    let base64 = inner.get("base64")?.as_str()?;
    let sub_type = parse_int_hex(inner.get("subType")?.as_str()?);
    let hex = if sub_type == 3.0 || sub_type == 4.0 { hex_of_base64(base64) } else { String::new() };
    if hex.len() == 32 {
        let parts = [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]];
        return Some(format!("UUID(\"{}\")", parts.join("-")));
    }
    Some(format!("BinData({}, {})", js_number_text(sub_type), json_quoted(base64)))
}

fn regex_text(inner: &Json) -> Option<String> {
    let inner = inner.as_object()?;
    let pattern = inner.get("pattern")?.as_str()?;
    let mut written = String::with_capacity(pattern.len());
    let mut characters = pattern.chars();
    while let Some(each) = characters.next() {
        match each {
            '\\' => {
                written.push('\\');
                if let Some(next) = characters.next() {
                    written.push(next);
                }
            }
            '/' => written.push_str("\\/"),
            other => written.push(other),
        }
    }
    let options = inner.get("options").and_then(Json::as_str).unwrap_or("");
    Some(format!("/{written}/{options}"))
}

/// `JSON.stringify` of a field that may be absent, in a template: `undefined` then.
fn field_json(object: &JsonObject, key: &str) -> String {
    json_text_of(object.get(key))
}

fn timestamp_text(inner: &Json) -> Option<String> {
    let inner = inner.as_object()?;
    Some(format!("Timestamp({{ t: {}, i: {} }})", field_json(inner, "t"), field_json(inner, "i")))
}

/// A value of a BSON type from its wrapper, `{ $oid: "…" }`; `None` for a document.
fn typed_text(value: &JsonObject) -> Option<String> {
    if value.len() == 2
        && let Some(Json::String(code)) = value.get("$code")
        && let Some(scope) = value.get("$scope")
    {
        return Some(format!("Code({}, {})", json_quoted(code), one_line(scope)));
    }
    let mut entries = value.iter();
    let (Some((key, inner)), None) = (entries.next(), entries.next()) else {
        return None;
    };
    let string = inner.as_str();
    match key.as_str() {
        "$oid" => string.map(|text| format!("ObjectId({})", json_quoted(text))),
        "$numberInt" => string.map(str::to_owned),
        "$numberDouble" => string.map(double_value_text),
        "$numberLong" => string.map(long_text),
        "$numberDecimal" => string.map(|text| format!("NumberDecimal({})", json_quoted(text))),
        "$date" => date_text(inner),
        "$binary" => binary_text(inner),
        "$regularExpression" => regex_text(inner),
        "$timestamp" => timestamp_text(inner),
        "$minKey" => Some("MinKey()".to_owned()),
        "$maxKey" => Some("MaxKey()".to_owned()),
        "$undefined" => Some("undefined".to_owned()),
        "$symbol" => string.map(|text| format!("BSONSymbol({})", json_quoted(text))),
        "$code" => string.map(|text| format!("Code({})", json_quoted(text))),
        _ => None,
    }
}

/// Whether a value is of a BSON type written by a helper (`ObjectId("…")`, `5`), not a document or a list.
#[must_use]
pub fn is_typed_value(value: &Json) -> bool {
    value.as_object().is_some_and(|object| typed_text(object).is_some())
}

/// Whether a value is a document or a list that the pretty layout may open on several lines.
fn is_container(value: &Json) -> bool {
    match value {
        Json::Array(items) => !items.is_empty(),
        Json::Object(object) => !object.is_empty() && typed_text(object).is_none(),
        _ => false,
    }
}

/// The value on one line: `{ a: 1, b: [1, 2] }`, a space inside the braces and none inside the brackets.
fn one_line(value: &Json) -> String {
    match value {
        Json::Null => "null".to_owned(),
        Json::Bool(flag) => flag.to_string(),
        Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => json_quoted(text),
        Json::Array(items) => format!("[{}]", items.iter().map(one_line).collect::<Vec<_>>().join(", ")),
        Json::Object(object) => {
            if let Some(typed) = typed_text(object) {
                return typed;
            }
            if object.is_empty() {
                return "{}".to_owned();
            }
            let entries: Vec<String> =
                object.iter().map(|(key, item)| format!("{}: {}", key_text(key), one_line(item))).collect();
            format!("{{ {} }}", entries.join(", "))
        }
    }
}

fn pretty(value: &Json, level: usize, width: usize) -> String {
    let single = one_line(value);
    let pad = "  ".repeat(level);
    if pad.len() + utf16_length(&single) <= width || !is_container(value) {
        return single;
    }
    let (lines, open, close): (Vec<String>, char, char) = match value {
        Json::Array(items) => {
            (items.iter().map(|item| format!("{pad}  {}", pretty(item, level + 1, width))).collect(), '[', ']')
        }
        Json::Object(object) => (
            object
                .iter()
                .map(|(key, item)| format!("{pad}  {}: {}", key_text(key), pretty(item, level + 1, width)))
                .collect(),
            '{',
            '}',
        ),
        _ => return single,
    };
    format!("{open}\n{}\n{pad}{close}", lines.join(",\n"))
}

/// A filter on one line when it fits 70 characters, otherwise one top-level field per line, each on one line.
fn filter(value: &Json) -> String {
    let single = one_line(value);
    let Json::Object(object) = value else {
        return single;
    };
    if utf16_length(&single) <= FILTER_WIDTH || !is_container(value) {
        return single;
    }
    let lines: Vec<String> =
        object.iter().map(|(key, item)| format!("  {}: {}", key_text(key), one_line(item))).collect();
    format!("{{\n{}\n}}", lines.join(",\n"))
}

/// The value as mongosh syntax in a layout: the card's `formattedValue` of `query.format`.
#[must_use]
pub fn formatted_value(value: &Json, layout: Layout) -> String {
    match layout {
        Layout::OneLine => one_line(value),
        Layout::Filter => filter(value),
        Layout::Pretty { width, level } => pretty(value, level.unwrap_or(0), width),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_values_of_bson_types_with_their_helpers() {
        let value = json!({
            "_id": { "$oid": "65f1c0de65f1c0de65f1c0de" },
            "n": { "$numberInt": "5" },
            "d": { "$numberDouble": "5.0" },
            "l": { "$numberLong": "5" },
            "at": { "$date": { "$numberLong": "0" } },
            "u": { "$binary": { "base64": "AAECAwQFBgcICQoLDA0ODw==", "subType": "04" } },
            "r": { "$regularExpression": { "pattern": "a/b", "options": "i" } },
            "my key": [1, 2],
        });
        assert_eq!(
            formatted_value(&value, Layout::OneLine),
            "{ _id: ObjectId(\"65f1c0de65f1c0de65f1c0de\"), n: 5, d: Double(5), l: NumberLong(5), \
             at: ISODate(\"1970-01-01T00:00:00.000Z\"), u: UUID(\"00010203-0405-0607-0809-0a0b0c0d0e0f\"), \
             r: /a\\/b/i, \"my key\": [1, 2] }"
        );
    }
}
