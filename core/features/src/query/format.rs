//! Ported from `src/features/query/format.ts`
//! Feature: query.format
//!
//! Writes values back as the text the user reads and can type again, in cells, the inspector, filters, the steps of a
//! confirmation and what is copied. Every text is read back by `query.parse` as the same value of the same type: a
//! `Double` with a whole value is `Double(5)`, every `Int64` is `NumberLong(…)`.

use crate::query::mongosh::ejson::{
    BsonType, JsonObject, bytes_of_base64, date_milliseconds, hex_of_bytes, is_integer, js_entries, js_iso_string,
    js_string_to_number, js_time_clip, js_to_number, json_quoted, object_field, text_of_json, wrapper_type,
};
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};

/// How a value is laid out: on one line, as **Filter** writes it, within a width, or every entry on its own line.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    /// On one line.
    #[default]
    OneLine,
    /// As **Filter** writes it.
    Filter,
    /// Within a width.
    Pretty,
    /// Every entry on its own line.
    Indented,
}

/// The width of the **pretty** layout unless the caller gives another.
pub const PRETTY_WIDTH: usize = 76;

/// The longest filter kept on one line.
pub const LONGEST_FILTER_LINE: usize = 70;

/// The largest whole number a JavaScript number holds exactly: 9,007,199,254,740,991.
const SAFE_LIMIT: i128 = 9_007_199_254_740_991;

/// The length of a text as JavaScript counts it, in UTF-16 code units.
fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// A key without quotes when it is an identifier, otherwise in double quotes.
#[must_use]
pub fn key_text(key: &str) -> String {
    let mut characters = key.chars();
    let identifier = characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '$');
    if identifier { key.to_owned() } else { json_quoted(key) }
}

/// A string in double quotes with JSON's escapes.
#[must_use]
pub fn string_text(value: &str) -> String {
    json_quoted(value)
}

/// A regular expression's pattern as the body of `/…/`: its slashes escaped, its escapes kept.
#[must_use]
pub fn escape_slashes(pattern: &str) -> String {
    let mut written = String::with_capacity(pattern.len());
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                written.push('\\');
                if let Some(next) = characters.next() {
                    written.push(next);
                }
            }
            '/' => written.push_str("\\/"),
            _ => written.push(character),
        }
    }
    written
}

/// A `Double` as mongosh text: `42.5`, `Double(5)`, `NaN`, `Infinity`, `-Infinity`.
#[must_use]
pub fn double_shell_text(written: &str) -> String {
    let value = js_string_to_number(written);
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if value == 0.0 && value.is_sign_negative() {
        return "Double(-0)".to_owned();
    }
    if is_integer(value) { format!("Double({})", js_number_text(value)) } else { js_number_text(value) }
}

/// An `Int64` as mongosh text: `NumberLong(1204)`, or with its digits quoted beyond ±9,007,199,254,740,991.
#[must_use]
pub fn long_shell_text(digits: &str) -> String {
    let unsigned = digits.strip_prefix('-').unwrap_or(digits);
    if unsigned.is_empty() || !unsigned.bytes().all(|byte| byte.is_ascii_digit()) {
        return format!("NumberLong({})", json_quoted(digits));
    }
    match digits.parse::<i128>() {
        Ok(value) if (-SAFE_LIMIT..=SAFE_LIMIT).contains(&value) => format!("NumberLong({value})"),
        _ => format!("NumberLong(\"{digits}\")"),
    }
}

fn date_shell_text(value: &JsonObject) -> String {
    let milliseconds = date_milliseconds(&Json::Object(value.clone())).unwrap_or_else(|| "0".to_owned());
    let time = js_time_clip(js_string_to_number(&milliseconds));
    match js_iso_string(time) {
        Some(iso) if js_number_text(time) == milliseconds => format!("ISODate(\"{iso}\")"),
        _ => format!("new Date({milliseconds})"),
    }
}

fn uuid_text(hex: &str) -> String {
    let units: Vec<u16> = hex.encode_utf16().collect();
    let part = |from: usize, to: usize| {
        let to = to.min(units.len());
        String::from_utf16_lossy(units.get(from.min(to)..to).unwrap_or_default())
    };
    format!("UUID(\"{}-{}-{}-{}-{}\")", part(0, 8), part(8, 12), part(12, 16), part(16, 20), part(20, units.len()))
}

/// A number as JavaScript's `parseInt(text, 16)` reads it: spaces and a sign first, an optional `0x`, then as many
/// hexadecimal digits as there are; `NaN` when there is none.
fn parse_int_hex(text: &str) -> f64 {
    let text = text.trim_start_matches(datardo_shared::text_units::is_js_space);
    let negative = text.starts_with('-');
    let text = text.strip_prefix(['+', '-']).unwrap_or(text);
    let text = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text);
    let digits: String = text.chars().take_while(char::is_ascii_hexdigit).collect();
    let Some(value) = crate::query::mongosh::ejson::radix_to_f64(&digits, 4) else {
        return f64::NAN;
    };
    if negative { -value } else { value }
}

fn binary_shell_text(value: &JsonObject) -> String {
    if let Some(Json::String(uuid)) = value.get("$uuid") {
        return uuid_text(&uuid.replace('-', "").to_lowercase());
    }
    let inner = value.get("$binary");
    let base64 = text_of_json(object_field(inner, "base64"), "");
    let sub_type = parse_int_hex(&text_of_json(object_field(inner, "subType"), "0"));
    let bytes = bytes_of_base64(&base64);
    // Subtype 3 (the old UUID) stays BinData(3, …): written as UUID(…) it would be read back as subtype 4 (D32).
    if let Some(bytes) = bytes.filter(|bytes| sub_type == 4.0 && bytes.len() == 16) {
        return uuid_text(&hex_of_bytes(&bytes));
    }
    format!("BinData({}, {})", js_number_text(sub_type), json_quoted(&base64))
}

fn plain_part(value: Option<&Json>) -> String {
    js_number_text(js_to_number(value))
}

fn quoted_field(value: &JsonObject, key: &str) -> String {
    json_quoted(value.get(key).and_then(Json::as_str).unwrap_or_default())
}

/// The text of a typed value, or `None` for a document.
fn typed_text(value: &JsonObject, layout: Layout) -> Option<String> {
    Some(match wrapper_type(value)? {
        BsonType::ObjectId => format!("ObjectId({})", quoted_field(value, "$oid")),
        BsonType::Int => text_of_json(value.get("$numberInt"), ""),
        BsonType::Long => long_shell_text(&text_of_json(value.get("$numberLong"), "")),
        BsonType::Double => double_shell_text(&text_of_json(value.get("$numberDouble"), "")),
        BsonType::Decimal => format!("NumberDecimal({})", quoted_field(value, "$numberDecimal")),
        BsonType::Date => date_shell_text(value),
        BsonType::BinData => binary_shell_text(value),
        BsonType::Regex => {
            let inner = value.get("$regularExpression");
            format!(
                "/{}/{}",
                escape_slashes(&text_of_json(object_field(inner, "pattern"), "")),
                text_of_json(object_field(inner, "options"), "")
            )
        }
        BsonType::Timestamp => {
            let inner = value.get("$timestamp");
            format!(
                "Timestamp({{ t: {}, i: {} }})",
                plain_part(object_field(inner, "t")),
                plain_part(object_field(inner, "i"))
            )
        }
        BsonType::MinKey => "MinKey()".to_owned(),
        BsonType::MaxKey => "MaxKey()".to_owned(),
        BsonType::Undefined => "undefined".to_owned(),
        BsonType::Symbol => format!("BSONSymbol({})", quoted_field(value, "$symbol")),
        BsonType::Javascript => format!("Code({})", quoted_field(value, "$code")),
        BsonType::JavascriptWithScope => {
            let empty = Json::Object(JsonObject::new());
            let scope = value.get("$scope").unwrap_or(&empty);
            let layout = if layout == Layout::Indented { Layout::OneLine } else { layout };
            format!("Code({}, {})", quoted_field(value, "$code"), written(scope, layout, 0))
        }
        BsonType::String
        | BsonType::Bool
        | BsonType::Null
        | BsonType::Array
        | BsonType::Object
        | BsonType::DbPointer => return None,
    })
}

/// A value on one line.
fn one_line(value: &Json) -> String {
    written(value, Layout::OneLine, 0)
}

fn written(value: &Json, layout: Layout, level: usize) -> String {
    match value {
        Json::Null => "null".to_owned(),
        Json::String(text) => string_text(text),
        Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::Bool(flag) => flag.to_string(),
        Json::Array(items) => {
            let entries: Vec<(Option<&str>, &Json)> = items.iter().map(|item| (None, item)).collect();
            entries_text(&entries, Shape::Array, layout, level)
        }
        Json::Object(object) => typed_text(object, layout).unwrap_or_else(|| {
            let entries: Vec<(Option<&str>, &Json)> =
                js_entries(object).into_iter().map(|(key, item)| (Some(key.as_str()), item)).collect();
            entries_text(&entries, Shape::Object, layout, level)
        }),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Array,
    Object,
}

fn entries_text(entries: &[(Option<&str>, &Json)], shape: Shape, layout: Layout, level: usize) -> String {
    let (open, close) = if shape == Shape::Array { ("[", "]") } else { ("{", "}") };
    if entries.is_empty() {
        return format!("{open}{close}");
    }
    let entry = |(key, item): &(Option<&str>, &Json)| match key {
        Some(key) => format!("{}: {}", key_text(key), written(item, layout, level + 1)),
        None => written(item, layout, level + 1),
    };
    if layout != Layout::Indented {
        let items = entries.iter().map(entry).collect::<Vec<_>>().join(", ");
        return if shape == Shape::Array { format!("[{items}]") } else { format!("{{ {items} }}") };
    }
    let pad = "  ".repeat(level + 1);
    let lines = entries.iter().map(|each| format!("{pad}{}", entry(each))).collect::<Vec<_>>().join(",\n");
    format!("{open}\n{lines}\n{}{close}", "  ".repeat(level))
}

/// The **pretty** layout: a value that fits the width from where it starts stays on one line.
fn pretty(value: &Json, level: usize, width: usize) -> String {
    let single = one_line(value);
    let pad = "  ".repeat(level);
    if pad.len() + js_length(&single) <= width {
        return single;
    }
    match value {
        Json::Array(items) if !items.is_empty() => {
            let lines: Vec<String> =
                items.iter().map(|item| format!("{pad}  {}", pretty(item, level + 1, width))).collect();
            format!("[\n{}\n{pad}]", lines.join(",\n"))
        }
        Json::Object(object) if wrapper_type(object).is_none() && !object.is_empty() => {
            let lines: Vec<String> = js_entries(object)
                .into_iter()
                .map(|(key, item)| format!("{pad}  {}: {}", key_text(key), pretty(item, level + 1, width)))
                .collect();
            format!("{{\n{}\n{pad}}}", lines.join(",\n"))
        }
        _ => single,
    }
}

/// The **filter** layout: one line up to 70 characters, otherwise one top-level field per line.
fn filter_text(value: &Json) -> String {
    let single = one_line(value);
    let Json::Object(object) = value else {
        return single;
    };
    if js_length(&single) <= LONGEST_FILTER_LINE || wrapper_type(object).is_some() {
        return single;
    }
    let lines: Vec<String> =
        js_entries(object).into_iter().map(|(key, item)| format!("  {}: {}", key_text(key), one_line(item))).collect();
    format!("{{\n{}\n}}", lines.join(",\n"))
}

/// Feature: query.format
///
/// The text of a value with its BSON type, in a layout: **one line** (cells, steps, sorts, projections), **filter**,
/// **pretty** within a width (76 unless given), or **indented** (every entry on its own line).
#[must_use]
pub fn formatted_value(value: &Json, layout: Layout, width: Option<usize>) -> String {
    match layout {
        Layout::OneLine | Layout::Indented => written(value, layout, 0),
        Layout::Filter => filter_text(value),
        Layout::Pretty => pretty(value, 0, width.unwrap_or(PRETTY_WIDTH)),
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;
    use crate::query::parse::parsed_value;
    use crate::query::testing::{canonical_date, every_type};
    use serde_json::json;

    fn value(text: &str) -> Json {
        match parsed_value(text, 0.0, &|| "65f1c0de65f1c0de65f1c0de".to_owned()) {
            Ok(value) => value,
            Err(error) => panic!("{}", error.message),
        }
    }

    fn of(name: &str) -> Json {
        every_type().get(name).cloned().unwrap_or(Json::Null)
    }

    fn one(value: &Json) -> String {
        formatted_value(value, Layout::OneLine, None)
    }

    mod query_format {
        use super::*;

        #[test]
        fn writes_each_row_of_the_table_of_types_exactly() {
            let rows = [
                ("string", "\"paid\""),
                ("multiline", "\"line one\\nline two\""),
                ("int32", "5"),
                ("double", "Double(5)"),
                ("doubleFraction", "42.5"),
                ("doubleNaN", "NaN"),
                ("doubleInfinity", "Infinity"),
                ("doubleMinusInfinity", "-Infinity"),
                ("int64", "NumberLong(5)"),
                ("int64Big", "NumberLong(\"9007199254740993\")"),
                ("decimal", "NumberDecimal(\"12.50\")"),
                ("boolean", "true"),
                ("null", "null"),
                ("objectId", "ObjectId(\"65f1c0de65f1c0de65f1c0de\")"),
                ("date", "ISODate(\"2024-03-15T10:30:00.000Z\")"),
                ("dateBeyondJavaScript", "new Date(9000000000000000000)"),
                ("regex", "/^mario/i"),
                ("uuid", "UUID(\"0f8fad5b-d9cb-469f-a165-70867728950e\")"),
                ("binary", "BinData(0, \"aGVsbG8=\")"),
                ("timestamp", "Timestamp({ t: 1700000000, i: 1 })"),
                ("minKey", "MinKey()"),
                ("maxKey", "MaxKey()"),
                ("emptyArray", "[]"),
                ("emptyDocument", "{}"),
                ("undefined", "undefined"),
                ("symbol", "BSONSymbol(\"x\")"),
                ("code", "Code(\"function () { return 1 }\")"),
                ("codeWithScope", "Code(\"x + 1\", { x: 1 })"),
                ("dbRef", "{ $ref: \"users\", $id: ObjectId(\"65f1c0de65f1c0de65f1c0de\") }"),
                ("keys", "{ status: 1, $gte: 5, \"address.city\": 1, \"2fa\": true }"),
                ("array", "[1, NumberLong(1), Double(2)]"),
            ];
            for (name, text) in rows {
                assert_eq!(one(&of(name)), text, "{name}");
            }
        }

        #[test]
        fn writes_the_numbers_of_its_card_one_per_type() {
            assert_eq!(one(&json!({ "$numberInt": "5" })), "5");
            assert_eq!(one(&json!({ "$numberDouble": "5.0" })), "Double(5)");
            assert_eq!(one(&json!({ "$numberDouble": "5.5" })), "5.5");
            assert_eq!(one(&json!({ "$numberLong": "5" })), "NumberLong(5)");
            assert_eq!(one(&json!({ "$numberLong": "9007199254740993" })), "NumberLong(\"9007199254740993\")");
            assert_eq!(one(&json!({ "$numberDecimal": "12.50" })), "NumberDecimal(\"12.50\")");
        }

        #[test]
        fn writes_the_one_line_example_of_its_card() {
            let document = json!({
                "_id": { "$oid": "65f1c0de65f1c0de65f1c0de" },
                "status": "paid",
                "total": { "$numberDouble": "42.5" },
                "qty": { "$numberInt": "2" },
                "views": { "$numberLong": "1204" },
                "tags": ["a", "b"],
            });
            assert_eq!(
                one(&document),
                "{ _id: ObjectId(\"65f1c0de65f1c0de65f1c0de\"), status: \"paid\", total: 42.5, qty: 2, views: NumberLong(1204), tags: [\"a\", \"b\"] }"
            );
        }

        #[test]
        fn writes_the_filter_layout_on_one_line_up_to_70_characters_then_one_field_per_line() {
            assert_eq!(formatted_value(&value("{ status: \"paid\" }"), Layout::Filter, None), "{ status: \"paid\" }");
            let long = value(
                "{ status: \"paid\", createdAt: { $gte: ISODate(\"2024-01-01\"), $lt: ISODate(\"2025-01-01\") } }",
            );
            assert_eq!(
                formatted_value(&long, Layout::Filter, None),
                [
                    "{",
                    "  status: \"paid\",",
                    "  createdAt: { $gte: ISODate(\"2024-01-01T00:00:00.000Z\"), $lt: ISODate(\"2025-01-01T00:00:00.000Z\") }",
                    "}",
                ]
                .join("\n")
            );
            let seventy = value(&format!("{{ a: \"{}\" }}", "x".repeat(61)));
            assert_eq!(formatted_value(&seventy, Layout::Filter, None).len(), 70);
            assert!(!formatted_value(&seventy, Layout::Filter, None).contains('\n'));
            let seventy_one = value(&format!("{{ a: \"{}\" }}", "x".repeat(62)));
            assert!(formatted_value(&seventy_one, Layout::Filter, None).contains('\n'));
        }

        #[test]
        fn writes_the_pretty_example_of_its_card_within_76_characters() {
            let document = value(
                "{ _id: ObjectId(\"65f1c0de65f1c0de65f1c0de\"), status: \"paid\", customer: { name: \"Mario Rossi\", email: \"mario@example.com\" }, items: [{ sku: \"A1\", qty: 2 }, { sku: \"B2\", qty: 1 }] }",
            );
            assert_eq!(
                formatted_value(&document, Layout::Pretty, None),
                [
                    "{",
                    "  _id: ObjectId(\"65f1c0de65f1c0de65f1c0de\"),",
                    "  status: \"paid\",",
                    "  customer: { name: \"Mario Rossi\", email: \"mario@example.com\" },",
                    "  items: [{ sku: \"A1\", qty: 2 }, { sku: \"B2\", qty: 1 }]",
                    "}",
                ]
                .join("\n")
            );
        }

        #[test]
        fn writes_a_date_before_1970_as_a_date() {
            assert_eq!(one(&json!({ "$date": { "$numberLong": "-1000" } })), "ISODate(\"1969-12-31T23:59:59.000Z\")");
            assert_eq!(one(&canonical_date("1969-12-31T23:59:59.000Z")), "ISODate(\"1969-12-31T23:59:59.000Z\")");
        }

        #[test]
        fn escapes_the_slash_of_a_pattern_and_query_parse_gives_it_back() {
            assert_eq!(one(&of("regexSlash")), "/a\\/b/i");
            assert_eq!(value("/a\\/b/i"), of("regexSlash"));
        }

        #[test]
        fn writes_the_indented_layout_with_every_entry_on_its_own_line() {
            let text = formatted_value(&value("{ a: 1, b: [1, { c: 2 }], e: {}, ea: [] }"), Layout::Indented, None);
            assert_eq!(
                text,
                [
                    "{",
                    "  a: 1,",
                    "  b: [",
                    "    1,",
                    "    {",
                    "      c: 2",
                    "    }",
                    "  ],",
                    "  e: {},",
                    "  ea: []",
                    "}"
                ]
                .join("\n")
            );
        }

        #[test]
        fn writes_a_double_of_1e21_and_of_3000000000_so_that_they_are_read_back_as_double() {
            assert_eq!(one(&of("doubleBig")), "Double(1e+21)");
            assert_eq!(one(&of("doubleWhole")), "Double(3000000000)");
            assert_eq!(value("Double(3000000000)"), of("doubleWhole"));
        }

        #[test]
        fn writes_the_same_text_for_the_same_value() {
            for each in every_type().as_object().into_iter().flatten().map(|(_, each)| each) {
                assert_eq!(formatted_value(each, Layout::Pretty, None), formatted_value(each, Layout::Pretty, None));
            }
        }
    }

    mod recorded {
        use super::*;
        use crate::query::testing::recorded;

        #[test]
        fn writes_every_recorded_value_as_the_typescript_did() {
            let cases = recorded()["formatted"].as_array().cloned().unwrap_or_default();
            assert!(cases.len() > 100);
            for case in &cases {
                let value = &case["value"];
                for (name, layout) in [
                    ("one-line", Layout::OneLine),
                    ("filter", Layout::Filter),
                    ("pretty", Layout::Pretty),
                    ("indented", Layout::Indented),
                ] {
                    assert_eq!(formatted_value(value, layout, None), case["texts"][name], "{value} in {name}");
                }
                assert_eq!(formatted_value(value, Layout::Pretty, Some(20)), case["narrow"], "{value} in 20");
            }
        }
    }
}
