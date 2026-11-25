//! Ported from `src/features/aggregate/mongosh/helpers.ts`
//! The helpers of mongosh syntax read as values (`ObjectId("…")`, `ISODate("…")`, `NumberLong(5)`, …), each turned into
//! its value as canonical Extended JSON. Part of the stand-in for `query.parse` (M9) that the pipeline editor needs
//! until the two are merged: the table of helpers is the card's.

use crate::monitor::parts::ejson::{js_date_parse, js_string_to_number, json_text};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::text_units::{is_js_space, js_number_text, js_trim};
use serde_json::json;
use std::fmt;

/// A maker of new ids of 24 hexadecimal digits.
pub type NewId<'a> = Box<dyn FnMut() -> String + 'a>;

/// Told of each number written as digits alone, with the value read and the digits.
pub type OnPlainNumber<'a> = Box<dyn FnMut(&Json, &str) + 'a>;

/// What a helper needs besides its arguments: the current time and a maker of new ids (`query.parse`). Without them,
/// `ISODate()` and `ObjectId()` are not read, so that a text written again keeps them as they were typed.
#[derive(Default)]
pub struct Makers<'a> {
    /// The time, in milliseconds since 1970 (UTC).
    pub now: Option<f64>,
    /// A new id of 24 hexadecimal digits.
    pub new_id: Option<NewId<'a>>,
    /// Told of each number written as digits alone (`5`, `6.5`, `5000000000`), not with a helper or as Extended JSON,
    /// with the value read and the digits: `document.keep-numeric-types` tells such a number from one written with its
    /// type.
    pub on_plain_number: Option<OnPlainNumber<'a>>,
}

impl fmt::Debug for Makers<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Makers")
            .field("now", &self.now)
            .field("new_id", &self.new_id.is_some())
            .field("on_plain_number", &self.on_plain_number.is_some())
            .finish()
    }
}

/// No time and no maker of ids: `ISODate()` and `ObjectId()` are not read.
#[must_use]
pub fn no_makers() -> Makers<'static> {
    Makers::default()
}

/// A helper that cannot be read: the message says why, the parser says where.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HelperProblem(pub String);

impl HelperProblem {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

type Helped = Result<Json, HelperProblem>;

fn is_object(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

/// The first of the fields that is neither absent nor `null`, as `a ?? b ?? c` reads it.
fn first_present<'a>(object: &'a JsonObject, keys: &[&str]) -> Option<&'a Json> {
    keys.iter().find_map(|key| object.get(*key).filter(|value| !value.is_null()))
}

/// The digits of a number or of a text: `5` from `{ $numberInt: "5" }` and from `"5"`.
fn number_text(value: Option<&Json>) -> Option<String> {
    if let Some(Json::String(text)) = value {
        return Some(js_trim(text).to_owned());
    }
    let object = is_object(value)?;
    first_present(object, &["$numberInt", "$numberLong", "$numberDouble"]).and_then(Json::as_str).map(str::to_owned)
}

fn text<'a>(value: Option<&'a Json>, helper: &str) -> Result<&'a str, HelperProblem> {
    value.and_then(Json::as_str).ok_or_else(|| HelperProblem::new(format!("{helper} needs a text in quotes")))
}

/// Whether a text is `[-+]?\d+`.
fn is_whole(digits: &str) -> bool {
    let unsigned = digits.strip_prefix(['-', '+']).unwrap_or(digits);
    !unsigned.is_empty() && unsigned.bytes().all(|byte| byte.is_ascii_digit())
}

/// `BigInt(digits).toString()` of a text that is `[-+]?\d+`: no `+`, no leading zeros, no `-0`.
fn canonical_whole(digits: &str) -> String {
    let negative = digits.starts_with('-');
    let unsigned = digits.strip_prefix(['-', '+']).unwrap_or(digits);
    let trimmed = unsigned.trim_start_matches('0');
    if trimmed.is_empty() {
        "0".to_owned()
    } else if negative {
        format!("-{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

fn whole_text(value: Option<&Json>, helper: &str) -> Result<String, HelperProblem> {
    match number_text(value) {
        Some(digits) if is_whole(&digits) => Ok(canonical_whole(&digits)),
        _ => Err(HelperProblem::new(format!("{helper} needs a whole number"))),
    }
}

/// `Number(text)` of a whole number's digits.
fn whole_number(digits: &str) -> f64 {
    js_string_to_number(digits)
}

/// The number of UTF-16 code units of a text, as JavaScript's `length` counts them.
pub(crate) fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

fn hex_of(value: &str, length: usize, helper: &str) -> Result<String, HelperProblem> {
    let hex = value.replace('-', "");
    if js_length(&hex) != length || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(HelperProblem::new(format!("{helper} needs {length} hexadecimal digits")));
    }
    Ok(hex.to_lowercase())
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes as `btoa` writes them: standard base64 with its padding.
pub(crate) fn base64_text(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let [a, b, c] = [chunk.first(), chunk.get(1), chunk.get(2)].map(|each| each.copied().unwrap_or(0));
        let triple = (u32::from(a) << 16) | (u32::from(b) << 8) | u32::from(c);
        let digit = |shift: u32| char::from(BASE64[((triple >> shift) & 63) as usize]);
        out.push(digit(18));
        out.push(digit(12));
        out.push(if chunk.len() > 1 { digit(6) } else { '=' });
        out.push(if chunk.len() > 2 { digit(0) } else { '=' });
    }
    out
}

/// The bytes of a base64 text as `atob` reads it (forgiving: ASCII whitespace dropped, padding optional); `None`
/// where `atob` throws.
pub(crate) fn base64_bytes(text: &str) -> Option<Vec<u8>> {
    let mut data: Vec<u8> = text.bytes().filter(|byte| !matches!(byte, b'\t' | b'\n' | 0x0c | b'\r' | b' ')).collect();
    if !text.is_ascii() {
        return None;
    }
    if data.len().is_multiple_of(4) && data.last() == Some(&b'=') {
        data.pop();
        if data.last() == Some(&b'=') {
            data.pop();
        }
    }
    if data.len() % 4 == 1 {
        return None;
    }
    let mut bits: u32 = 0;
    let mut count = 0;
    let mut bytes = Vec::with_capacity(data.len() * 3 / 4);
    for byte in data {
        let value = BASE64.iter().position(|each| *each == byte)?;
        bits = (bits << 6) | u32::try_from(value).ok()?;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push(u8::try_from((bits >> count) & 0xff).ok()?);
        }
    }
    Some(bytes)
}

/// Whether a character is a line terminator, which `.` of a regular expression does not match.
fn is_line_terminator(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `parseInt(text, 16)`: leading white space, a sign, an optional `0x`, then the hexadecimal digits; `NaN` without.
pub(crate) fn js_parse_int_hex(text: &str) -> f64 {
    let rest = text.trim_start_matches(is_js_space);
    let (negative, rest) = match rest.chars().next() {
        Some('-') => (true, &rest[1..]),
        Some('+') => (false, &rest[1..]),
        _ => (false, rest),
    };
    let rest = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")).unwrap_or(rest);
    let digits: Vec<u32> = rest.chars().map_while(|each| each.to_digit(16)).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let value = digits.iter().fold(0.0, |value, digit| value * 16.0 + f64::from(*digit));
    if negative { -value } else { value }
}

/// The bytes of hexadecimal digits as `HexData` reads them: each pair of characters (`/../gu`) read with `parseInt`.
fn bytes_of_hex(hex: &str) -> Result<Vec<u8>, HelperProblem> {
    let characters: Vec<char> = hex.chars().collect();
    let mut bytes = Vec::new();
    let mut index = 0;
    while index + 1 < characters.len() {
        let (first, second) = (characters[index], characters[index + 1]);
        if is_line_terminator(first) {
            index += 1;
            continue;
        }
        if is_line_terminator(second) {
            index += 2;
            continue;
        }
        let pair: String = [first, second].iter().collect();
        let value = js_parse_int_hex(&pair);
        let value = if value.is_nan() { 0.0 } else { value };
        // `String.fromCharCode` keeps 16 bits; `btoa` throws on a character beyond 255.
        let unit = value.rem_euclid(65_536.0);
        if unit > 255.0 {
            return Err(HelperProblem::new("Invalid character"));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        bytes.push(unit as u8);
        index += 2;
    }
    Ok(bytes)
}

fn base64_of_hex(hex: &str) -> Result<String, HelperProblem> {
    Ok(base64_text(&bytes_of_hex(hex)?))
}

fn binary(base64: &str, sub_type: u8) -> Json {
    json!({ "$binary": { "base64": base64, "subType": format!("{sub_type:02x}") } })
}

fn sub_type_of(value: Option<&Json>, helper: &str) -> Result<u8, HelperProblem> {
    let sub_type = whole_number(&whole_text(value, helper)?);
    if !(0.0..=255.0).contains(&sub_type) {
        return Err(HelperProblem::new(format!("{helper} needs a subtype from 0 to 255")));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(sub_type as u8)
}

/// The text of a Double as canonical Extended JSON writes it: `5.0`, `5.5`, `-0.0`, `Infinity`.
#[must_use]
pub fn double_text(value: f64) -> String {
    if value == 0.0 && value.is_sign_negative() {
        return "-0.0".to_owned();
    }
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e21 {
        return format!("{value:.1}");
    }
    js_number_text(value)
}

/// Whether a text is `\d{4}-\d{2}-\d{2}T[\d:.]+`.
fn is_local_date_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits =
        |range: std::ops::Range<usize>| bytes.get(range).is_some_and(|part| part.iter().all(u8::is_ascii_digit));
    bytes.len() > 11
        && digits(0..4)
        && bytes.get(4) == Some(&b'-')
        && digits(5..7)
        && bytes.get(7) == Some(&b'-')
        && digits(8..10)
        && bytes.get(10) == Some(&b'T')
        && bytes
            .get(11..)
            .is_some_and(|rest| rest.iter().all(|byte| byte.is_ascii_digit() || matches!(byte, b':' | b'.')))
}

/// A text without an offset is read as UTC, as mongosh reads it; JavaScript would read it in the local time.
fn utc_text(value: &str) -> String {
    let trimmed = js_trim(value);
    if is_local_date_time(trimmed) { format!("{trimmed}Z") } else { value.to_owned() }
}

/// A date as canonical Extended JSON, from milliseconds since 1970.
#[must_use]
pub fn date_value(milliseconds: f64) -> Json {
    json!({ "$date": { "$numberLong": js_number_text(milliseconds.trunc()) } })
}

fn date(args: &[Json], makers: &Makers<'_>, helper: &str) -> Helped {
    let Some(first) = args.first() else {
        return makers
            .now
            .map(date_value)
            .ok_or_else(|| HelperProblem::new(format!("{helper}() needs the current time")));
    };
    if let Json::String(text) = first {
        return js_date_parse(&utc_text(text))
            .map(date_value)
            .ok_or_else(|| HelperProblem::new(format!("Invalid date: {}", json_text(first))));
    }
    Ok(date_value(whole_number(&whole_text(Some(first), helper)?)))
}

/// Whether a text is `[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?`, `NaN` or `[-+]?Infinity`.
fn is_decimal_text(digits: &str) -> bool {
    let unsigned = digits.strip_prefix(['-', '+']).unwrap_or(digits);
    if digits == "NaN" || unsigned == "Infinity" {
        return true;
    }
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(index) => (&unsigned[..index], Some(&unsigned[index + 1..])),
        None => (unsigned, None),
    };
    let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let mantissa_ok = match mantissa.split_once('.') {
        Some((whole, fraction)) => {
            all_digits(whole) && all_digits(fraction) && !(whole.is_empty() && fraction.is_empty())
        }
        None => !mantissa.is_empty() && all_digits(mantissa),
    };
    let exponent_ok = exponent.is_none_or(|digits| {
        let digits = digits.strip_prefix(['-', '+']).unwrap_or(digits);
        !digits.is_empty() && all_digits(digits)
    });
    mantissa_ok && exponent_ok
}

fn decimal(value: Option<&Json>) -> Helped {
    match number_text(value) {
        Some(digits) if is_decimal_text(&digits) => Ok(json!({ "$numberDecimal": digits })),
        _ => Err(HelperProblem::new("NumberDecimal needs a number")),
    }
}

fn double(value: Option<&Json>) -> Helped {
    let digits = number_text(value);
    let number = match digits.as_deref() {
        None | Some("") => f64::NAN,
        Some(digits) => js_string_to_number(digits),
    };
    if number.is_nan() && digits.as_deref() != Some("NaN") {
        return Err(HelperProblem::new("Double needs a number"));
    }
    Ok(json!({ "$numberDouble": double_text(number) }))
}

fn int32(value: Option<&Json>) -> Helped {
    let whole = whole_number(&whole_text(value, "NumberInt")?);
    if !(-2_147_483_648.0..=2_147_483_647.0).contains(&whole) {
        return Err(HelperProblem::new("NumberInt needs a number from -2147483648 to 2147483647"));
    }
    Ok(json!({ "$numberInt": js_number_text(whole) }))
}

fn timestamp(args: &[Json]) -> Helped {
    let (t, i) = match args.first() {
        Some(Json::Object(first)) => (first.get("t"), first.get("i")),
        first => (first, args.get(1)),
    };
    let t = whole_number(&whole_text(t, "Timestamp")?);
    let i = whole_number(&whole_text(i, "Timestamp")?);
    Ok(json!({ "$timestamp": { "t": js_number(t), "i": js_number(i) } }))
}

fn db_ref(args: &[Json]) -> Helped {
    let mut reference = JsonObject::new();
    reference.insert("$ref".to_owned(), Json::from(text(args.first(), "DBRef")?));
    reference.insert("$id".to_owned(), args.get(1).cloned().unwrap_or(Json::Null));
    if args.get(2).is_some() {
        reference.insert("$db".to_owned(), Json::from(text(args.get(2), "DBRef")?));
    }
    Ok(Json::Object(reference))
}

fn code(args: &[Json]) -> Helped {
    let source = text(args.first(), "Code")?;
    Ok(match args.get(1) {
        None => json!({ "$code": source }),
        Some(scope) => json!({ "$code": source, "$scope": scope }),
    })
}

fn object_id(args: &[Json], makers: &mut Makers<'_>) -> Helped {
    if let Some(first) = args.first() {
        return Ok(json!({ "$oid": hex_of(text(Some(first), "ObjectId")?, 24, "ObjectId")? }));
    }
    match makers.new_id.as_mut() {
        Some(new_id) => Ok(json!({ "$oid": new_id() })),
        None => Err(HelperProblem::new("ObjectId() needs a new id")),
    }
}

/// The helpers by name, as `query.parse` lists them.
pub const HELPER_NAMES: &[&str] = &[
    "ObjectId",
    "ISODate",
    "Date",
    "NumberLong",
    "Long",
    "NumberInt",
    "Int32",
    "Double",
    "NumberDecimal",
    "Decimal128",
    "UUID",
    "BinData",
    "HexData",
    "MD5",
    "Timestamp",
    "MinKey",
    "MaxKey",
    "DBRef",
    "Code",
    "BSONSymbol",
];

/// Whether a word names a helper; `new` may come only before `Date` and `ObjectId`.
#[must_use]
pub fn is_helper(name: &str, after_new: bool) -> bool {
    if after_new { name == "Date" || name == "ObjectId" } else { HELPER_NAMES.contains(&name) && name != "Date" }
}

/// The value of a helper, or a [`HelperProblem`].
///
/// # Errors
/// A [`HelperProblem`] when the helper is not one or its arguments do not fit it.
pub fn helper_value(name: &str, args: &[Json], makers: &mut Makers<'_>) -> Result<Json, HelperProblem> {
    let first = args.first();
    match name {
        "ObjectId" => object_id(args, makers),
        "ISODate" => date(args, makers, "ISODate"),
        "Date" => date(args, makers, "Date"),
        "NumberLong" => Ok(json!({ "$numberLong": whole_text(first, "NumberLong")? })),
        "Long" => Ok(json!({ "$numberLong": whole_text(first, "Long")? })),
        "NumberInt" | "Int32" => int32(first),
        "Double" => double(first),
        "NumberDecimal" | "Decimal128" => decimal(first),
        "UUID" => Ok(binary(&base64_of_hex(&hex_of(text(first, "UUID")?, 32, "UUID")?)?, 4)),
        "BinData" => {
            let data = text(args.get(1), "BinData")?;
            Ok(binary(data, sub_type_of(first, "BinData")?))
        }
        "HexData" => {
            let data = base64_of_hex(&text(args.get(1), "HexData")?.to_lowercase())?;
            Ok(binary(&data, sub_type_of(first, "HexData")?))
        }
        "MD5" => Ok(binary(&base64_of_hex(&hex_of(text(first, "MD5")?, 32, "MD5")?)?, 5)),
        "Timestamp" => timestamp(args),
        "MinKey" => Ok(json!({ "$minKey": 1 })),
        "MaxKey" => Ok(json!({ "$maxKey": 1 })),
        "DBRef" => db_ref(args),
        "Code" => code(args),
        "BSONSymbol" => Ok(json!({ "$symbol": text(first, "BSONSymbol")? })),
        _ => Err(HelperProblem::new(format!("{name} is not a helper of mongosh syntax"))),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn writes_base64_as_btoa_and_reads_it_as_atob() {
        assert_eq!(base64_text(b"hello"), "aGVsbG8=");
        assert_eq!(base64_text(b"hi"), "aGk=");
        assert_eq!(base64_bytes("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_bytes("aGVsbG8").unwrap(), b"hello");
        assert_eq!(base64_bytes("a"), None);
    }

    #[test]
    fn writes_doubles_as_canonical_extended_json() {
        assert_eq!(double_text(5.0), "5.0");
        assert_eq!(double_text(5.5), "5.5");
        assert_eq!(double_text(-0.0), "-0.0");
        assert_eq!(double_text(f64::INFINITY), "Infinity");
        assert_eq!(double_text(1e21), "1e+21");
        assert_eq!(double_text(1e20), "100000000000000000000.0");
    }
}
