//! Ported from `src/features/transfer/import-files.ts`
//! Feature: transfer.import-files
//!
//! How the text of an import file becomes documents: CSV when its name ends with `.csv`, otherwise one array of
//! documents or one document per line, each read as JSON first and in mongosh syntax second. The values keep the types
//! Extended JSON gives them. The text is read with limits on its size and its depth (R14.4), and nothing in it runs.

use super::csv_read::{csv_to_documents, parse_csv};
use super::json_parse::json_parse;
use super::text::import_text;
use super::types::{JsonDocument, is_plain_object};
use super::values::canonical::canonical;
use super::values::mongosh::read_mongosh;
use datardo_shared::feature::Failure;
use datardo_shared::js::{js_trim, utf16_length};
use datardo_shared::json::Json;

/// The largest import file read, in characters (UTF-16 code units, as JavaScript counts them) (R14.4; Datardo's
/// choice).
pub const LARGEST_IMPORT: usize = 256 * 1024 * 1024;

/// The text, read as JSON, then in mongosh syntax; the JSON error when both fail.
fn read_value(text: &str) -> Result<Json, String> {
    json_parse(text).or_else(|json_error| read_mongosh(text).map_err(|_| json_error))
}

/// The lines of a text, split at CRLF, LF or CR.
fn lines_of(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        if byte == b'\n' || byte == b'\r' {
            lines.push(text.get(start..index).unwrap_or_default());
            index += if byte == b'\r' && bytes.get(index + 1) == Some(&b'\n') { 2 } else { 1 };
            start = index;
        } else {
            index += 1;
        }
    }
    lines.push(text.get(start..).unwrap_or_default());
    lines
}

/// The values of a JSON Lines text: one per line that is not blank, or the whole text as one document.
fn read_lines(text: &str) -> Result<Vec<Json>, Failure> {
    let mut values = Vec::new();
    for (index, line) in lines_of(text).into_iter().enumerate() {
        if js_trim(line).is_empty() {
            continue;
        }
        match read_value(line) {
            Ok(value) => values.push(value),
            Err(error) if !values.is_empty() => {
                return Err(Failure::new(import_text::line((index + 1) as f64, &error)));
            }
            Err(error) => return Ok(vec![read_whole(text, index + 1, &error)?]),
        }
    }
    Ok(values)
}

/// The whole text as one document written on several lines; when it is not, the error of its first line.
fn read_whole(text: &str, line: usize, line_error: &str) -> Result<Json, Failure> {
    read_value(text).map_err(|_| Failure::new(import_text::line(line as f64, line_error)))
}

/// The values as documents of canonical Extended JSON: every one an object.
fn documents_of(values: &[Json]) -> Result<Vec<JsonDocument>, Failure> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let not_an_object = || Failure::new(import_text::not_an_object((index + 1) as f64));
            if !is_plain_object(value) {
                return Err(not_an_object());
            }
            match canonical(value)? {
                Json::Object(document) => Ok(document),
                _ => Err(not_an_object()),
            }
        })
        .collect()
}

/// The documents of an import file, as canonical Extended JSON.
///
/// # Errors
/// What is wrong with the text, the message the import shows after *Can't import \<file\>:*.
pub fn parse_import(text: &str, file_name: &str) -> Result<Vec<JsonDocument>, Failure> {
    if text.len() > LARGEST_IMPORT && utf16_length(text) > LARGEST_IMPORT {
        return Err(Failure::new(import_text::too_large("256 MB")));
    }
    if file_name.to_lowercase().ends_with(".csv") {
        let documents: Vec<Json> = csv_to_documents(&parse_csv(text)?)?.into_iter().map(Json::Object).collect();
        return documents_of(&documents);
    }
    let trimmed = js_trim(text.strip_prefix('\u{FEFF}').unwrap_or(text));
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        let value = read_value(trimmed).map_err(Failure::new)?;
        let Json::Array(values) = value else {
            return Err(Failure::new(import_text::EXPECTED_ARRAY));
        };
        return documents_of(&values);
    }
    documents_of(&read_lines(trimmed)?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use datardo_shared::js::json_text;
    use serde_json::json;

    fn documents(text: &str, file_name: &str) -> Json {
        Json::Array(parse_import(text, file_name).unwrap().into_iter().map(Json::Object).collect())
    }

    fn error(text: &str, file_name: &str) -> String {
        parse_import(text, file_name).unwrap_err().message
    }

    mod transfer_import_files {
        use super::*;

        #[test]
        fn reads_each_text_of_the_table_of_examples_as_its_documents() {
            assert_eq!(
                documents(r#"[{ "_id": { "$oid": "64b000000000000000000001" } }]"#, "a.json"),
                json!([{ "_id": { "$oid": "64b000000000000000000001" } }])
            );
            assert_eq!(
                documents("{ \"a\": 1 }\n{ \"a\": 2 }", "a.jsonl"),
                json!([{ "a": { "$numberInt": "1" } }, { "a": { "$numberInt": "2" } }])
            );
            assert_eq!(
                documents(r#"{ when: ISODate("2024-01-01T00:00:00Z") }"#, "a.json"),
                json!([{ "when": { "$date": { "$numberLong": "1704067200000" } } }])
            );
            assert_eq!(
                documents(r#"{"price":{"$numberDouble":"42.0"}}"#, "a.json"),
                json!([{ "price": { "$numberDouble": "42.0" } }])
            );
            assert_eq!(
                documents(r#"{ "n": 3000000000 }"#, "a.json"),
                json!([{ "n": { "$numberLong": "3000000000" } }])
            );
            assert_eq!(
                documents("{\n  \"a\": 1,\n  \"b\": [\n    2\n  ]\n}", "a.json"),
                json!([{ "a": { "$numberInt": "1" }, "b": [{ "$numberInt": "2" }] }])
            );
            assert_eq!(error("[1, 2]", "a.json"), "Document 1 is not an object");
            assert!(error("{ \"a\": 1 }\n{ oops", "a.json").starts_with("Line 2: "));
            assert_eq!(documents(r#"{ "a": 1 }"#, "DATA.CSV"), json!([]));
        }

        #[test]
        fn reads_a_file_that_starts_with_a_byte_order_mark_as_one_without_it() {
            assert_eq!(documents("\u{FEFF}[{ \"a\": 1 }]", "a.json"), json!([{ "a": { "$numberInt": "1" } }]));
        }

        #[test]
        fn skips_blank_lines_between_the_documents_of_a_json_lines_file() {
            assert_eq!(parse_import("{\"a\":1}\n\n   \n{\"a\":2}\n", "a.jsonl").unwrap().len(), 2);
        }

        #[test]
        fn says_an_array_that_is_not_one_and_gives_no_documents_for_empty_text() {
            assert_eq!(documents("  \n ", "a.json"), json!([]));
            assert!(parse_import("[", "a.json").is_err());
        }

        #[test]
        fn keeps_every_type_of_canonical_extended_json_a_whole_double_included() {
            let line = json!({
                "i": { "$numberInt": "42" },
                "d": { "$numberDouble": "42.0" },
                "big": { "$numberDouble": "5000000000.0" },
                "l": { "$numberLong": "9007199254740993" },
                "m": { "$numberDecimal": "1.10" },
                "r": { "$regularExpression": { "pattern": "^a", "options": "i" } },
            });
            assert_eq!(documents(&json_text(&line), "a.jsonl"), json!([line]));
        }

        #[test]
        fn refuses_a_document_nested_deeper_than_100_levels() {
            let deep = format!("{}1{}", "{\"a\":".repeat(150), "}".repeat(150));
            assert_eq!(error(&deep, "a.json"), "A document is nested deeper than 100 levels");
            let deep_shell = format!("{}1{}", "{a:".repeat(150), "}".repeat(150));
            assert!(error(&deep_shell, "a.json").starts_with("Line 1: "));
        }

        #[test]
        fn reads_mongosh_helpers_regular_expressions_comments_and_trailing_commas_and_runs_nothing() {
            let text = r#"{
      // a comment
      _id: ObjectId("64b000000000000000000001"), n: NumberLong("5"), i: NumberInt(3), d: Double(2),
      m: NumberDecimal("1.5"), r: /^a\/b/i, u: UUID("00112233-4455-6677-8899-aabbccddeeff"),
      t: Timestamp(1, 2), k: MinKey(), s: 'it\'s', list: [1, 2,], when: new Date("2024-01-01"),
    }"#;
            assert_eq!(
                canonical(&read_mongosh(text).unwrap()).unwrap(),
                json!({
                    "_id": { "$oid": "64b000000000000000000001" },
                    "n": { "$numberLong": "5" },
                    "i": { "$numberInt": "3" },
                    "d": { "$numberDouble": "2.0" },
                    "m": { "$numberDecimal": "1.5" },
                    "r": { "$regularExpression": { "pattern": "^a\\/b", "options": "i" } },
                    "u": { "$binary": { "base64": "ABEiM0RVZneImaq7zN3u/w==", "subType": "04" } },
                    "t": { "$timestamp": { "t": 1, "i": 2 } },
                    "k": { "$minKey": 1 },
                    "s": "it's",
                    "list": [{ "$numberInt": "1" }, { "$numberInt": "2" }],
                    "when": { "$date": { "$numberLong": "1704067200000" } },
                })
            );
            assert!(read_mongosh("{ a: process.exit() }").unwrap_err().message.contains("Unknown name process"));
        }

        #[test]
        fn reads_the_texts_as_the_typescript_read_them() {
            let fixture: Json =
                serde_json::from_str(include_str!("../../tests/fixtures/transfer/import-files.json")).unwrap();
            for case in fixture["imports"].as_array().unwrap() {
                let (text, file_name) = (case["text"].as_str().unwrap(), case["fileName"].as_str().unwrap());
                let shown = text.get(..60.min(text.len())).unwrap_or(text);
                match (parse_import(text, file_name), case.get("json"), case.get("error")) {
                    (Ok(read), Some(Json::String(expected)), _) => {
                        let read = Json::Array(read.into_iter().map(Json::Object).collect());
                        assert_eq!(json_text(&read), *expected, "{shown:?}");
                    }
                    (Err(error), _, Some(Json::String(expected))) => assert_eq!(error.message, *expected, "{shown:?}"),
                    (read, _, _) => panic!("{shown:?}: {read:?}, expected {case}"),
                }
            }
        }
    }
}
