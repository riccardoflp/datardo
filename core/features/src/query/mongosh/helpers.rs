//! Ported from `src/features/query/mongosh/helpers.ts`
//! The helpers of mongosh syntax that make typed values: `ObjectId("…")`, `ISODate("…")`, `NumberLong(5)`, `UUID("…")`
//! and the others of `query.parse`'s table. Their arguments are read as values and checked; nothing is called.

use crate::query::mongosh::ejson::{
    JsonObject, binary, bytes_of_base64, bytes_of_hex, date_value, decimal, double, int32, int64, is_integer,
    js_date_parse, js_string_to_number, json_object, number_of, object_id, timestamp,
};
use crate::query::mongosh::scanner::{
    Cursor, Scanned, WholeNumber, fail, fail_at, fits_int, is, number_value, peek, read_number_text, skip_space,
    unexpected_here, whole_number,
};
use crate::query::text;
use datardo_shared::json::Json;
use datardo_shared::text_units::{js_number_text, js_trim};

/// An argument of a helper: a number, kept as written, or any other value; and where it starts.
enum Argument {
    Number { written: String, at: usize },
    Value { value: Json, at: usize },
}

impl Argument {
    fn at(&self) -> usize {
        match self {
            Self::Number { at, .. } | Self::Value { at, .. } => *at,
        }
    }
}

/// What a helper is given: the reader, its arguments, and where its name starts.
struct Call<'c, 'a> {
    cursor: &'c Cursor<'a>,
    name: &'c str,
    args: Vec<Argument>,
    at: usize,
}

type Helper = fn(&Call<'_, '_>) -> Scanned<Json>;

/// Reads any value: the reader's own `read_value`, given by the reader so that this module does not use it.
pub type ValueReader = fn(&mut Cursor<'_>) -> Scanned<Json>;

fn unexpected<T>(cursor: &Cursor<'_>) -> Scanned<T> {
    let message = if peek(cursor, 0).is_none() { text::parse::ENDS_EARLY.to_owned() } else { unexpected_here(cursor) };
    fail(cursor, message)
}

fn starts_number(unit: Option<u16>) -> bool {
    unit.is_some_and(|unit| u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_digit() || b"+-.".contains(&byte)))
}

fn read_argument(cursor: &mut Cursor<'_>, read_value: ValueReader) -> Scanned<Argument> {
    let at = cursor.at;
    Ok(if starts_number(peek(cursor, 0)) {
        Argument::Number { written: read_number_text(cursor)?, at }
    } else {
        Argument::Value { value: read_value(cursor)?, at }
    })
}

fn read_arguments(cursor: &mut Cursor<'_>, read_value: ValueReader) -> Scanned<Vec<Argument>> {
    skip_space(cursor)?;
    if !is(peek(cursor, 0), '(') {
        return unexpected(cursor);
    }
    cursor.at += 1;
    let mut args = Vec::new();
    loop {
        skip_space(cursor)?;
        if is(peek(cursor, 0), ')') {
            cursor.at += 1;
            return Ok(args);
        }
        args.push(read_argument(cursor, read_value)?);
        skip_space(cursor)?;
        if is(peek(cursor, 0), ',') {
            cursor.at += 1;
        } else if !is(peek(cursor, 0), ')') {
            return unexpected(cursor);
        }
    }
}

fn bad_argument<T>(call: &Call<'_, '_>, index: usize) -> Scanned<T> {
    fail_at(text::parse::bad_argument(call.name), call.args.get(index).map_or(call.at, Argument::at))
}

fn only_argument<'c>(call: &'c Call<'_, '_>) -> Scanned<&'c Argument> {
    match call.args.as_slice() {
        [first] => Ok(first),
        _ => bad_argument(call, 1),
    }
}

/// The string an argument holds; `None` for a number or another value.
fn string_of(argument: Option<&Argument>) -> Option<&str> {
    match argument {
        Some(Argument::Value { value: Json::String(text), .. }) => Some(text),
        _ => None,
    }
}

/// The text of an argument that may be written as a number or as a string of one.
fn numeric_text(argument: Option<&Argument>) -> Option<&str> {
    match argument {
        Some(Argument::Number { written, .. }) => Some(written),
        _ => string_of(argument).map(js_trim),
    }
}

/// The value of an argument, a number read with its type.
fn value_of(argument: &Argument) -> Json {
    match argument {
        Argument::Number { written, .. } => number_value(written),
        Argument::Value { value, .. } => value.clone(),
    }
}

/// The whole number an argument holds, written as digits or as a string of digits.
fn whole_argument(call: &Call<'_, '_>, index: usize) -> Scanned<WholeNumber> {
    match numeric_text(call.args.get(index)).and_then(whole_number) {
        Some(whole) => Ok(whole),
        None => bad_argument(call, index),
    }
}

fn is_hex_of_length(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn object_id_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    if call.args.is_empty() {
        return Ok(Json::Object(object_id(&(call.cursor.new_id)())));
    }
    match string_of(Some(only_argument(call)?)) {
        Some(hex) if is_hex_of_length(hex, 24) => Ok(Json::Object(object_id(hex))),
        _ => bad_argument(call, 0),
    }
}

/// Whether a text is a date and a time without an offset: `^\d{4}-\d{2}-\d{2}T[\d:.]+$`.
fn is_date_and_time(written: &str) -> bool {
    let bytes = written.as_bytes();
    let digits =
        |range: std::ops::Range<usize>| bytes.get(range).is_some_and(|part| part.iter().all(u8::is_ascii_digit));
    bytes.len() > 11
        && digits(0..4)
        && bytes.get(4) == Some(&b'-')
        && digits(5..7)
        && bytes.get(7) == Some(&b'-')
        && digits(8..10)
        && bytes.get(10) == Some(&b'T')
        && bytes.get(11..).is_some_and(|rest| rest.iter().all(|byte| byte.is_ascii_digit() || b":.".contains(byte)))
}

/// A date from the text JavaScript's `Date` reads; a date and time without an offset is in UTC, as mongosh reads it.
#[must_use]
pub fn date_of_text(written: &str) -> Option<JsonObject> {
    let time = if is_date_and_time(written) { js_date_parse(&format!("{written}Z")) } else { js_date_parse(written) };
    if time.is_nan() { None } else { Some(date_value(&js_number_text(time))) }
}

fn date_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    if call.args.is_empty() {
        return Ok(Json::Object(date_value(&js_number_text(call.cursor.now))));
    }
    let argument = only_argument(call)?;
    if let Argument::Number { .. } = argument {
        let milliseconds = whole_argument(call, 0)?;
        return match milliseconds.exact {
            Some(value) if fits_int(&milliseconds, 64) => Ok(Json::Object(date_value(&value.to_string()))),
            _ => bad_argument(call, 0),
        };
    }
    let Some(written) = string_of(Some(argument)) else {
        return bad_argument(call, 0);
    };
    match date_of_text(written) {
        Some(date) => Ok(Json::Object(date)),
        None => fail_at(text::parse::invalid_date(written), argument.at()),
    }
}

fn long_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    only_argument(call)?;
    let value = whole_argument(call, 0)?;
    match value.exact {
        Some(exact) if fits_int(&value, 64) => Ok(Json::Object(int64(&exact.to_string()))),
        _ => bad_argument(call, 0),
    }
}

fn int_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    only_argument(call)?;
    let value = whole_argument(call, 0)?;
    if fits_int(&value, 32) { Ok(Json::Object(int32(value.number))) } else { bad_argument(call, 0) }
}

/// Whether a text is `^[+-]?(?:(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?|NaN|Infinity)$`.
fn is_decimal_text(written: &str) -> bool {
    let unsigned = written.strip_prefix(['+', '-']).unwrap_or(written);
    if unsigned == "NaN" || unsigned == "Infinity" {
        return true;
    }
    let bytes = unsigned.as_bytes();
    let run =
        |from: usize| bytes.get(from..).unwrap_or_default().iter().take_while(|byte| byte.is_ascii_digit()).count();
    let mut at = run(0);
    if at > 0 {
        if bytes.get(at) == Some(&b'.') {
            at += 1 + run(at + 1);
        }
    } else if bytes.first() == Some(&b'.') && run(1) > 0 {
        at = 1 + run(1);
    } else {
        return false;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));
        let digits = run(at + 1 + sign);
        if digits == 0 {
            return false;
        }
        at += 1 + sign + digits;
    }
    at == bytes.len()
}

fn double_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    match numeric_text(Some(only_argument(call)?)) {
        Some(written) if is_decimal_text(written) => {
            Ok(Json::Object(double(js_string_to_number(written.strip_prefix('+').unwrap_or(written)))))
        }
        _ => bad_argument(call, 0),
    }
}

fn decimal_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    match numeric_text(Some(only_argument(call)?)) {
        Some(written) if is_decimal_text(written) => Ok(Json::Object(decimal(written))),
        _ => bad_argument(call, 0),
    }
}

/// A UUID from its 32 hexadecimal digits, with or without dashes, in any case; `None` when it is not one.
#[must_use]
pub fn uuid_value(written: &str) -> Option<JsonObject> {
    let hex = written.replace('-', "");
    if !is_hex_of_length(&hex, 32) {
        return None;
    }
    bytes_of_hex(&hex).map(|bytes| binary(&bytes, 4))
}

fn uuid_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    match string_of(Some(only_argument(call)?)).and_then(uuid_value) {
        Some(uuid) => Ok(Json::Object(uuid)),
        None => bad_argument(call, 0),
    }
}

/// `BinData(0, "…")` and `HexData(0, "…")`: a subtype from 0 to 255, and bytes read by `bytes_of`.
fn binary_helper(call: &Call<'_, '_>, bytes_of: fn(&str) -> Option<Vec<u8>>) -> Scanned<Json> {
    if call.args.len() != 2 {
        return bad_argument(call, call.args.len());
    }
    let sub_type = whole_argument(call, 0)?;
    let bytes = string_of(call.args.get(1)).and_then(bytes_of);
    let Some(sub_type) = sub_type.exact.filter(|value| (0..=255).contains(value)) else {
        return bad_argument(call, 0);
    };
    match bytes {
        Some(bytes) => Ok(Json::Object(binary(&bytes, u32::try_from(sub_type).unwrap_or(0)))),
        None => bad_argument(call, 1),
    }
}

fn bin_data_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    binary_helper(call, bytes_of_base64)
}

fn hex_data_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    binary_helper(call, bytes_of_hex)
}

fn md5_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    let bytes = string_of(Some(only_argument(call)?)).filter(|hex| is_hex_of_length(hex, 32)).and_then(bytes_of_hex);
    match bytes {
        Some(bytes) => Ok(Json::Object(binary(&bytes, 5))),
        None => bad_argument(call, 0),
    }
}

fn timestamp_part(call: &Call<'_, '_>, value: Option<&Json>, index: usize) -> Scanned<f64> {
    match number_of(value) {
        Some(number) if is_integer(number) && (0.0..=4_294_967_295.0).contains(&number) => Ok(number),
        _ => bad_argument(call, index),
    }
}

fn timestamp_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    if let [Argument::Value { value, .. }] = call.args.as_slice()
        && let Some(fields) = json_object(Some(value))
    {
        if fields.len() != 2 {
            return bad_argument(call, 0);
        }
        let seconds = timestamp_part(call, fields.get("t"), 0)?;
        let increment = timestamp_part(call, fields.get("i"), 0)?;
        return Ok(Json::Object(timestamp(seconds, increment)));
    }
    let [first, second] = call.args.as_slice() else {
        return bad_argument(call, call.args.len());
    };
    let seconds = timestamp_part(call, Some(&value_of(first)), 0)?;
    let increment = timestamp_part(call, Some(&value_of(second)), 1)?;
    Ok(Json::Object(timestamp(seconds, increment)))
}

fn db_ref_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    let collection = call.args.first();
    let id = call.args.get(1);
    let database = call.args.get(2);
    let name = string_of(collection);
    let (Some(name), Some(id)) = (name, id) else {
        return bad_argument(call, if name.is_none() { 0 } else { 3 });
    };
    if call.args.len() > 3 {
        return bad_argument(call, 3);
    }
    let db = string_of(database);
    if database.is_some() && db.is_none() {
        return bad_argument(call, 2);
    }
    let mut object = JsonObject::new();
    object.insert("$ref".to_owned(), Json::String(name.to_owned()));
    object.insert("$id".to_owned(), value_of(id));
    if let Some(db) = db {
        object.insert("$db".to_owned(), Json::String(db.to_owned()));
    }
    Ok(Json::Object(object))
}

fn code_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    let body = string_of(call.args.first());
    let Some(body) = body.filter(|_| call.args.len() <= 2) else {
        return bad_argument(call, if body.is_none() { 0 } else { 2 });
    };
    let mut object = JsonObject::new();
    object.insert("$code".to_owned(), Json::String(body.to_owned()));
    match call.args.get(1) {
        None => Ok(Json::Object(object)),
        Some(Argument::Value { value: scope @ Json::Object(_), .. }) => {
            object.insert("$scope".to_owned(), scope.clone());
            Ok(Json::Object(object))
        }
        Some(_) => bad_argument(call, 1),
    }
}

fn symbol_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    match string_of(Some(only_argument(call)?)) {
        Some(value) => {
            let mut object = JsonObject::new();
            object.insert("$symbol".to_owned(), Json::String(value.to_owned()));
            Ok(Json::Object(object))
        }
        None => bad_argument(call, 0),
    }
}

fn key_helper(call: &Call<'_, '_>, key: &str) -> Scanned<Json> {
    if !call.args.is_empty() {
        return bad_argument(call, 0);
    }
    let mut object = JsonObject::new();
    object.insert(key.to_owned(), Json::from(1));
    Ok(Json::Object(object))
}

fn min_key_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    key_helper(call, "$minKey")
}

fn max_key_helper(call: &Call<'_, '_>) -> Scanned<Json> {
    key_helper(call, "$maxKey")
}

/// The helper of a name.
fn helper(name: &str) -> Option<Helper> {
    let found: Helper = match name {
        "ObjectId" => object_id_helper,
        "ISODate" | "Date" => date_helper,
        "NumberLong" | "Long" => long_helper,
        "NumberInt" | "Int32" => int_helper,
        "Double" => double_helper,
        "NumberDecimal" | "Decimal128" => decimal_helper,
        "UUID" => uuid_helper,
        "BinData" => bin_data_helper,
        "HexData" => hex_data_helper,
        "MD5" => md5_helper,
        "Timestamp" => timestamp_helper,
        "MinKey" => min_key_helper,
        "MaxKey" => max_key_helper,
        "DBRef" => db_ref_helper,
        "Code" => code_helper,
        "BSONSymbol" => symbol_helper,
        _ => return None,
    };
    Some(found)
}

/// Whether a word is the name of a helper.
#[must_use]
pub fn is_helper(word: &str) -> bool {
    helper(word).is_some()
}

/// Reads the arguments of a helper whose name was just read, and makes its value.
///
/// # Errors
/// A name that is not a helper's, arguments that cannot be read or are wrong.
pub fn call_helper(cursor: &mut Cursor<'_>, name: &str, at: usize, read_value: ValueReader) -> Scanned<Json> {
    let Some(helper) = helper(name) else {
        return fail_at(text::parse::unknown_name(name), at);
    };
    let args = read_arguments(cursor, read_value)?;
    helper(&Call { cursor, name, args, at })
}
