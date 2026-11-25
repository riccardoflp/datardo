//! Values of MongoDB as canonical Extended JSON, both ways, as the TypeScript engine read and wrote them with js-bson
//! (`BSON.EJSON.deserialize` and `serialize` with `relaxed: false`), so that what crosses the bridge is the same JSON
//! and every BSON type survives (R5.5). Ported from `fromExtendedJson` and `toExtendedJson`
//! (`src/engines/mongodb/methods.ts`) and `documentOfBytes` (`document-bytes.ts`).
//!
//! What js-bson does is kept where it shows: a plain JSON number is an `Int32` when it is whole and fits, a `Long`
//! when it is whole and fits 64 bits, a `Double` otherwise; `{ "$undefined": true }` is read as `null`; a double is
//! written as JavaScript writes a number, with `.0` when it is whole; a `DBPointer` is read as the document of a
//! `DBRef`.

use crate::error::EngineError;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bson::oid::ObjectId;
use bson::spec::BinarySubtype;
use bson::{Binary, Bson, DateTime, Decimal128, Document, JavaScriptCodeWithScope, Regex, Timestamp};
use datardo_shared::json::{Json, JsonObject};

/// A number as JavaScript writes it (`Number.prototype.toString`): `1`, `1.5`, `1e+21`, `1e-7`, `NaN`.
#[must_use]
pub fn js_number_text(number: f64) -> String {
    if number.is_nan() {
        return "NaN".to_owned();
    }
    if number.is_infinite() {
        return if number > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if number == 0.0 {
        return "0".to_owned();
    }
    // The shortest digits that read back to the same number, and the exponent of the first.
    let scientific = format!("{:e}", number.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((scientific.as_str(), "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let exponent: i64 = exponent.parse().unwrap_or(0);
    let count = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    let point = exponent + 1;
    let sign = if number < 0.0 { "-" } else { "" };
    let text = if count <= point && point <= 21 {
        format!("{digits}{}", "0".repeat(usize::try_from(point - count).unwrap_or(0)))
    } else if 0 < point && point <= 21 {
        let (whole, fraction) = digits.split_at(usize::try_from(point).unwrap_or(0));
        format!("{whole}.{fraction}")
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat(usize::try_from(-point).unwrap_or(0)))
    } else {
        let written = point - 1;
        let exponent = if written >= 0 { format!("+{written}") } else { written.to_string() };
        match digits.split_at(1) {
            (first, "") => format!("{first}e{exponent}"),
            (first, rest) => format!("{first}.{rest}e{exponent}"),
        }
    };
    format!("{sign}{text}")
}

/// A double as js-bson writes it in canonical Extended JSON: `1.0` when whole, `-0.0`, `Infinity`, `NaN`.
fn double_text(number: f64) -> String {
    if number == 0.0 && number.is_sign_negative() {
        return "-0.0".to_owned();
    }
    if number.is_finite() && number.fract() == 0.0 && number.abs() < 1e21 {
        return format!("{}.0", js_number_text(number));
    }
    js_number_text(number)
}

fn tagged(key: &str, value: Json) -> Json {
    let mut object = JsonObject::new();
    object.insert(key.to_owned(), value);
    Json::Object(object)
}

fn tagged_text(key: &str, value: String) -> Json {
    tagged(key, Json::String(value))
}

/// The two hexadecimal digits of a subtype of binary, as js-bson writes them.
fn subtype_text(subtype: BinarySubtype) -> String {
    format!("{:02x}", u8::from(subtype))
}

/// A document as canonical Extended JSON, its fields in order.
#[must_use]
pub fn document_json(document: &Document) -> Json {
    Json::Object(document.iter().map(|(key, value)| (key.clone(), to_canonical(value))).collect())
}

/// A value as canonical Extended JSON, as js-bson writes it.
#[must_use]
pub fn to_canonical(value: &Bson) -> Json {
    match value {
        Bson::Double(number) => tagged_text("$numberDouble", double_text(*number)),
        Bson::String(text) => Json::String(text.clone()),
        Bson::Array(items) => Json::Array(items.iter().map(to_canonical).collect()),
        Bson::Document(document) => document_json(document),
        Bson::Boolean(flag) => Json::Bool(*flag),
        Bson::Null => Json::Null,
        Bson::RegularExpression(regex) => {
            let mut inner = JsonObject::new();
            inner.insert("pattern".into(), Json::String(regex.pattern.to_string()));
            inner.insert("options".into(), Json::String(regex.options.to_string()));
            tagged("$regularExpression", Json::Object(inner))
        }
        Bson::JavaScriptCode(code) => tagged_text("$code", code.clone()),
        Bson::JavaScriptCodeWithScope(code) => {
            let mut object = JsonObject::new();
            object.insert("$code".into(), Json::String(code.code.clone()));
            object.insert("$scope".into(), document_json(&code.scope));
            Json::Object(object)
        }
        Bson::Int32(number) => tagged_text("$numberInt", number.to_string()),
        Bson::Int64(number) => tagged_text("$numberLong", number.to_string()),
        Bson::Timestamp(timestamp) => {
            let mut inner = JsonObject::new();
            inner.insert("t".into(), Json::from(timestamp.time));
            inner.insert("i".into(), Json::from(timestamp.increment));
            tagged("$timestamp", Json::Object(inner))
        }
        Bson::Binary(binary) => {
            let mut inner = JsonObject::new();
            inner.insert("base64".into(), Json::String(STANDARD.encode(&binary.bytes)));
            inner.insert("subType".into(), Json::String(subtype_text(binary.subtype)));
            tagged("$binary", Json::Object(inner))
        }
        Bson::ObjectId(id) => tagged_text("$oid", id.to_hex()),
        Bson::DateTime(date) => tagged("$date", tagged_text("$numberLong", date.timestamp_millis().to_string())),
        Bson::Symbol(text) => tagged_text("$symbol", text.clone()),
        Bson::Decimal128(decimal) => tagged_text("$numberDecimal", decimal.to_string()),
        Bson::Undefined => tagged("$undefined", Json::Bool(true)),
        Bson::MaxKey => tagged("$maxKey", Json::from(1)),
        Bson::MinKey => tagged("$minKey", Json::from(1)),
        // js-bson reads a DBPointer as a DBRef: `{ $ref, $id }`.
        Bson::DbPointer(_) => match value.clone().into_canonical_extjson() {
            Json::Object(mut object) => object.remove("$dbPointer").unwrap_or(Json::Null),
            other => other,
        },
    }
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new(message.into())
}

/// A plain JSON number as js-bson reads it when values are not relaxed: whole and within 32 bits an `Int32`, whole
/// and within 64 bits a `Long`, otherwise a `Double`.
fn number_bson(number: &serde_json::Number) -> Bson {
    if let Some(whole) = number.as_i64() {
        return i32::try_from(whole).map_or(Bson::Int64(whole), Bson::Int32);
    }
    let value = number.as_f64().unwrap_or(f64::NAN);
    js_number_bson(value)
}

/// A number of JavaScript as js-bson writes it to BSON: whole and within 32 bits an `Int32`, whole and within 64 bits
/// a `Long`, otherwise a `Double`. `-0` stays a `Double`.
#[must_use]
pub fn js_number_bson(value: f64) -> Bson {
    let negative_zero = value == 0.0 && value.is_sign_negative();
    if value.is_finite() && value.fract() == 0.0 && !negative_zero {
        if value >= f64::from(i32::MIN) && value <= f64::from(i32::MAX) {
            #[allow(clippy::cast_possible_truncation)]
            return Bson::Int32(value as i32);
        }
        #[allow(clippy::cast_precision_loss)]
        if value >= i64::MIN as f64 && value < i64::MAX as f64 {
            #[allow(clippy::cast_possible_truncation)]
            return Bson::Int64(value as i64);
        }
    }
    Bson::Double(value)
}

/// A reply of a command as the TypeScript driver gave it: `db.command` read its reply with the values promoted, so a
/// whole double and a long within 53 bits came back as numbers of JavaScript, written as an `Int32` when they fit.
#[must_use]
pub fn promoted(value: Bson) -> Bson {
    match value {
        Bson::Double(number) => js_number_bson(number),
        Bson::Int64(number) if number.unsigned_abs() <= 1 << 53 => {
            i32::try_from(number).map_or(Bson::Int64(number), Bson::Int32)
        }
        Bson::Document(document) => Bson::Document(promoted_document(document)),
        Bson::Array(items) => Bson::Array(items.into_iter().map(promoted).collect()),
        other => other,
    }
}

/// A document of a command's reply as the TypeScript driver gave it (see [`promoted`]).
#[must_use]
pub fn promoted_document(document: Document) -> Document {
    document.into_iter().map(|(key, value)| (key, promoted(value))).collect()
}

/// A count as the number of JavaScript the driver gave.
#[must_use]
pub fn count_bson(count: u64) -> Bson {
    #[allow(clippy::cast_precision_loss)]
    js_number_bson(count as f64)
}

/// The text of a value that must be one.
fn text_of<'a>(value: &'a Bson, what: &str) -> Result<&'a str, EngineError> {
    value.as_str().ok_or_else(|| invalid(format!("{what} must be a string")))
}

/// A whole number of a value read from Extended JSON.
fn whole_of(value: Option<&Bson>) -> Option<i64> {
    match value? {
        Bson::Int32(number) => Some(i64::from(*number)),
        Bson::Int64(number) => Some(*number),
        #[allow(clippy::cast_possible_truncation)]
        Bson::Double(number) if number.fract() == 0.0 => Some(*number as i64),
        _ => None,
    }
}

/// The bytes of a UUID written with or without its dashes.
fn uuid_bytes(text: &str) -> Result<Vec<u8>, EngineError> {
    let hex: String = text.chars().filter(|each| *each != '-').collect();
    if hex.len() != 32 {
        return Err(invalid("UUID string representation must be 32 hex digits or canonical hyphenated representation"));
    }
    (0..16)
        .map(|at| u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| invalid("UUID string representation must be 32 hex digits or canonical hyphenated representation"))
}

fn regex(pattern: &str, options: &str) -> Result<Bson, EngineError> {
    let mut sorted: Vec<char> = options.chars().collect();
    sorted.sort_unstable();
    let options: String = sorted.into_iter().collect();
    Ok(Bson::RegularExpression(Regex {
        pattern: pattern.to_owned().try_into().map_err(|_| invalid("a regular expression cannot hold a null byte"))?,
        options: options
            .try_into()
            .map_err(|_| invalid("the options of a regular expression cannot hold a null byte"))?,
    }))
}

/// A date of `$date`: an ISO-8601 text, a `Long` of milliseconds, or a number.
fn date_of(value: &Bson) -> Result<Bson, EngineError> {
    let milliseconds = match value {
        Bson::String(text) => {
            let parsed = DateTime::parse_rfc3339_str(text)
                .or_else(|_| DateTime::parse_rfc3339_str(format!("{text}T00:00:00Z")))
                .map_err(|_| invalid(format!("Invalid EJSON date: {text}")))?;
            parsed.timestamp_millis()
        }
        Bson::Int64(number) => *number,
        Bson::Int32(number) => i64::from(*number),
        #[allow(clippy::cast_possible_truncation)]
        Bson::Double(number) if number.is_finite() => *number as i64,
        _ => return Err(invalid("Unrecognized type for EJSON date")),
    };
    Ok(Bson::DateTime(DateTime::from_millis(milliseconds)))
}

/// The value of a document of Extended JSON whose fields are already read, by the first of its keys that names a
/// type; the document itself when none does.
fn typed(document: Document) -> Result<Bson, EngineError> {
    let key = document
        .iter()
        .filter(|(key, value)| key.starts_with('$') && !matches!(value, Bson::Null))
        .map(|(key, _)| key.as_str())
        .find(|key| {
            matches!(
                *key,
                "$oid"
                    | "$binary"
                    | "$uuid"
                    | "$symbol"
                    | "$numberInt"
                    | "$numberDecimal"
                    | "$numberDouble"
                    | "$numberLong"
                    | "$minKey"
                    | "$maxKey"
                    | "$regex"
                    | "$regularExpression"
                    | "$timestamp"
            )
        })
        .map(str::to_owned);
    let get = |name: &str| document.get(name).cloned().unwrap_or(Bson::Null);
    match key.as_deref() {
        Some("$oid") => {
            let text = get("$oid");
            let hex = text_of(&text, "$oid")?;
            ObjectId::parse_str(hex)
                .map(Bson::ObjectId)
                .map_err(|_| invalid(format!("input must be a 24 character hex string: {hex}")))
        }
        Some("$binary") => {
            let Bson::Document(inner) = get("$binary") else {
                return Err(invalid("Unexpected Binary Extended JSON format"));
            };
            let base64 = inner.get_str("base64").map_err(|_| invalid("Unexpected Binary Extended JSON format"))?;
            let bytes = STANDARD.decode(base64).map_err(|_| invalid("Unexpected Binary Extended JSON format"))?;
            let subtype = match inner.get_str("subType") {
                Ok(text) if !text.is_empty() => u8::from_str_radix(text, 16).unwrap_or(0),
                _ => 0,
            };
            Ok(Bson::Binary(Binary { subtype: BinarySubtype::from(subtype), bytes }))
        }
        Some("$uuid") => {
            let text = get("$uuid");
            Ok(Bson::Binary(Binary { subtype: BinarySubtype::Uuid, bytes: uuid_bytes(text_of(&text, "$uuid")?)? }))
        }
        Some("$symbol") => Ok(Bson::Symbol(text_of(&get("$symbol"), "$symbol")?.to_owned())),
        Some("$numberInt") => {
            let text = get("$numberInt");
            let text = text_of(&text, "$numberInt")?;
            text.trim()
                .parse::<i32>()
                .map(Bson::Int32)
                .map_err(|_| invalid(format!("$numberInt string \"{text}\" is in an invalid format")))
        }
        Some("$numberLong") => {
            let text = get("$numberLong");
            let text = text_of(&text, "$numberLong")?;
            text.parse::<i64>()
                .map(Bson::Int64)
                .map_err(|_| invalid(format!("$numberLong string \"{text}\" is in an invalid format")))
        }
        Some("$numberDouble") => {
            let text = get("$numberDouble");
            let text = text_of(&text, "$numberDouble")?;
            let number = match text.trim() {
                "Infinity" | "+Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                "NaN" => f64::NAN,
                other => other.parse::<f64>().unwrap_or(f64::NAN),
            };
            Ok(Bson::Double(number))
        }
        Some("$numberDecimal") => {
            let text = get("$numberDecimal");
            let text = text_of(&text, "$numberDecimal")?;
            text.parse::<Decimal128>()
                .map(Bson::Decimal128)
                .map_err(|_| invalid(format!("{text} not a valid Decimal128 string")))
        }
        Some("$minKey") => Ok(Bson::MinKey),
        Some("$maxKey") => Ok(Bson::MaxKey),
        Some("$regularExpression") => {
            let Bson::Document(inner) = get("$regularExpression") else {
                return Err(invalid("Unexpected BSONRegExp EJSON object form"));
            };
            let pattern = inner.get_str("pattern").map_err(|_| invalid("Unexpected BSONRegExp EJSON object form"))?;
            regex(pattern, inner.get_str("options").unwrap_or(""))
        }
        // The legacy form of a query (`{ $regex: "a", $options: "i" }`) is a regular expression; a `$regex` that is
        // one already is the operator of a query, left as it is.
        Some("$regex") => match get("$regex") {
            Bson::String(pattern) => {
                let options = document.get_str("$options").unwrap_or("");
                regex(&pattern, options)
            }
            _ => Ok(Bson::Document(document)),
        },
        Some("$timestamp") => {
            let Bson::Document(inner) = get("$timestamp") else {
                return Err(invalid("Timestamp must be an object { t, i }"));
            };
            let part = |name: &str| {
                whole_of(inner.get(name))
                    .and_then(|number| u32::try_from(number).ok())
                    .ok_or_else(|| invalid("Timestamp parts must be unsigned 32-bit integers"))
            };
            Ok(Bson::Timestamp(Timestamp { time: part("t")?, increment: part("i")? }))
        }
        _ => untyped(document),
    }
}

/// A document whose keys name no type of the table: a date, code, a `DBPointer`, or the document itself.
fn untyped(mut document: Document) -> Result<Bson, EngineError> {
    if let Some(date) = document.get("$date").filter(|date| !matches!(date, Bson::Null)) {
        return date_of(date);
    }
    if let Some(Bson::String(code)) = document.get("$code") {
        return Ok(match document.get("$scope") {
            Some(Bson::Document(scope)) => {
                Bson::JavaScriptCodeWithScope(JavaScriptCodeWithScope { code: code.clone(), scope: scope.clone() })
            }
            _ => Bson::JavaScriptCode(code.clone()),
        });
    }
    if let Some(Bson::Document(pointer)) = document.remove("$dbPointer") {
        return Ok(Bson::Document(pointer));
    }
    Ok(Bson::Document(document))
}

/// Whether js-bson takes a value of `$undefined` as true.
fn is_truthy(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(flag) => *flag,
        Json::Number(number) => number.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Json::String(text) => !text.is_empty(),
        Json::Array(_) | Json::Object(_) => true,
    }
}

/// A value of Extended JSON as the driver takes it, its types kept.
///
/// # Errors
/// When a typed value is not well formed: an `$oid` that is not 24 hexadecimal digits, a `$numberLong` that is not
/// a whole number.
pub fn from_extended(value: &Json) -> Result<Bson, EngineError> {
    match value {
        Json::Null => Ok(Bson::Null),
        Json::Bool(flag) => Ok(Bson::Boolean(*flag)),
        Json::Number(number) => Ok(number_bson(number)),
        Json::String(text) => Ok(Bson::String(text.clone())),
        Json::Array(items) => items.iter().map(from_extended).collect::<Result<Vec<_>, _>>().map(Bson::Array),
        Json::Object(object) => {
            // js-bson reads a BSON undefined as null: the driver cannot write it (`unwritable.rs`).
            if object.get("$undefined").is_some_and(is_truthy) {
                return Ok(Bson::Null);
            }
            let mut document = Document::new();
            for (key, each) in object {
                document.insert(key.clone(), from_extended(each)?);
            }
            typed(document)
        }
    }
}

/// A document of Extended JSON; anything else is an empty document, as the TypeScript `document()` made it.
///
/// # Errors
/// As [`from_extended`].
pub fn document_from(value: &Json) -> Result<Document, EngineError> {
    match from_extended(value)? {
        Bson::Document(document) => Ok(document),
        _ => Ok(Document::new()),
    }
}

/// A document read as BSON bytes, as canonical Extended JSON with every type as the server holds it.
///
/// # Errors
/// When the bytes are not a document.
pub fn document_of_bytes(bytes: &[u8]) -> Result<Json, EngineError> {
    let raw = bson::RawDocument::from_bytes(bytes).map_err(|error| EngineError::new(error.to_string()))?;
    let document = Document::try_from(raw).map_err(|error| EngineError::new(error.to_string()))?;
    Ok(document_json(&document))
}

/// The BSON bytes of a document of canonical Extended JSON, which the undo history fingerprints and measures
/// (`undo.record`): the bytes the server stores, types kept.
///
/// # Errors
/// When the value is not well formed Extended JSON.
pub fn bson_bytes(document: &Json) -> Result<Vec<u8>, EngineError> {
    document_from(document)?.to_vec().map_err(|error| EngineError::new(error.to_string()))
}

/// A new `ObjectId` as canonical Extended JSON: the `_id` of the files document of a file being uploaded.
#[must_use]
pub fn new_object_id() -> Json {
    tagged_text("$oid", ObjectId::new().to_hex())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn round_trip(value: &Json) -> Json {
        from_extended(value).map(|bson| to_canonical(&bson)).unwrap_or(Json::Null)
    }

    mod the_values_of_the_mongodb_engine {
        use super::*;

        #[test]
        fn keep_their_bson_types_through_canonical_extended_json() {
            let value = json!({
                "i": { "$numberInt": "1" },
                "d": { "$numberDouble": "1.0" },
                "l": { "$numberLong": "9007199254740993" },
                "m": { "$numberDecimal": "0.1" },
                "b": { "$binary": { "base64": "/wBB", "subType": "00" } },
            });
            assert_eq!(round_trip(&value), value);
        }

        #[test]
        fn keep_every_other_type_and_the_order_of_fields() {
            let value = json!({
                "z": { "$oid": "65f1c0de65f1c0de65f1c0de" },
                "a": { "$date": { "$numberLong": "-9000000000000000000" } },
                "r": { "$regularExpression": { "pattern": "^a", "options": "im" } },
                "t": { "$timestamp": { "t": 5, "i": 1 } },
                "c": { "$code": "x + 1", "$scope": { "x": { "$numberInt": "1" } } },
                "k": { "$code": "y" },
                "s": { "$symbol": "sym" },
                "n": { "$minKey": 1 },
                "x": { "$maxKey": 1 },
                "u": { "$binary": { "base64": "AAAAAAAAAAAAAAAAAAAAAA==", "subType": "04" } },
                "e": { "$numberDecimal": "1.50" },
                "q": [null, true, "text", { "$numberDouble": "-0.0" }, { "$numberDouble": "NaN" }],
            });
            assert_eq!(round_trip(&value), value);
        }

        #[test]
        fn read_plain_numbers_and_legacy_forms_as_js_bson_does() {
            assert_eq!(round_trip(&json!(5)), json!({ "$numberInt": "5" }));
            assert_eq!(round_trip(&json!(5.0)), json!({ "$numberInt": "5" }));
            assert_eq!(round_trip(&json!(9_007_199_254_740_993_i64)), json!({ "$numberLong": "9007199254740993" }));
            assert_eq!(round_trip(&json!(2.5)), json!({ "$numberDouble": "2.5" }));
            assert_eq!(round_trip(&json!({ "$undefined": true })), Json::Null);
            assert_eq!(
                round_trip(&json!({ "$date": "2024-03-15T10:30:00Z" })),
                json!({ "$date": { "$numberLong": "1710498600000" } })
            );
            assert_eq!(
                round_trip(&json!({ "$regex": "a", "$options": "mi" })),
                json!({ "$regularExpression": { "pattern": "a", "options": "im" } })
            );
            assert_eq!(
                round_trip(&json!({ "$uuid": "00112233-4455-6677-8899-aabbccddeeff" })),
                json!({ "$binary": { "base64": "ABEiM0RVZneImaq7zN3u/w==", "subType": "04" } })
            );
            assert_eq!(round_trip(&json!({ "$set": { "a": 1 } })), json!({ "$set": { "a": { "$numberInt": "1" } } }));
            assert!(from_extended(&json!({ "$oid": "nope" })).is_err());
        }

        #[test]
        fn write_doubles_as_javascript_writes_numbers() {
            let cases = [
                (1.0, "1.0"),
                (-2.0, "-2.0"),
                (0.1, "0.1"),
                (1e20, "100000000000000000000.0"),
                (1e21, "1e+21"),
                (1.5e300, "1.5e+300"),
                (1e-7, "1e-7"),
                (0.000_001, "0.000001"),
                (123.456, "123.456"),
                (f64::INFINITY, "Infinity"),
                (f64::NEG_INFINITY, "-Infinity"),
            ];
            for (number, text) in cases {
                assert_eq!(double_text(number), text, "{number}");
            }
        }

        #[test]
        fn read_a_document_from_its_bytes_with_an_undefined_and_a_far_date() {
            let mut document = Document::new();
            document.insert("u", Bson::Undefined);
            document.insert("far", Bson::DateTime(DateTime::from_millis(9_000_000_000_000_000_000)));
            let bytes = document.to_vec().unwrap_or_default();
            assert_eq!(
                document_of_bytes(&bytes).unwrap_or(Json::Null),
                json!({ "u": { "$undefined": true }, "far": { "$date": { "$numberLong": "9000000000000000000" } } })
            );
            assert_eq!(bson_bytes(&json!({ "a": { "$numberInt": "1" } })).unwrap_or_default().len(), 12);
            assert!(new_object_id().get("$oid").and_then(Json::as_str).is_some_and(|hex| hex.len() == 24));
        }

        #[test]
        fn of_a_command_reply_are_promoted_as_the_typescript_driver_promoted_them() {
            let reply = bson::doc! {
                "ok": 1.0,
                "ratio": 0.5,
                "size": 4_096_i64,
                "huge": 9_007_199_254_740_993_i64,
                "big": 5_000_000_000_i64,
                "nested": [{ "n": 2.0 }],
                "price": Bson::Decimal128("1.50".parse().unwrap_or(bson::Decimal128::from_bytes([0; 16]))),
            };
            assert_eq!(
                to_canonical(&Bson::Document(promoted_document(reply))),
                json!({
                    "ok": { "$numberInt": "1" },
                    "ratio": { "$numberDouble": "0.5" },
                    "size": { "$numberInt": "4096" },
                    "huge": { "$numberLong": "9007199254740993" },
                    "big": { "$numberLong": "5000000000" },
                    "nested": [{ "n": { "$numberInt": "2" } }],
                    "price": { "$numberDecimal": "1.50" },
                })
            );
        }
    }
}
