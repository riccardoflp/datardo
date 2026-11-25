//! Ported from `src/features/monitor/parts/ejson.ts`
//! How the Monitor page and the Index advisor read the replies of MongoDB: canonical Extended JSON from the engine
//! (`{ $numberInt: "7" }`, `{ $date: { $numberLong: "…" } }`), and relaxed Extended JSON from the lines of the server
//! log (`7`, `{ $date: "2026-11-17T13:02:11.000Z" }`). Every reader takes both, so that one rule reads a profiler
//! document and a log line alike.
//!
//! The readers take `impl Into<Option<&Json>>`: a value, or a field that may be missing (`undefined` in TypeScript).

use datardo_shared::json::{BYTES_TAG, Json, JsonObject, js_number};
use datardo_shared::text_units::{js_number_text, js_trim};
use serde::{Deserialize, Serialize, Serializer};

/// A JSON object, as a reader of replies sees it.
pub type JsonRecord = JsonObject;

/// Serializes an optional JavaScript number as `JSON.stringify` writes it (`3`, not `3.0`); for
/// `#[serde(serialize_with = "...")]` with `skip_serializing_if = "Option::is_none"`.
///
/// # Errors
/// The serializer's.
#[allow(clippy::ref_option)]
pub fn serialize_optional_js_number<S: Serializer>(number: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match number {
        Some(number) => js_number(*number).serialize(serializer),
        None => serializer.serialize_none(),
    }
}

/// Whether a value is an object (not an array, not null, not bytes).
#[must_use]
pub fn is_record<'a>(value: impl Into<Option<&'a Json>>) -> bool {
    record_of(value).is_some()
}

/// The object a value is; `None` where TypeScript reads an empty object.
#[must_use]
pub fn record_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<&'a JsonRecord> {
    let object = value.into()?.as_object()?;
    let is_bytes = object.len() == 1 && object.contains_key(BYTES_TAG);
    if is_bytes { None } else { Some(object) }
}

/// A field of the object a value is: `recordOf(value)[name]`.
#[must_use]
pub fn field<'a>(value: impl Into<Option<&'a Json>>, name: &str) -> Option<&'a Json> {
    record_of(value)?.get(name)
}

/// The first of the fields of an object that is there and not `null`: what `a ?? b ?? c` reads.
#[must_use]
pub fn first_present<'a>(record: Option<&'a JsonRecord>, names: &[&str]) -> Option<&'a Json> {
    let record = record?;
    names.iter().find_map(|name| record.get(*name).filter(|value| !value.is_null()))
}

/// The list a value is, or an empty one.
#[must_use]
pub fn list_of<'a>(value: impl Into<Option<&'a Json>>) -> &'a [Json] {
    match value.into() {
        Some(Json::Array(items)) => items,
        _ => &[],
    }
}

/// The keys of canonical Extended JSON that wrap a value of a BSON type.
const WRAPPER_KEYS: [&str; 17] = [
    "$oid",
    "$date",
    "$numberInt",
    "$numberLong",
    "$numberDouble",
    "$numberDecimal",
    "$binary",
    "$regularExpression",
    "$timestamp",
    "$minKey",
    "$maxKey",
    "$symbol",
    "$code",
    "$dbPointer",
    "$undefined",
    "$uuid",
    "$regex",
];

/// Whether a value is a value of a BSON type written as Extended JSON, not a document: `{ $oid: "…" }`.
#[must_use]
pub fn is_typed_value<'a>(value: impl Into<Option<&'a Json>>) -> bool {
    let Some(record) = record_of(value) else {
        return false;
    };
    if record.len() == 2 && record.contains_key("$code") && record.contains_key("$scope") {
        return true;
    }
    if record.len() == 2 && record.contains_key("$regex") && record.contains_key("$options") {
        return true;
    }
    record.len() == 1 && record.keys().next().is_some_and(|first| WRAPPER_KEYS.contains(&first.as_str()))
}

/// Whether a value is a regular expression, in either form of Extended JSON.
#[must_use]
pub fn is_regular_expression<'a>(value: impl Into<Option<&'a Json>>) -> bool {
    let value = value.into();
    is_typed_value(value)
        && record_of(value)
            .is_some_and(|record| record.contains_key("$regularExpression") || record.contains_key("$regex"))
}

/// A number, from a plain number or a number of Extended JSON (`Int32`, `Long`, `Double`, `Decimal128`).
#[must_use]
pub fn number_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<f64> {
    let value = value.into()?;
    if let Json::Number(number) = value {
        return number.as_f64().filter(|number| number.is_finite());
    }
    let written = first_present(record_of(value), &["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"])?;
    let number = js_string_to_number(written.as_str()?);
    number.is_finite().then_some(number)
}

/// A text, or `None`.
#[must_use]
pub fn text_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<&'a str> {
    value.into()?.as_str()
}

/// A field of an object as text, or `None`.
#[must_use]
pub fn text_field<'a>(value: impl Into<Option<&'a Json>>, name: &str) -> Option<&'a str> {
    text_of(field(value, name))
}

/// A field of an object as a number, or `None`.
#[must_use]
pub fn number_field<'a>(value: impl Into<Option<&'a Json>>, name: &str) -> Option<f64> {
    number_of(field(value, name))
}

/// An instant in milliseconds since 1970, from a date of Extended JSON, an ISO text or a number of milliseconds.
#[must_use]
pub fn date_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<f64> {
    let value = value.into()?;
    if let Json::String(text) = value {
        return js_date_parse(text);
    }
    let inner = record_of(value)?.get("$date")?;
    match inner {
        Json::String(text) => js_date_parse(text),
        _ => number_of(inner),
    }
}

/// The two numbers of a timestamp of Extended JSON: `Timestamp(1763366400, 3)` is `{ t: 1763366400, i: 3 }`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct TimestampParts {
    /// The seconds since 1970.
    #[serde(serialize_with = "datardo_shared::json::serialize_js_number")]
    pub t: f64,
    /// The increment.
    #[serde(serialize_with = "datardo_shared::json::serialize_js_number")]
    pub i: f64,
}

/// The seconds and the increment of a timestamp, or `None`.
#[must_use]
pub fn timestamp_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<TimestampParts> {
    let inner = field(value, "$timestamp");
    Some(TimestampParts { t: number_field(inner, "t")?, i: number_field(inner, "i")? })
}

/// A whole number of canonical Extended JSON: `{ $numberInt: "1" }`, or a `Long` beyond the range of an Int32.
#[must_use]
pub fn int(value: f64) -> Json {
    let whole = value.trunc();
    if whole.abs() <= 2_147_483_647.0 {
        serde_json::json!({ "$numberInt": js_number_text(whole) })
    } else {
        serde_json::json!({ "$numberLong": js_number_text(whole) })
    }
}

/// A date of canonical Extended JSON.
#[must_use]
pub fn date(milliseconds: f64) -> Json {
    serde_json::json!({ "$date": { "$numberLong": js_number_text(milliseconds.trunc()) } })
}

/// A value with the numbers of Extended JSON written as plain numbers: how index keys and sorts are compared.
#[must_use]
pub fn plain_numbers(value: &Json) -> Json {
    if is_typed_value(value)
        && let Some(number) = number_of(value)
    {
        return js_number(number);
    }
    match value {
        Json::Array(items) => Json::Array(items.iter().map(plain_numbers).collect()),
        Json::Object(record) if is_record(value) && !is_typed_value(value) => {
            Json::Object(record.iter().map(|(key, item)| (key.clone(), plain_numbers(item))).collect())
        }
        _ => value.clone(),
    }
}

/// Whether two values are the same JSON, field order included (`JSON.stringify` of both, `undefined` as `null`).
#[must_use]
pub fn same_json(one: Option<&Json>, other: Option<&Json>) -> bool {
    json_text(one.unwrap_or(&Json::Null)) == json_text(other.unwrap_or(&Json::Null))
}

/// A value as JavaScript's `JSON.stringify` writes it: no spaces, numbers as JavaScript writes them.
#[must_use]
pub fn json_text(value: &Json) -> String {
    match value {
        Json::Number(number) => {
            let number = number.as_f64().unwrap_or(f64::NAN);
            if number.is_finite() { js_number_text(number) } else { "null".to_owned() }
        }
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

/// A text read as a number as JavaScript's `Number(text)` reads it: trimmed, empty as 0, `0x`, `0o` and `0b` forms,
/// `Infinity`, and a decimal literal; anything else `NaN`.
#[must_use]
pub fn js_string_to_number(text: &str) -> f64 {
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

/// A count of days since 1970-01-01 from a year, a month (1 to 12) and a day, in the proleptic Gregorian calendar; a
/// day beyond the month's last runs into the next month, as JavaScript's dates do.
#[must_use]
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month (1 to 12) and day of a count of days since 1970-01-01, in the proleptic Gregorian calendar.
#[must_use]
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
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

/// Reads digits at the start of a text: exactly `count` of them.
fn take_digits(text: &mut &str, count: usize) -> Option<i64> {
    let digits = text.get(..count)?;
    if !digits.chars().all(|each| each.is_ascii_digit()) {
        return None;
    }
    *text = text.get(count..)?;
    digits.parse().ok()
}

/// Reads a character at the start of a text, when it is one of `expected`.
fn take_char(text: &mut &str, expected: &[char]) -> Option<char> {
    let first = text.chars().next().filter(|each| expected.contains(each))?;
    *text = text.get(first.len_utf8()..)?;
    Some(first)
}

/// An ISO text as JavaScript's `Date.parse` reads it, in milliseconds since 1970: `2026-11-17T13:02:11.000Z`,
/// `2026-11-17T14:00:10+01:00`, `2026-11-17`, `2026`. A date and time without an offset is read as UTC (JavaScript
/// reads it in the computer's time zone, which a pure function does not know); the replies of MongoDB always give one.
#[must_use]
pub fn js_date_parse(text: &str) -> Option<f64> {
    let mut rest = text;
    let year = match take_char(&mut rest, &['+', '-']) {
        Some(sign) => {
            let year = take_digits(&mut rest, 6)?;
            if sign == '-' && year == 0 {
                return None;
            }
            if sign == '-' { -year } else { year }
        }
        None => take_digits(&mut rest, 4)?,
    };
    let mut month = 1;
    let mut day = 1;
    if take_char(&mut rest, &['-']).is_some() {
        month = take_digits(&mut rest, 2)?;
        if take_char(&mut rest, &['-']).is_some() {
            day = take_digits(&mut rest, 2)?;
        }
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut in_day = 0;
    if take_char(&mut rest, &['T', 't', ' ']).is_some() {
        let hours = take_digits(&mut rest, 2)?;
        take_char(&mut rest, &[':'])?;
        let minutes = take_digits(&mut rest, 2)?;
        let mut seconds = 0;
        let mut millis = 0;
        if take_char(&mut rest, &[':']).is_some() {
            seconds = take_digits(&mut rest, 2)?;
            if take_char(&mut rest, &['.', ',']).is_some() {
                let count = rest.chars().take_while(char::is_ascii_digit).count();
                if count == 0 {
                    return None;
                }
                let fraction = rest.get(..count)?;
                rest = rest.get(count..)?;
                let first_three = format!("{:0<3}", fraction.get(..count.min(3))?);
                millis = first_three.parse::<i64>().ok()?;
            }
        }
        let is_midnight_end = hours == 24 && minutes == 0 && seconds == 0 && millis == 0;
        if !(hours < 24 || is_midnight_end) || minutes > 59 || seconds > 59 {
            return None;
        }
        let mut offset = 0;
        if take_char(&mut rest, &['Z', 'z']).is_none()
            && let Some(sign) = take_char(&mut rest, &['+', '-'])
        {
            let offset_hours = take_digits(&mut rest, 2)?;
            take_char(&mut rest, &[':']);
            let offset_minutes = take_digits(&mut rest, 2)?;
            if offset_hours > 23 || offset_minutes > 59 {
                return None;
            }
            offset = (offset_hours * 60 + offset_minutes) * 60_000;
            if sign == '-' {
                offset = -offset;
            }
        }
        in_day = ((hours * 60 + minutes) * 60 + seconds) * 1000 + millis - offset;
    }
    if !rest.is_empty() {
        return None;
    }
    let time = days_from_civil(year, month, day) * 86_400_000 + in_day;
    #[allow(clippy::cast_precision_loss)]
    let time = time as f64;
    (time.abs() <= 8.64e15).then_some(time)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_numbers_of_both_forms_of_extended_json() {
        assert_eq!(number_of(&json!(7)), Some(7.0));
        assert_eq!(number_of(&json!({ "$numberLong": "12" })), Some(12.0));
        assert_eq!(number_of(&json!({ "$numberDouble": "Infinity" })), None);
        assert_eq!(number_of(None), None);
    }

    #[test]
    fn reads_dates_as_javascript_does() {
        assert_eq!(js_date_parse("2026-11-17T14:00:10Z"), Some(1_794_924_010_000.0));
        assert_eq!(js_date_parse("2026-11-17T14:00:10+01:00"), Some(1_794_920_410_000.0));
        assert_eq!(js_date_parse("2026-11-17T14:00:10.1234Z"), Some(1_794_924_010_123.0));
        assert_eq!(js_date_parse("2026-02-30"), Some(1_772_409_600_000.0));
        assert_eq!(js_date_parse("2026-11"), Some(1_793_491_200_000.0));
        assert_eq!(js_date_parse("2026-11-17T14:00:10.Z"), None);
        assert_eq!(date_of(&json!({ "$date": { "$numberLong": "5" } })), Some(5.0));
    }
}
