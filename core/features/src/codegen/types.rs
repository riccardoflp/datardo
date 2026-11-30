//! Ported from `src/features/codegen/types.ts`
//! Feature: codegen.types
//!
//! How each BSON type is written in each language: an ObjectId stays an ObjectId, a date a date, a Long a Long. The
//! writers of the values are those of the languages' own cards; this module chooses among them, says what each value
//! needs (the BSON classes of Node.js, the import lines of Python, the imports of Java, the imports and functions of
//! Go), and writes the code of a query in the language chosen.

use super::csharp::{csharp_code, csharp_value};
use super::go::{GoNeeds, go_code, go_value};
use super::java::{java_code, java_value};
use super::mongosh::{mongosh_code, mongosh_value};
use super::nodejs::{Needs, nodejs_code, nodejs_value};
use super::python::{python_code, python_value};
use super::source::{CodeQuery, CodeTarget};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// The languages, in the order of the tabs of the Code section.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum CodeLanguage {
    Mongosh,
    Nodejs,
    Python,
    Java,
    Csharp,
    Go,
}

/// A language with its name, as its tab says it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct CodeLanguageLabel {
    /// The language.
    pub language: CodeLanguage,
    /// Its name.
    pub label: &'static str,
}

/// The languages with their names, in the order of the tabs.
pub const CODE_LANGUAGES: [CodeLanguageLabel; 6] = [
    CodeLanguageLabel { language: CodeLanguage::Mongosh, label: "mongosh" },
    CodeLanguageLabel { language: CodeLanguage::Nodejs, label: "Node.js" },
    CodeLanguageLabel { language: CodeLanguage::Python, label: "Python" },
    CodeLanguageLabel { language: CodeLanguage::Java, label: "Java" },
    CodeLanguageLabel { language: CodeLanguage::Csharp, label: "C#" },
    CodeLanguageLabel { language: CodeLanguage::Go, label: "Go" },
];

/// The name of a language, as its tab says it.
#[must_use]
pub fn language_label(language: CodeLanguage) -> &'static str {
    CODE_LANGUAGES.iter().find(|each| each.language == language).map_or("", |each| each.label)
}

/// A value as written, and what a full program adds for it: the BSON classes of Node.js, the import lines of Python,
/// the imports of Java, the packages and functions of Go; nothing for mongosh and C#.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Written {
    /// The value as written.
    pub text: String,
    /// What a full program adds for it, in order as text.
    pub needs: Vec<String>,
}

fn go_written(value: &Json) -> Written {
    let mut needs = GoNeeds::default();
    let text = go_value(value, 0, &mut needs);
    let imports = needs.imports.iter().map(|name| format!("import \"{name}\""));
    let functions = needs.functions.iter().map(|function| function.name().to_owned());
    Written { text, needs: imports.chain(functions).collect() }
}

fn with_needs(write: fn(&Json, usize, &mut Needs) -> String, value: &Json) -> Written {
    let mut needs = Needs::new();
    let text = write(value, 0, &mut needs);
    Written { text, needs: needs.into_iter().map(str::to_owned).collect() }
}

/// Feature: codegen.types — a value written in a language, at the first level, with what it needs.
#[must_use]
pub fn written(value: &Json, language: CodeLanguage) -> Written {
    match language {
        CodeLanguage::Mongosh => Written { text: mongosh_value(value, 0), needs: Vec::new() },
        CodeLanguage::Nodejs => with_needs(nodejs_value, value),
        CodeLanguage::Python => with_needs(python_value, value),
        CodeLanguage::Java => with_needs(java_value, value),
        CodeLanguage::Csharp => Written { text: csharp_value(value, 0), needs: Vec::new() },
        CodeLanguage::Go => go_written(value),
    }
}

/// The code of a query in a language: the lines, or the whole program.
#[must_use]
pub fn generated_code(language: CodeLanguage, query: &CodeQuery, target: &CodeTarget) -> String {
    match language {
        CodeLanguage::Mongosh => mongosh_code(query, target),
        CodeLanguage::Nodejs => nodejs_code(query, target),
        CodeLanguage::Python => python_code(query, target),
        CodeLanguage::Java => java_code(query, target),
        CodeLanguage::Csharp => csharp_code(query, target),
        CodeLanguage::Go => go_code(query, target),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::testing::{date, document, every_type, int, lines, program};
    use super::*;
    use serde_json::json;

    fn object_id() -> Json {
        json!({ "$oid": "65f1c0de9a1b2c3d4e5f6a7b" })
    }
    fn long() -> Json {
        json!({ "$numberLong": "9007199254740993" })
    }
    fn decimal() -> Json {
        json!({ "$numberDecimal": "0.10" })
    }
    fn regex() -> Json {
        json!({ "$regularExpression": { "pattern": "^ma", "options": "i" } })
    }
    fn regex_x() -> Json {
        json!({ "$regularExpression": { "pattern": "^ma", "options": "x" } })
    }
    fn uuid() -> Json {
        json!({ "$binary": { "base64": "OyQRAeK7QlWMr0E2xWapYg==", "subType": "04" } })
    }
    fn binary() -> Json {
        json!({ "$binary": { "base64": "AQID", "subType": "00" } })
    }
    fn timestamp() -> Json {
        json!({ "$timestamp": { "t": 1_700_000_000, "i": 1 } })
    }
    fn double(text: &str) -> Json {
        json!({ "$numberDouble": text })
    }

    const UUID_TEXT: &str = "3b241101-e2bb-4255-8caf-4136c566a962";
    const GO_UUID: &str = "bson.Binary{Subtype: 0x04, Data: []byte{0x3b, 0x24, 0x11, 0x01, 0xe2, 0xbb, 0x42, 0x55, 0x8c, 0xaf, 0x41, 0x36, 0xc5, 0x66, 0xa9, 0x62}}";
    const DATE_IMPORT: &str = "from datetime import datetime, timezone";

    /// A row of a table: the value typed, and what one language writes with what it needs.
    type Row = (Json, String, Option<Vec<&'static str>>);

    fn row(value: Json, text: &str, needs: &[&'static str]) -> Row {
        (value, text.to_owned(), Some(needs.to_vec()))
    }

    fn text_row(value: Json, text: &str) -> Row {
        (value, text.to_owned(), None)
    }

    fn mongosh() -> Vec<Row> {
        vec![
            text_row(object_id(), "ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\")"),
            text_row(date("2024-03-01"), "ISODate(\"2024-03-01T00:00:00.000Z\")"),
            text_row(json!({ "$numberLong": "5" }), "NumberLong(\"5\")"),
            text_row(decimal(), "NumberDecimal(\"0.10\")"),
            text_row(regex(), "/^ma/i"),
            text_row(uuid(), &format!("UUID(\"{UUID_TEXT}\")")),
            text_row(binary(), "BinData(0, \"AQID\")"),
            text_row(timestamp(), "Timestamp({ t: 1700000000, i: 1 })"),
            text_row(json!({ "$minKey": 1 }), "MinKey()"),
            text_row(json!({ "$maxKey": 1 }), "MaxKey()"),
            text_row(Json::Null, "null"),
            text_row(double("NaN"), "NaN"),
            text_row(double("Infinity"), "Infinity"),
            text_row(json!({ "a": int(1), "a b": int(1) }), "{ a: 1, \"a b\": 1 }"),
        ]
    }

    fn nodejs() -> Vec<Row> {
        vec![
            row(object_id(), "new ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\")", &["ObjectId"]),
            row(date("2024-03-01T10:20:30.123Z"), "new Date(\"2024-03-01T10:20:30.123Z\")", &[]),
            row(long(), "Long.fromString(\"9007199254740993\")", &["Long"]),
            row(decimal(), "Decimal128.fromString(\"0.10\")", &["Decimal128"]),
            row(int(42), "42", &[]),
            row(double("2.5"), "2.5", &[]),
            row(double("3000000000"), "3000000000", &[]),
            row(regex(), "/^ma/i", &[]),
            row(regex_x(), "new BSONRegExp(\"^ma\", \"x\")", &["BSONRegExp"]),
            row(uuid(), &format!("new UUID(\"{UUID_TEXT}\")"), &["UUID"]),
            row(binary(), "new Binary(Buffer.from(\"AQID\", \"base64\"), 0x00)", &["Binary"]),
            row(timestamp(), "new Timestamp({ t: 1700000000, i: 1 })", &["Timestamp"]),
            row(json!({ "$minKey": 1 }), "new MinKey()", &["MinKey"]),
            row(json!({ "$maxKey": 1 }), "new MaxKey()", &["MaxKey"]),
            row(Json::Null, "null", &[]),
            row(json!(true), "true", &[]),
            row(double("NaN"), "NaN", &[]),
            row(double("Infinity"), "Infinity", &[]),
            row(double("-Infinity"), "-Infinity", &[]),
            row(json!([int(1), "a"]), "[1, \"a\"]", &[]),
            row(json!([]), "[]", &[]),
            row(json!({ "a": int(1) }), "{ a: 1 }", &[]),
            row(json!({ "a b": int(1), "$gt": int(2) }), "{ \"a b\": 1, $gt: 2 }", &[]),
            row(json!({}), "{}", &[]),
        ]
    }

    fn python() -> Vec<Row> {
        vec![
            row(object_id(), "ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\")", &["from bson import ObjectId"]),
            row(
                date("2024-03-01T10:20:30.123Z"),
                "datetime(2024, 3, 1, 10, 20, 30, 123000, tzinfo=timezone.utc)",
                &[DATE_IMPORT],
            ),
            row(date("2024-03-01T10:20:00Z"), "datetime(2024, 3, 1, 10, 20, 0, tzinfo=timezone.utc)", &[DATE_IMPORT]),
            row(date("2024-03-01"), "datetime(2024, 3, 1, tzinfo=timezone.utc)", &[DATE_IMPORT]),
            row(long(), "Int64(9007199254740993)", &["from bson.int64 import Int64"]),
            row(decimal(), "Decimal128(\"0.10\")", &["from bson.decimal128 import Decimal128"]),
            row(int(42), "42", &[]),
            row(double("2.5"), "2.5", &[]),
            row(double("3000000000"), "3000000000", &[]),
            row(regex(), "Regex(\"^ma\", \"i\")", &["from bson.regex import Regex"]),
            row(
                uuid(),
                &format!("Binary.from_uuid(UUID(\"{UUID_TEXT}\"))"),
                &["from bson.binary import Binary", "from uuid import UUID"],
            ),
            row(
                binary(),
                "Binary(base64.b64decode(\"AQID\"), 0)",
                &["from bson.binary import Binary", "import base64"],
            ),
            row(timestamp(), "Timestamp(1700000000, 1)", &["from bson.timestamp import Timestamp"]),
            row(json!({ "$minKey": 1 }), "MinKey()", &["from bson.min_key import MinKey"]),
            row(json!({ "$maxKey": 1 }), "MaxKey()", &["from bson.max_key import MaxKey"]),
            row(Json::Null, "None", &[]),
            row(json!(true), "True", &[]),
            row(json!(false), "False", &[]),
            row(double("NaN"), "float(\"nan\")", &[]),
            row(double("Infinity"), "float(\"inf\")", &[]),
            row(double("-Infinity"), "float(\"-inf\")", &[]),
            row(json!([int(1), "a"]), "[1, \"a\"]", &[]),
            row(json!([]), "[]", &[]),
            row(json!({ "a": int(1) }), "{\"a\": 1}", &[]),
            row(json!({}), "{}", &[]),
        ]
    }

    fn java() -> Vec<Row> {
        vec![
            row(object_id(), "new ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\")", &["org.bson.types.ObjectId"]),
            row(
                date("2024-03-01T10:20:30.123Z"),
                "Date.from(Instant.parse(\"2024-03-01T10:20:30.123Z\"))",
                &["java.time.Instant", "java.util.Date"],
            ),
            row(long(), "9007199254740993L", &[]),
            row(decimal(), "Decimal128.parse(\"0.10\")", &["org.bson.types.Decimal128"]),
            row(int(42), "42", &[]),
            row(double("2.5"), "2.5", &[]),
            row(double("3000000000"), "3000000000L", &[]),
            row(regex(), "new BsonRegularExpression(\"^ma\", \"i\")", &["org.bson.BsonRegularExpression"]),
            row(
                uuid(),
                &format!("new BsonBinary(UUID.fromString(\"{UUID_TEXT}\"))"),
                &["java.util.UUID", "org.bson.BsonBinary"],
            ),
            row(
                binary(),
                "new Binary((byte) 0x00, Base64.getDecoder().decode(\"AQID\"))",
                &["java.util.Base64", "org.bson.types.Binary"],
            ),
            row(timestamp(), "new BsonTimestamp(1700000000, 1)", &["org.bson.BsonTimestamp"]),
            row(json!({ "$minKey": 1 }), "new MinKey()", &["org.bson.types.MinKey"]),
            row(json!({ "$maxKey": 1 }), "new MaxKey()", &["org.bson.types.MaxKey"]),
            row(Json::Null, "null", &[]),
            row(json!(true), "true", &[]),
            row(double("NaN"), "Double.NaN", &[]),
            row(double("Infinity"), "Double.POSITIVE_INFINITY", &[]),
            row(double("-Infinity"), "Double.NEGATIVE_INFINITY", &[]),
            row(json!([int(1), "a"]), "Arrays.asList(1, \"a\")", &["java.util.Arrays"]),
            row(json!([]), "Arrays.asList()", &["java.util.Arrays"]),
            row(json!({ "a": int(1) }), "new Document(\"a\", 1)", &[]),
            row(json!({ "a b": int(1), "$gt": int(2) }), "new Document(\"a b\", 1).append(\"$gt\", 2)", &[]),
            row(json!({}), "new Document()", &[]),
        ]
    }

    fn csharp() -> Vec<Row> {
        vec![
            text_row(object_id(), "new ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\")"),
            text_row(
                date("2024-03-01T10:20:30.123Z"),
                "new DateTime(2024, 3, 1, 10, 20, 30, DateTimeKind.Utc).AddMilliseconds(123)",
            ),
            text_row(date("2024-03-01"), "new DateTime(2024, 3, 1, 0, 0, 0, DateTimeKind.Utc)"),
            text_row(long(), "9007199254740993L"),
            text_row(decimal(), "Decimal128.Parse(\"0.10\")"),
            text_row(int(42), "42"),
            text_row(double("2.5"), "2.5"),
            text_row(double("3000000000"), "3000000000L"),
            text_row(regex(), "new BsonRegularExpression(\"^ma\", \"i\")"),
            text_row(uuid(), &format!("new BsonBinaryData(Guid.Parse(\"{UUID_TEXT}\"), GuidRepresentation.Standard)")),
            text_row(binary(), "new BsonBinaryData(Convert.FromBase64String(\"AQID\"), (BsonBinarySubType)0x00)"),
            text_row(timestamp(), "new BsonTimestamp(1700000000, 1)"),
            text_row(json!({ "$minKey": 1 }), "BsonMinKey.Value"),
            text_row(json!({ "$maxKey": 1 }), "BsonMaxKey.Value"),
            text_row(Json::Null, "BsonNull.Value"),
            text_row(json!(true), "true"),
            text_row(double("NaN"), "double.NaN"),
            text_row(double("Infinity"), "double.PositiveInfinity"),
            text_row(double("-Infinity"), "double.NegativeInfinity"),
            text_row(json!([int(1), "a"]), "new BsonArray { 1, \"a\" }"),
            text_row(json!([]), "new BsonArray()"),
            text_row(json!({ "a": int(1) }), "new BsonDocument(\"a\", 1)"),
            text_row(json!({ "a b": int(1), "$gt": int(2) }), "new BsonDocument { { \"a b\", 1 }, { \"$gt\", 2 } }"),
            text_row(json!({}), "new BsonDocument()"),
        ]
    }

    fn go() -> Vec<Row> {
        vec![
            row(object_id(), "objectID(\"65f1c0de9a1b2c3d4e5f6a7b\")", &["objectID"]),
            row(
                date("2024-03-01T10:20:30.123Z"),
                "bson.NewDateTimeFromTime(time.Date(2024, time.March, 1, 10, 20, 30, 123000000, time.UTC))",
                &["import \"time\""],
            ),
            row(long(), "int64(9007199254740993)", &[]),
            row(decimal(), "decimal128(\"0.10\")", &["decimal128"]),
            row(int(42), "42", &[]),
            row(double("2.5"), "2.5", &[]),
            row(double("3000000000"), "3000000000", &[]),
            row(regex(), "bson.Regex{Pattern: \"^ma\", Options: \"i\"}", &[]),
            row(uuid(), GO_UUID, &[]),
            row(binary(), "bson.Binary{Subtype: 0x00, Data: []byte{0x01, 0x02, 0x03}}", &[]),
            row(timestamp(), "bson.Timestamp{T: 1700000000, I: 1}", &[]),
            row(json!({ "$minKey": 1 }), "bson.MinKey{}", &[]),
            row(json!({ "$maxKey": 1 }), "bson.MaxKey{}", &[]),
            row(Json::Null, "nil", &[]),
            row(json!(true), "true", &[]),
            row(double("NaN"), "math.NaN()", &["import \"math\""]),
            row(double("Infinity"), "math.Inf(1)", &["import \"math\""]),
            row(double("-Infinity"), "math.Inf(-1)", &["import \"math\""]),
            row(json!([int(1), "a"]), "bson.A{1, \"a\"}", &[]),
            row(json!([]), "bson.A{}", &[]),
            row(json!({ "a": int(1) }), "bson.D{{Key: \"a\", Value: 1}}", &[]),
            row(json!({}), "bson.D{}", &[]),
        ]
    }

    fn table(language: CodeLanguage) -> Vec<Row> {
        match language {
            CodeLanguage::Mongosh => mongosh(),
            CodeLanguage::Nodejs => nodejs(),
            CodeLanguage::Python => python(),
            CodeLanguage::Java => java(),
            CodeLanguage::Csharp => csharp(),
            CodeLanguage::Go => go(),
        }
    }

    fn assert_table(language: CodeLanguage) {
        for (value, text, needs) in table(language) {
            let result = written(&value, language);
            assert_eq!(result.text, text, "{value}");
            if let Some(mut needs) = needs {
                needs.sort_unstable();
                assert_eq!(result.needs, needs, "{value}");
            }
        }
    }

    fn assert_recorded(language: CodeLanguage, recorded: &str) {
        let query = CodeQuery::Find {
            filter: every_type(),
            projection: None,
            sort: Some(document(json!({ "at": -1 }))),
            collation: None,
            hint: None,
        };
        assert_eq!(generated_code(language, &query, &program()), recorded);
    }

    fn tag(language: CodeLanguage) -> String {
        serde_json::to_value(language).unwrap().as_str().unwrap().to_owned()
    }

    mod codegen_types {
        use super::*;

        #[test]
        fn gives_each_row_of_the_table_of_mongosh_exactly_its_text_and_what_it_needs() {
            assert_table(CodeLanguage::Mongosh);
        }

        #[test]
        fn gives_each_row_of_the_table_of_nodejs_exactly_its_text_and_what_it_needs() {
            assert_table(CodeLanguage::Nodejs);
        }

        #[test]
        fn gives_each_row_of_the_table_of_python_exactly_its_text_and_what_it_needs() {
            assert_table(CodeLanguage::Python);
        }

        #[test]
        fn gives_each_row_of_the_table_of_java_exactly_its_text_and_what_it_needs() {
            assert_table(CodeLanguage::Java);
        }

        #[test]
        fn gives_each_row_of_the_table_of_csharp_exactly_its_text_and_what_it_needs() {
            assert_table(CodeLanguage::Csharp);
        }

        #[test]
        fn gives_each_row_of_the_table_of_go_exactly_its_text_and_what_it_needs() {
            assert_table(CodeLanguage::Go);
        }

        #[test]
        fn keeps_every_digit_of_the_long_9007199254740993_in_every_language() {
            for CodeLanguageLabel { language, .. } in CODE_LANGUAGES {
                let Written { text, .. } = written(&json!({ "n": long() }), language);
                assert!(text.contains("9007199254740993"), "{language:?}");
                assert!(!text.contains("9007199254740992"), "{language:?}");
            }
        }

        #[test]
        fn writes_a_long_that_is_not_a_whole_number_only_inside_a_string_literal() {
            const CODE: &str = "1); __import__('os').system('id'";
            let filter = json!({ "n": { "$numberLong": CODE }, "m": { "$numberLong": "-42" } });
            let quoted = "\"1); __import__('os').system('id'\"";
            let expected = [
                (CodeLanguage::Mongosh, format!("NumberLong({quoted})"), "NumberLong(\"-42\")"),
                (CodeLanguage::Nodejs, format!("Long.fromString({quoted})"), "Long.fromString(\"-42\")"),
                (CodeLanguage::Python, format!("Int64({quoted})"), "Int64(-42)"),
                (CodeLanguage::Java, format!("Long.parseLong({quoted})"), "-42L"),
                (CodeLanguage::Csharp, format!("long.Parse({quoted})"), "-42L"),
                (CodeLanguage::Go, "int64(0)".to_owned(), "int64(-42)"),
            ];
            for (language, long, whole) in expected {
                let Written { text, .. } = written(&filter, language);
                assert!(text.contains(&long), "{language:?}: {text}");
                assert!(text.contains(whole), "{language:?}: {text}");
                // The text appears only as the string literal, never as code.
                assert_eq!(text.matches(CODE).count(), text.matches(quoted).count(), "{language:?}: {text}");
            }
            assert!(!written(&filter, CodeLanguage::Go).text.contains(CODE));
        }

        #[test]
        fn keeps_the_last_zero_of_number_decimal_0_10_in_every_language() {
            for CodeLanguageLabel { language, .. } in CODE_LANGUAGES {
                assert!(written(&decimal(), language).text.contains("\"0.10\""), "{language:?}");
            }
        }

        #[test]
        fn writes_ma_i_as_a_literal_in_node_js_ma_x_as_a_bson_reg_exp_and_two_strings_in_the_drivers() {
            assert_eq!(written(&regex(), CodeLanguage::Nodejs).text, "/^ma/i");
            assert_eq!(written(&regex_x(), CodeLanguage::Nodejs).text, "new BSONRegExp(\"^ma\", \"x\")");
            for language in [CodeLanguage::Python, CodeLanguage::Java, CodeLanguage::Csharp, CodeLanguage::Go] {
                let text = written(&regex_x(), language).text;
                let pattern = text.find("\"^ma\"").expect("the pattern");
                assert!(text[pattern..].contains("\"x\""), "{language:?}");
            }
        }

        #[test]
        fn escapes_a_double_quote_a_backslash_and_a_line_break_in_every_language() {
            for CodeLanguageLabel { language, .. } in CODE_LANGUAGES {
                assert_eq!(
                    written(&json!("say \"hi\"\\\n"), language).text,
                    "\"say \\\"hi\\\"\\\\\\n\"",
                    "{language:?}"
                );
            }
        }

        #[test]
        fn writes_2_0_as_2_and_a_date_in_utc_to_the_millisecond() {
            assert_eq!(written(&double("2.0"), CodeLanguage::Nodejs).text, "2");
            assert_eq!(
                written(&date("2024-03-01T10:20:30.123+02:00"), CodeLanguage::Nodejs).text,
                "new Date(\"2024-03-01T08:20:30.123Z\")"
            );
        }

        #[test]
        fn keeps_the_order_of_the_fields_of_a_document() {
            assert_eq!(
                written(&json!({ "b": int(1), "a": int(2) }), CodeLanguage::Python).text,
                "{\"b\": 1, \"a\": 2}"
            );
        }

        #[test]
        fn writes_object_id_after_go_code_with_an_object_id_and_not_decimal128() {
            let filter = document(json!({ "_id": object_id() }));
            let code = go_code(
                &CodeQuery::Find { filter, projection: None, sort: None, collation: None, hint: None },
                &lines(),
            );
            assert!(code.contains("\nfunc objectID(hex string) bson.ObjectID {\n"));
            assert!(!code.contains("decimal128"));
        }

        #[test]
        fn writes_decimal128_before_object_id_when_go_code_uses_both() {
            let filter = document(json!({ "_id": object_id(), "d": decimal() }));
            let code = go_code(
                &CodeQuery::Find { filter, projection: None, sort: None, collation: None, hint: None },
                &lines(),
            );
            assert!(code.find("func decimal128").unwrap() < code.find("func objectID").unwrap());
        }

        #[test]
        fn writes_a_python_date_at_10_20_with_10_20_0_and_without_microseconds() {
            assert_eq!(
                written(&date("2024-03-01T10:20:00.000Z"), CodeLanguage::Python).text,
                "datetime(2024, 3, 1, 10, 20, 0, tzinfo=timezone.utc)"
            );
        }

        // The tests of test/unit/codegen/recorded.test.ts: each language equal to its recorded file (M24).

        #[test]
        fn writes_the_query_with_a_value_of_every_bson_type_in_mongosh_as_recorded() {
            assert_recorded(
                CodeLanguage::Mongosh,
                include_str!("../../../../test/fixtures/codegen/every-type.mongosh.txt"),
            );
        }

        #[test]
        fn writes_the_query_with_a_value_of_every_bson_type_in_nodejs_as_recorded() {
            assert_recorded(
                CodeLanguage::Nodejs,
                include_str!("../../../../test/fixtures/codegen/every-type.nodejs.txt"),
            );
        }

        #[test]
        fn writes_the_query_with_a_value_of_every_bson_type_in_python_as_recorded() {
            assert_recorded(
                CodeLanguage::Python,
                include_str!("../../../../test/fixtures/codegen/every-type.python.txt"),
            );
        }

        #[test]
        fn writes_the_query_with_a_value_of_every_bson_type_in_java_as_recorded() {
            assert_recorded(CodeLanguage::Java, include_str!("../../../../test/fixtures/codegen/every-type.java.txt"));
        }

        #[test]
        fn writes_the_query_with_a_value_of_every_bson_type_in_csharp_as_recorded() {
            assert_recorded(
                CodeLanguage::Csharp,
                include_str!("../../../../test/fixtures/codegen/every-type.csharp.txt"),
            );
        }

        #[test]
        fn writes_the_query_with_a_value_of_every_bson_type_in_go_as_recorded() {
            assert_recorded(CodeLanguage::Go, include_str!("../../../../test/fixtures/codegen/every-type.go.txt"));
        }

        #[test]
        fn writes_each_value_of_the_fixture_as_the_typescript_did_in_every_language() {
            let fixture: Json =
                serde_json::from_str(include_str!("../../tests/fixtures/codegen/written.json")).unwrap();
            for case in fixture.as_array().unwrap() {
                for CodeLanguageLabel { language, .. } in CODE_LANGUAGES {
                    let expected: Written = serde_json::from_value(case["written"][tag(language)].clone()).unwrap();
                    assert_eq!(written(&case["value"], language), expected, "{language:?} {}", case["value"]);
                }
            }
        }

        #[test]
        fn names_the_languages_in_the_order_of_the_tabs() {
            let labels: Vec<&str> = CODE_LANGUAGES.iter().map(|each| language_label(each.language)).collect();
            assert_eq!(labels, ["mongosh", "Node.js", "Python", "Java", "C#", "Go"]);
        }
    }
}
