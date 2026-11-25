//! A MongoDB value, given as canonical Extended JSON, written on one line in mongosh syntax: `ObjectId("…")`,
//! `ISODate("…")`, `Long("…")`, `{ status: "new" }`. This is the short writer `runner.step-text` needs until
//! `query.format` (M9) writes values in full; both write the same text for the same value. Ported from
//! `src/shared/mongosh-value.ts`.

use crate::json::{Json, JsonObject};
use crate::text_units::{cut_units, group_thousands, is_js_space, js_number_text, js_trim};
use base64::Engine as _;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

/// How long a value and a list may be before they are cut, for a text that is shown and not sent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shortening {
    /// The characters of a string kept at most.
    pub longest_value: usize,
    /// The items of a list kept at most.
    pub longest_list: usize,
}

/// No cut: the whole value.
pub const WHOLE_VALUE: Shortening = Shortening { longest_value: usize::MAX, longest_list: usize::MAX };

impl Default for Shortening {
    fn default() -> Self {
        WHOLE_VALUE
    }
}

/// The value in mongosh syntax.
#[must_use]
pub fn mongosh_value(value: &Json, shortening: Shortening) -> String {
    match value {
        Json::Null => "null".to_owned(),
        Json::String(text) => string_text(text, shortening),
        Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::Bool(flag) => flag.to_string(),
        Json::Array(items) => array_text(items, shortening),
        Json::Object(object) => typed_text(object, shortening).unwrap_or_else(|| object_text(object, shortening)),
    }
}

fn string_text(value: &str, shortening: Shortening) -> String {
    let units: Vec<String> = value.chars().map(escape_character).collect();
    let cut = cut_units(&units, shortening.longest_value);
    format!("\"{}\"{}", cut.text, cut.more)
}

fn escape_character(character: char) -> String {
    match character {
        '"' => "\\\"".to_owned(),
        '\\' => "\\\\".to_owned(),
        '\n' => "\\n".to_owned(),
        '\r' => "\\r".to_owned(),
        '\t' => "\\t".to_owned(),
        _ => {
            let code = u32::from(character);
            if code < 0x20 || code == 0x7f { format!("\\u{code:04x}") } else { character.to_string() }
        }
    }
}

fn array_text(items: &[Json], shortening: Shortening) -> String {
    if items.is_empty() {
        return "[]".to_owned();
    }
    let shown: Vec<String> =
        items.iter().take(shortening.longest_list).map(|item| mongosh_value(item, shortening)).collect();
    let more = items.len() - shown.len();
    if more > 0 {
        #[allow(clippy::cast_precision_loss)]
        let more = group_thousands(more as f64);
        format!("[{}, … and {more} more]", shown.join(", "))
    } else {
        format!("[{}]", shown.join(", "))
    }
}

fn object_text(value: &JsonObject, shortening: Shortening) -> String {
    if value.is_empty() {
        return "{}".to_owned();
    }
    let fields: Vec<String> =
        value.iter().map(|(key, item)| format!("{}: {}", key_text(key), mongosh_value(item, shortening))).collect();
    format!("{{ {} }}", fields.join(", "))
}

/// A key as it is written: bare when it is an identifier (`^[A-Za-z_$][\w$]*$`), quoted otherwise.
fn key_text(key: &str) -> String {
    let mut characters = key.chars();
    let identifier = characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '$');
    if identifier { key.to_owned() } else { json_text(&Json::String(key.to_owned())) }
}

/// A value of a BSON type, from its canonical Extended JSON wrapper; `None` for a plain document.
fn typed_text(value: &JsonObject, shortening: Shortening) -> Option<String> {
    let mut keys = value.keys();
    let first = keys.next();
    let only = value.len() == 1;
    match first {
        Some(first) if only && first.starts_with('$') => {
            let inner = value.get(first).unwrap_or(&Json::Null);
            scalar_text(first, inner).or_else(|| nested_text(first, inner, shortening))
        }
        _ if value.len() == 2 && value.contains_key("$code") && value.contains_key("$scope") => {
            Some(code_text(value, shortening))
        }
        _ => None,
    }
}

fn scalar_text(key: &str, inner: &Json) -> Option<String> {
    match key {
        "$oid" => Some(format!("ObjectId({})", json_text(inner))),
        "$numberInt" | "$numberDouble" => inner.as_str().map(str::to_owned),
        "$numberLong" => Some(format!("Long({})", json_text(inner))),
        "$numberDecimal" => Some(format!("Decimal128({})", json_text(inner))),
        "$symbol" => Some(format!("Symbol({})", json_text(inner))),
        "$minKey" => Some("MinKey()".to_owned()),
        "$maxKey" => Some("MaxKey()".to_owned()),
        "$undefined" => Some("undefined".to_owned()),
        _ => None,
    }
}

fn nested_text(key: &str, inner: &Json, shortening: Shortening) -> Option<String> {
    let Json::Object(fields) = inner else {
        return match (key, inner) {
            ("$code", Json::String(_)) => Some(format!("Code({})", json_text(inner))),
            _ => None,
        };
    };
    match key {
        "$date" => date_text(fields.get("$numberLong")),
        "$binary" => binary_text(fields.get("base64"), fields.get("subType")),
        "$regularExpression" => {
            let options = fields.get("options").cloned().unwrap_or_else(|| Json::String(String::new()));
            Some(format!("/{}/{}", plain_text(fields.get("pattern")), plain_text(Some(&options))))
        }
        "$timestamp" => {
            Some(format!("Timestamp({{ t: {}, i: {} }})", plain_text(fields.get("t")), plain_text(fields.get("i"))))
        }
        "$dbPointer" => {
            let reference = mongosh_value(fields.get("$ref").unwrap_or(&Json::Null), shortening);
            let id = mongosh_value(fields.get("$id").unwrap_or(&Json::Null), shortening);
            Some(format!("DBPointer({reference}, {id})"))
        }
        _ => None,
    }
}

/// The milliseconds JavaScript's `Date` holds at most, either side of 1970.
const LAST_TIME: f64 = 8.64e15;

fn date_text(milliseconds: Option<&Json>) -> Option<String> {
    let text = milliseconds?.as_str()?;
    let time = js_string_to_number(text);
    if !time.is_finite() {
        return None;
    }
    if time.abs() > LAST_TIME {
        return Some(format!("new Date({text})"));
    }
    Some(format!("ISODate({})", json_text(&Json::String(iso_string(time)))))
}

/// A time as JavaScript's `Date.prototype.toISOString` writes it: `1970-01-01T00:00:00.000Z`, a year beyond 0 to 9999
/// with its sign and six digits.
fn iso_string(time: f64) -> String {
    const DAY: i64 = 86_400_000;
    #[allow(clippy::cast_possible_truncation)]
    let whole = time.trunc() as i64;
    let (days, in_day) = (whole.div_euclid(DAY), whole.rem_euclid(DAY));
    let (year, month, day) = civil_from_days(days);
    let year_text = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        format!("{}{:06}", if year < 0 { '-' } else { '+' }, year.abs())
    };
    let (hours, minutes) = (in_day / 3_600_000, in_day / 60_000 % 60);
    let (seconds, millis) = (in_day / 1000 % 60, in_day % 1000);
    format!("{year_text}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}.{millis:03}Z")
}

/// The year, month and day of a count of days since 1970-01-01, in the proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// A text read as a number as JavaScript's `Number(text)` reads it: trimmed, empty as 0, `0x`, `0o` and `0b` forms,
/// `Infinity`, and a decimal literal; anything else `NaN`.
fn js_string_to_number(text: &str) -> f64 {
    let text = js_trim(text);
    if text.is_empty() {
        return 0.0;
    }
    for (prefixes, radix) in [(["0x", "0X"], 16), (["0o", "0O"], 8), (["0b", "0B"], 2)] {
        if let Some(digits) = prefixes.iter().find_map(|prefix| text.strip_prefix(prefix)) {
            return digits_value(digits, radix).unwrap_or(f64::NAN);
        }
    }
    match text {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if is_decimal_literal(text) { text.parse::<f64>().unwrap_or(f64::NAN) } else { f64::NAN }
}

/// The value of digits in a radix, every character a digit, at least one.
fn digits_value(digits: &str, radix: u32) -> Option<f64> {
    if digits.is_empty() {
        return None;
    }
    digits
        .chars()
        .try_fold(0.0, |value, digit| digit.to_digit(radix).map(|each| value * f64::from(radix) + f64::from(each)))
}

/// Whether a text is a decimal literal: a sign, digits with a point or a point and digits, an exponent.
fn is_decimal_literal(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(index) => (unsigned.get(..index).unwrap_or(""), unsigned.get(index + 1..)),
        None => (unsigned, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let all_digits = |part: &str| part.chars().all(|each| each.is_ascii_digit());
    let mantissa_ok = all_digits(whole) && all_digits(fraction) && !(whole.is_empty() && fraction.is_empty());
    let exponent_ok = exponent.is_none_or(|digits| {
        let digits = digits.strip_prefix(['+', '-']).unwrap_or(digits);
        !digits.is_empty() && all_digits(digits)
    });
    mantissa_ok && exponent_ok
}

fn binary_text(base64: Option<&Json>, sub_type: Option<&Json>) -> Option<String> {
    let (Some(Json::String(base64)), Some(Json::String(sub_type))) = (base64, sub_type) else {
        return None;
    };
    if sub_type == "04" {
        let hex: String =
            forgiving_base64(base64).unwrap_or_default().iter().map(|byte| format!("{byte:02x}")).collect();
        if let (Some(first), Some(second), Some(third), Some(fourth), Some(fifth)) =
            (hex.get(..8), hex.get(8..12), hex.get(12..16), hex.get(16..20), hex.get(20..))
            && hex.len() == 32
        {
            return Some(format!("UUID(\"{first}-{second}-{third}-{fourth}-{fifth}\")"));
        }
    }
    Some(format!(
        "Binary.createFromBase64({}, {})",
        json_text(&Json::String(base64.clone())),
        js_number_text(parse_int_hex(sub_type))
    ))
}

/// Base64 decoded as the window's `atob` decodes it: white space ignored, the padding optional; `None` where `atob`
/// throws.
fn forgiving_base64(text: &str) -> Option<Vec<u8>> {
    let mut kept: String = text.chars().filter(|each| !matches!(each, '\t' | '\n' | '\u{000C}' | '\r' | ' ')).collect();
    if kept.len().is_multiple_of(4) {
        for _ in 0..2 {
            if kept.ends_with('=') {
                kept.pop();
            }
        }
    }
    if kept.len() % 4 == 1 || !kept.chars().all(|each| each.is_ascii_alphanumeric() || each == '+' || each == '/') {
        return None;
    }
    let config = GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::RequireNone)
        .with_decode_allow_trailing_bits(true);
    GeneralPurpose::new(&alphabet::STANDARD, config).decode(kept).ok()
}

/// A text read as JavaScript's `parseInt(text, 16)` reads it: trimmed at its start, a sign, `0x`, then the hexadecimal
/// digits it starts with; `NaN` when there are none.
fn parse_int_hex(text: &str) -> f64 {
    let text = text.trim_start_matches(is_js_space);
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let unsigned = unsigned.strip_prefix("0x").or_else(|| unsigned.strip_prefix("0X")).unwrap_or(unsigned);
    let digits: String = unsigned.chars().take_while(char::is_ascii_hexdigit).collect();
    let value = digits_value(&digits, 16).unwrap_or(f64::NAN);
    if negative { -value } else { value }
}

fn code_text(value: &JsonObject, shortening: Shortening) -> String {
    let code = mongosh_value(value.get("$code").unwrap_or(&Json::Null), shortening);
    let scope = mongosh_value(value.get("$scope").unwrap_or(&Json::Null), shortening);
    format!("Code({code}, {scope})")
}

/// A string or a number of Extended JSON as it is written; anything else as JSON.
fn plain_text(value: Option<&Json>) -> String {
    match value {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Number(number)) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Some(other) => json_text(other),
        None => "null".to_owned(),
    }
}

/// A value as JavaScript's `JSON.stringify` writes it: no spaces, numbers as JavaScript writes them.
fn json_text(value: &Json) -> String {
    match value {
        Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(_) | Json::Null | Json::Bool(_) => serde_json::to_string(value).unwrap_or_default(),
        Json::Array(items) => format!("[{}]", items.iter().map(json_text).collect::<Vec<_>>().join(",")),
        Json::Object(object) => {
            let fields: Vec<String> = object
                .iter()
                .map(|(key, item)| format!("{}:{}", json_text(&Json::String(key.clone())), json_text(item)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn whole(value: &Json) -> String {
        mongosh_value(value, WHOLE_VALUE)
    }

    #[test]
    fn writes_documents_and_values_of_bson_types() {
        let update = json!([{ "status": "new" }, { "$set": { "status": "paid" } }]);
        assert_eq!(whole(&update), r#"[{ status: "new" }, { $set: { status: "paid" } }]"#);
        let typed = json!({
            "_id": { "$oid": "65f1c0ffee0000000000a2c1" },
            "at": { "$date": { "$numberLong": "0" } },
            "n": { "$numberLong": "5" },
            "d": { "$numberDecimal": "1.5" },
            "i": 3,
            "f": { "$numberDouble": "1.5" },
            "x": 2.5
        });
        assert_eq!(
            whole(&typed),
            r#"{ _id: ObjectId("65f1c0ffee0000000000a2c1"), at: ISODate("1970-01-01T00:00:00.000Z"), n: Long("5"), d: Decimal128("1.5"), i: 3, f: 1.5, x: 2.5 }"#
        );
        assert_eq!(whole(&json!({ "a b": true, "": null, "$k": [] })), r#"{ "a b": true, "": null, $k: [] }"#);
        assert_eq!(whole(&json!({})), "{}");
    }

    #[test]
    fn writes_the_other_wrappers() {
        let uuid = json!({ "$binary": { "base64": "AAECAwQFBgcICQoLDA0ODw==", "subType": "04" } });
        assert_eq!(whole(&uuid), r#"UUID("00010203-0405-0607-0809-0a0b0c0d0e0f")"#);
        let binary = json!({ "$binary": { "base64": "AQI=", "subType": "80" } });
        assert_eq!(whole(&binary), r#"Binary.createFromBase64("AQI=", 128)"#);
        let pattern = json!({ "$regularExpression": { "pattern": "^a", "options": "i" } });
        assert_eq!(whole(&pattern), "/^a/i");
        let time = json!({ "$timestamp": { "t": 1_700_000_000, "i": 2 } });
        assert_eq!(whole(&time), "Timestamp({ t: 1700000000, i: 2 })");
        assert_eq!(whole(&json!({ "$code": "f()" })), r#"Code("f()")"#);
        assert_eq!(whole(&json!({ "$code": "f()", "$scope": { "a": 1 } })), r#"Code("f()", { a: 1 })"#);
        assert_eq!(whole(&json!({ "$minKey": 1 })), "MinKey()");
        assert_eq!(whole(&json!({ "$undefined": true })), "undefined");
        let pointer = json!({ "$dbPointer": { "$ref": "a", "$id": { "$oid": "65f1c0ffee0000000000a2c1" } } });
        assert_eq!(whole(&pointer), r#"DBPointer("a", ObjectId("65f1c0ffee0000000000a2c1"))"#);
        assert_eq!(whole(&json!({ "$date": "2024-01-01T00:00:00Z" })), r#"{ $date: "2024-01-01T00:00:00Z" }"#);
        assert_eq!(whole(&json!({ "$unknown": 1 })), "{ $unknown: 1 }");
    }

    #[test]
    fn writes_dates_as_javascript_does() {
        let date = |milliseconds: &str| whole(&json!({ "$date": { "$numberLong": milliseconds } }));
        assert_eq!(date("1700000000123"), r#"ISODate("2023-11-14T22:13:20.123Z")"#);
        assert_eq!(date("-1"), r#"ISODate("1969-12-31T23:59:59.999Z")"#);
        assert_eq!(date("-62198755200000"), r#"ISODate("-000001-01-01T00:00:00.000Z")"#);
        assert_eq!(date("253402300800000"), r#"ISODate("+010000-01-01T00:00:00.000Z")"#);
        assert_eq!(date("9000000000000000"), "new Date(9000000000000000)");
        assert_eq!(date(""), r#"ISODate("1970-01-01T00:00:00.000Z")"#);
        assert_eq!(date("x"), r#"{ $date: Long("x") }"#);
    }

    #[test]
    fn escapes_a_string_and_cuts_a_long_value_and_a_long_list() {
        assert_eq!(whole(&json!("a\"b\\c\n\u{1}\u{7f}é")), r#""a\"b\\c\n\u0001\u007fé""#);
        let shortening = Shortening { longest_value: 200, longest_list: 10 };
        let long = Json::String("😀".repeat(201));
        assert_eq!(mongosh_value(&long, shortening), format!("\"{}\"… (1 more)", "😀".repeat(200)));
        let documents: Vec<Json> = (0..1000).map(|index| json!({ "i": index })).collect();
        let text = mongosh_value(&Json::Array(documents), shortening);
        assert!(text.ends_with("{ i: 9 }, … and 990 more]"));
    }
}
