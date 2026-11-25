//! Ported from `src/features/query/parse.ts`
//! Feature: query.parse
//!
//! Turns the text the user types (a filter, a sort, a value in a cell, a document to insert) into one value with the
//! BSON type of each part kept, as canonical Extended JSON. The text is read, never evaluated: nothing typed can run
//! code (R9.1).

use crate::query::mongosh::reader::read_value;
use crate::query::mongosh::scanner::{Cursor, SyntaxProblem, peek, skip_space, unexpected_here};
use crate::query::text as words;
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};

/// Where a text cannot be read, and why: the line and the column count from 1.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ParseError {
    /// Why.
    pub message: String,
    /// The line, from 1.
    pub line: usize,
    /// The column, from 1, in UTF-16 code units.
    pub column: usize,
    /// The offset of the first character that cannot be read, from 0, in UTF-16 code units.
    pub offset: usize,
}

/// A value read from a text, or why it cannot be.
pub type Parsed = Result<Json, ParseError>;

/// A [`Parsed`] as the TypeScript writes it: `{ ok: true, value }` or `{ ok: false, error }`.
#[must_use]
pub fn parsed_json(parsed: &Parsed) -> Json {
    let mut object = JsonObject::new();
    match parsed {
        Ok(value) => {
            object.insert("ok".to_owned(), Json::Bool(true));
            object.insert("value".to_owned(), value.clone());
        }
        Err(error) => {
            object.insert("ok".to_owned(), Json::Bool(false));
            object.insert("error".to_owned(), datardo_shared::json::to_json(error));
        }
    }
    Json::Object(object)
}

/// The line and the column, from 1, of an offset of a text, in UTF-16 code units as JavaScript counts them.
#[must_use]
pub fn line_and_column(source: &str, offset: usize) -> (usize, usize) {
    let mut line = 1;
    let mut column = 1;
    for unit in source.encode_utf16().take(offset) {
        if unit == u16::from(b'\n') {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

fn failed(source: &str, message: String, offset: usize) -> Parsed {
    let (line, column) = line_and_column(source, offset);
    Err(ParseError { message, line, column, offset })
}

/// Feature: query.parse
///
/// The value of a text in mongosh syntax, read with the current time (`ISODate()`, `new Date()`) and a maker of new ids
/// (`ObjectId()`). An empty text is not a value: the caller decides what an empty field means.
///
/// # Errors
/// The text cannot be read: where, and why.
pub fn parsed_value(source: &str, now: f64, new_id: &dyn Fn() -> String) -> Parsed {
    let mut cursor = Cursor::new(source, now, new_id);
    match read_whole(&mut cursor) {
        Ok(Ok(value)) => Ok(value),
        Ok(Err((message, offset))) | Err(SyntaxProblem { message, offset }) => failed(source, message, offset),
    }
}

/// The value of the whole text; a text that is empty or goes on after the value is a message at an offset.
fn read_whole(cursor: &mut Cursor<'_>) -> Result<Result<Json, (String, usize)>, SyntaxProblem> {
    skip_space(cursor)?;
    if peek(cursor, 0).is_none() {
        return Ok(Err((words::parse::EMPTY.to_owned(), cursor.at)));
    }
    let value = read_value(cursor)?;
    skip_space(cursor)?;
    if peek(cursor, 0).is_some() {
        return Ok(Err((unexpected_here(cursor), cursor.at)));
    }
    Ok(Ok(value))
}

/// The id `ObjectId()` makes where no maker is given: the id of the time given, with the other bytes zero, as
/// `ObjectId.createFromTime` makes it. `{ _id: { $gte: ObjectId() } }` then means "made from now on".
#[must_use]
pub fn id_of_time(now: f64) -> String {
    let seconds = hex_text((now / 1000.0).floor());
    let padded = format!("{seconds:0>8}");
    let units: Vec<char> = padded.chars().collect();
    let last: String = units.get(units.len().saturating_sub(8)..).unwrap_or_default().iter().collect();
    format!("{last:0<24}")
}

/// A number as `toString(16)` writes it, for a whole number: its hexadecimal digits, `-` before when negative.
fn hex_text(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let magnitude = value.abs();
    if magnitude < 1.7e38 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        return format!("{sign}{:x}", magnitude as u128);
    }
    // A double is its 53 bits of mantissa times a power of two: the digits are exact.
    let bits = magnitude.to_bits();
    let exponent = i64::try_from((bits >> 52) & 0x7FF).unwrap_or(0) - 1075;
    let mantissa = (bits & ((1 << 52) - 1)) | (1 << 52);
    let shift = u32::try_from(exponent.rem_euclid(4)).unwrap_or(0);
    let zeros = usize::try_from(exponent.div_euclid(4)).unwrap_or(0);
    format!("{sign}{:x}{}", u128::from(mantissa) << shift, "0".repeat(zeros))
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;
    use crate::query::format::{Layout, formatted_value};
    use crate::query::mongosh::ejson::js_date_parse;
    use crate::query::testing::{canonical_date, every_type, int32_value as int, int64_value as long};
    use serde_json::json;

    const NEW_ID: &str = "65f1c0de65f1c0de65f1c0de";

    fn now() -> f64 {
        js_date_parse("2026-11-18T09:00:00.000Z")
    }

    fn value(text: &str) -> Json {
        match parsed_value(text, now(), &|| NEW_ID.to_owned()) {
            Ok(value) => value,
            Err(error) => panic!("{text}: {} at {}", error.message, error.column),
        }
    }

    fn refused(text: &str) -> ParseError {
        match parsed_value(text, now(), &|| NEW_ID.to_owned()) {
            Ok(value) => panic!("{text} was read as {value}"),
            Err(error) => error,
        }
    }

    fn double(n: f64) -> Json {
        Json::Object(crate::query::mongosh::ejson::double(n))
    }

    fn regex(pattern: &str, options: &str) -> Json {
        json!({ "$regularExpression": { "pattern": pattern, "options": options } })
    }

    mod query_parse {
        use super::*;

        #[test]
        fn reads_the_worked_examples_of_its_card() {
            assert_eq!(value("{ status: \"paid\" }"), json!({ "status": "paid" }));
            assert_eq!(value("{ 'address.city': 'Milano', } // north"), json!({ "address.city": "Milano" }));
            assert_eq!(value("{ n: 5 }"), json!({ "n": int(5) }));
            for text in ["{ n: 5.0 }", "{ n: 5.5 }", "{ n: 1e3 }"] {
                let read = value(text);
                let keys: Vec<&String> = read.as_object().map(|object| object.keys().collect()).unwrap_or_default();
                assert_eq!(keys, vec!["n"]);
                assert!(read["n"].get("$numberDouble").is_some());
            }
            assert_eq!(value("{ n: 3000000000 }"), json!({ "n": long("3000000000") }));
            assert_eq!(value("{ n: 0x1F }"), json!({ "n": int(31) }));
            assert_eq!(
                value("{ a: Int32(5), b: Long(\"5\"), c: Double(5), d: Decimal128(\"5\") }"),
                json!({ "a": int(5), "b": long("5"), "c": double(5.0), "d": { "$numberDecimal": "5" } })
            );
            assert_eq!(value("{ by: DBRef(\"users\", 7) }"), json!({ "by": { "$ref": "users", "$id": int(7) } }));
            assert_eq!(value("{ a: undefined }"), json!({ "a": { "$undefined": true } }));
            assert_eq!(value("{ h: HexData(0, \"68656c6c6f\") }"), value("{ h: BinData(0, \"aGVsbG8=\") }"));
            assert_eq!(
                value("{ createdAt: { $gte: ISODate(\"2024-01-01\") } }"),
                json!({ "createdAt": { "$gte": canonical_date("2024-01-01T00:00:00.000Z") } })
            );
            assert_eq!(value("{ name: /^mario/i }"), json!({ "name": regex("^mario", "i") }));
            assert_eq!(value("{ name: /a/gi }"), json!({ "name": regex("a", "i") }));
            assert_eq!(value("{ tags: [/a/, /b/m] }"), json!({ "tags": [regex("a", ""), regex("b", "m")] }));
            assert_eq!(value("{ note: \"ObjectId(\\\"x\\\")\" }"), json!({ "note": "ObjectId(\"x\")" }));
            assert_eq!(
                value("{ \"_id\": { \"$oid\": \"65f1c0de65f1c0de65f1c0de\" } }"),
                value("{ _id: ObjectId(\"65f1c0de65f1c0de65f1c0de\") }")
            );
            assert_eq!(value("42"), int(42));
            assert_eq!(value("[1, 2]"), json!([int(1), int(2)]));
        }

        #[test]
        fn refuses_the_texts_of_its_card_pointing_at_the_first_character_that_cannot_be_read() {
            let refused_texts = [
                "{ a: ObjectId(\"123\") }",
                "{ a: MD5(\"abc\") }",
                "{ a: Double(\"x\") }",
                "{ a: Binary(\"x\") }",
                "{ n: 1 + 1 }",
                "{ r: 10 / 2 }",
                "{ a: b }",
                "{ d: Date.now() }",
                "{ a: 1",
                "db.orders.find({})",
            ];
            for text in refused_texts {
                assert_eq!(refused(text).line, 1, "{text}");
            }
            assert_eq!(refused("{ a: b }").column, 6);
            assert_eq!(refused("{ n: 1 + 1 }").column, 8);
            assert_eq!(refused("{ r: 10 / 2 }").column, 9);
            assert_eq!(refused("db.orders.find({})").column, 1);
            assert_eq!(refused("{ a: ObjectId(\"123\") }").column, 15);
            assert_eq!(refused("{ a: 1").column, 7);
            let error = refused("{\n  a: 1,\n  b: c\n}");
            assert_eq!((error.line, error.column), (3, 6));
        }

        #[test]
        fn reads_isodate_as_the_time_given_the_same_each_time() {
            assert_eq!(value("{ at: ISODate() }"), json!({ "at": canonical_date("2026-11-18T09:00:00.000Z") }));
            assert_eq!(value("{ at: ISODate() }"), value("{ at: new Date() }"));
        }

        #[test]
        fn keeps_every_digit_of_a_numberlong_and_the_trailing_zero_of_a_numberdecimal() {
            assert_eq!(value("NumberLong(\"9007199254740993\")"), json!({ "$numberLong": "9007199254740993" }));
            assert_eq!(value("NumberLong(9007199254740993)"), json!({ "$numberLong": "9007199254740993" }));
            assert_eq!(value("NumberDecimal(\"12.50\")"), json!({ "$numberDecimal": "12.50" }));
        }

        #[test]
        fn reads_a_uuid_with_or_without_dashes_in_any_case() {
            assert_eq!(
                value("UUID(\"0F8FAD5BD9CB469FA16570867728950E\")"),
                value("UUID(\"0f8fad5b-d9cb-469f-a165-70867728950e\")")
            );
            assert_eq!(value("UUID(\"0f8fad5b-d9cb-469f-a165-70867728950e\")"), every_type()["uuid"]);
        }

        #[test]
        fn refuses_a_date_javascript_cannot_read_in_the_words_of_its_card() {
            assert_eq!(refused("ISODate(\"tomorrow\")").message, "Invalid date: \"tomorrow\"");
        }

        #[test]
        fn skips_comments_of_both_kinds() {
            assert_eq!(value("{ a: 1 /* note */, // why\nb: 2 }"), json!({ "a": int(1), "b": int(2) }));
        }

        #[test]
        fn draws_no_id_itself_objectid_is_the_id_of_the_maker_given() {
            assert_eq!(value("{ _id: ObjectId() }"), json!({ "_id": { "$oid": "65f1c0de65f1c0de65f1c0de" } }));
            assert_eq!(value("new ObjectId()"), json!({ "$oid": "65f1c0de65f1c0de65f1c0de" }));
            assert_eq!(id_of_time(now()), "6afd69100000000000000000");
        }

        #[test]
        fn runs_no_code_calls_and_functions_are_refused_code_is_text() {
            assert_eq!(refused("{ a: process.exit() }").column, 6);
            assert_eq!(refused("{ a: (() => 1)() }").column, 6);
            assert_eq!(value("Code(\"process.exit()\")"), json!({ "$code": "process.exit()" }));
            assert_eq!(refused("{ a: `x` }").column, 6);
            assert_eq!(refused("{ a: new Function(\"x\") }").column, 10);
        }

        #[test]
        fn reads_back_what_query_format_writes_with_the_same_type_for_every_bson_type() {
            let every = every_type();
            for (name, each) in every.as_object().into_iter().flatten() {
                for layout in [Layout::OneLine, Layout::Filter, Layout::Pretty, Layout::Indented] {
                    assert_eq!(&value(&formatted_value(each, layout, None)), each, "{name} in {layout:?}");
                }
            }
            let numbers: std::collections::HashSet<String> =
                ["5", "Double(5)", "NumberLong(5)", "NumberDecimal(\"5\")"].map(|text| value(text).to_string()).into();
            assert_eq!(numbers.len(), 4);
        }

        #[test]
        fn reads_extended_json_its_relaxed_forms_made_canonical() {
            let extended = [
                "{ \"$date\": \"2024-03-15T10:30:00.000Z\" }",
                "{ \"$date\": { \"$numberLong\": \"1710498600000\" } }",
                "{ \"$numberInt\": \"5\" }",
                "{ \"$numberLong\": \"5\" }",
                "{ \"$numberDouble\": \"5.0\" }",
                "{ \"$numberDecimal\": \"1.5\" }",
                "{ \"$code\": \"x\" }",
                "{ \"$symbol\": \"x\" }",
                "{ \"$undefined\": true }",
                "{ \"$binary\": { \"base64\": \"aGVsbG8=\", \"subType\": \"00\" } }",
                "{ \"$regularExpression\": { \"pattern\": \"a\", \"options\": \"i\" } }",
                "{ \"$timestamp\": { \"t\": 1, \"i\": 2 } }",
                "{ \"$minKey\": 1 }",
                "{ \"$maxKey\": 1 }",
            ];
            for text in extended {
                let read = value(text);
                assert_eq!(value(&formatted_value(&read, Layout::OneLine, None)), read, "{text}");
            }
            assert_eq!(
                value("{ \"$date\": \"2024-03-15T10:30:00.000Z\" }"),
                value("{ \"$date\": { \"$numberLong\": \"1710498600000\" } }")
            );
            assert_eq!(value("{ \"$uuid\": \"0f8fad5b-d9cb-469f-a165-70867728950e\" }"), every_type()["uuid"]);
            assert_eq!(
                value("{ \"$timestamp\": { \"t\": 1, \"i\": 2 } }"),
                json!({ "$timestamp": { "t": 1, "i": 2 } })
            );
        }

        #[test]
        fn reads_the_numbers_and_the_freedoms_of_json5() {
            assert_eq!(value(".5"), double(0.5));
            assert_eq!(value("5."), double(5.0));
            assert_eq!(value("+1"), int(1));
            assert_eq!(value("-Infinity"), double(f64::NEG_INFINITY));
            assert_eq!(value("NaN"), double(f64::NAN));
            assert_eq!(value("2147483648"), long("2147483648"));
            assert_eq!(value("-2147483648"), int(-2_147_483_648));
            assert_eq!(value("99999999999999999999"), double(1e20));
            assert_eq!(value("{ a: 'it\\'s', b: \"\\u00e9\\x41\" }"), json!({ "a": "it's", "b": "éA" }));
            assert_eq!(value("[1, 2,]"), json!([int(1), int(2)]));
            assert_eq!(value("new Date(1710498600000)"), json!({ "$date": { "$numberLong": "1710498600000" } }));
            assert_eq!(value("new Date(\"2024-03-15T10:30:00+01:00\")"), canonical_date("2024-03-15T09:30:00.000Z"));
            assert_eq!(value("Timestamp(1700000000, 1)"), every_type()["timestamp"]);
            assert_eq!(value("DBRef(\"users\", 7, \"shop\")"), every_type()["dbRefWithDatabase"]);
            assert_eq!(value("MD5(\"5d41402abc4b2a76b9719d911017c592\")")["$binary"]["subType"], json!("05"));
        }

        #[test]
        fn keeps_a_key_named_proto_as_a_field() {
            let read = value("{ \"__proto__\": 1 }");
            let keys: Vec<&String> = read.as_object().map(|object| object.keys().collect()).unwrap_or_default();
            assert_eq!(keys, vec!["__proto__"]);
        }

        #[test]
        fn refuses_an_empty_text_which_is_not_a_value() {
            assert!(parsed_value("  // nothing\n", now(), &|| NEW_ID.to_owned()).is_err());
        }
    }

    mod recorded {
        use super::*;
        use crate::query::testing::recorded;

        #[test]
        fn reads_every_recorded_text_as_the_typescript_did() {
            let cases = recorded()["parsed"].as_array().cloned().unwrap_or_default();
            assert!(cases.len() > 100);
            for case in cases {
                let text = case["text"].as_str().unwrap_or_default();
                let parsed = parsed_value(text, now(), &|| NEW_ID.to_owned());
                if case["parsed"].get("value").is_none() && case["parsed"]["ok"] == json!(true) {
                    assert!(parsed.is_ok(), "{text:?}");
                } else {
                    assert_eq!(parsed_json(&parsed), case["parsed"], "{text:?}");
                }
            }
        }

        #[test]
        fn writes_a_lone_half_of_a_surrogate_pair_as_the_replacement_character() {
            // JavaScript keeps the half alone; a Rust text cannot hold it.
            assert_eq!(value("\"\\uD83D\""), json!("\u{FFFD}"));
            assert_eq!(value("\"\\uD83D\\uDE00\""), json!("😀"));
            assert_eq!(refused("😀").message, "Unexpected \"\\ud83d\".");
        }
    }
}
