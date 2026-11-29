//! Ported from `src/features/transfer/csv-read.ts`
//! Feature: transfer.csv-read
//!
//! How CSV text is read (RFC 4180) and turned into documents for an import: the first row is the header, a header with
//! dots builds sub-documents, empty cells are left out, and each cell's value is what it looks like.

use super::json_parse::json_parse;
use super::text::csv_text;
use super::types::{JsonDocument, is_subdocument};
use datardo_shared::feature::Failure;
use datardo_shared::js::{js_number_text, js_trim, string_to_number};
use datardo_shared::json::{Json, js_number};
use serde_json::json;

/// The rows of CSV text: a leading byte order mark skipped; a field starting with `"` quoted until the next lone `"`,
/// `""` inside it being one `"`; rows ending at LF, CR or CRLF; blank lines dropped, a row of empty fields kept.
///
/// # Errors
/// *Unterminated quoted field* when a quote is still open at the end.
pub fn parse_csv(text: &str) -> Result<Vec<Vec<String>>, Failure> {
    let characters: Vec<char> = text.strip_prefix('\u{FEFF}').unwrap_or(text).chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut index = 0;
    while let Some(&character) = characters.get(index) {
        let next = characters.get(index + 1).copied();
        index += 1;
        if quoted {
            let doubled = character == '"' && next == Some('"');
            quoted = character != '"' || doubled;
            if character != '"' {
                field.push(character);
            } else if doubled {
                field.push('"');
                index += 1;
            }
            continue;
        }
        if character == '"' && field.is_empty() {
            quoted = true;
            continue;
        }
        match character {
            ',' => row.push(std::mem::take(&mut field)),
            '\n' | '\r' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                if character == '\r' && next == Some('\n') {
                    index += 1;
                }
            }
            _ => field.push(character),
        }
    }
    if quoted {
        return Err(Failure::new(csv_text::UNTERMINATED));
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows.into_iter().filter(|each| each.len() > 1 || each.first().is_some_and(|first| !first.is_empty())).collect())
}

/// `^-?(0|[1-9]\d*)` at the start of the text: the length it matches, or `None`.
fn whole_part(text: &[u8]) -> Option<usize> {
    let sign = usize::from(text.first() == Some(&b'-'));
    match text.get(sign) {
        Some(b'0') => Some(sign + 1),
        Some(b'1'..=b'9') => {
            Some(sign + 1 + text.get(sign + 1..)?.iter().take_while(|byte| byte.is_ascii_digit()).count())
        }
        _ => None,
    }
}

/// The length of the ASCII digits at the start.
fn digits(text: &[u8]) -> usize {
    text.iter().take_while(|byte| byte.is_ascii_digit()).count()
}

/// `[eE][-+]?\d+` and nothing after it.
fn is_exponent(text: &[u8]) -> bool {
    let Some((first, rest)) = text.split_first() else {
        return false;
    };
    let rest = match rest.first() {
        Some(b'-' | b'+') => rest.get(1..).unwrap_or_default(),
        _ => rest,
    };
    (*first == b'e' || *first == b'E') && !rest.is_empty() && digits(rest) == rest.len()
}

/// `^-?(0|[1-9]\d*)$`.
fn is_integer(raw: &str) -> bool {
    whole_part(raw.as_bytes()) == Some(raw.len())
}

/// `^-?(0|[1-9]\d*)?\.\d+([eE][-+]?\d+)?$|^-?(0|[1-9]\d*)[eE][-+]?\d+$`.
fn is_decimal(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let whole = whole_part(bytes);
    let fraction_at = whole.unwrap_or(usize::from(bytes.first() == Some(&b'-')));
    let with_fraction = bytes.get(fraction_at) == Some(&b'.') && {
        let after = bytes.get(fraction_at + 1..).unwrap_or_default();
        let count = digits(after);
        count > 0 && (count == after.len() || is_exponent(after.get(count..).unwrap_or_default()))
    };
    with_fraction || whole.is_some_and(|whole| is_exponent(bytes.get(whole..).unwrap_or_default()))
}

/// `^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?Z$`.
fn is_iso_date(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let shape = b"dddd-dd-ddTdd:dd:dd";
    if bytes.len() < shape.len() + 1 || bytes.last() != Some(&b'Z') {
        return false;
    }
    let fits =
        shape.iter().zip(bytes).all(|(want, byte)| if *want == b'd' { byte.is_ascii_digit() } else { want == byte });
    let rest = bytes.get(shape.len()..bytes.len() - 1).unwrap_or_default();
    fits && (rest.is_empty() || (rest.first() == Some(&b'.') && rest.len() > 1 && digits(&rest[1..]) == rest.len() - 1))
}

/// `^[0-9a-f]{24}$`, in either case.
fn is_object_id_text(raw: &str) -> bool {
    raw.len() == 24 && raw.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// A number read as `Number(raw)` gives it; beyond a double, the `Double` it is in canonical Extended JSON, since JSON
/// cannot hold `Infinity`.
fn number_of(raw: &str) -> Json {
    let number = string_to_number(raw);
    if number.is_finite() { js_number(number) } else { json!({ "$numberDouble": js_number_text(number) }) }
}

/// The value of a cell, as relaxed Extended JSON: the first of the card's rules that fits.
#[must_use]
pub fn cell_value(raw: &str, key: &str) -> Json {
    if is_integer(raw) {
        let number = string_to_number(raw);
        return if number.abs() <= 9_007_199_254_740_991.0 { js_number(number) } else { json!({ "$numberLong": raw }) };
    }
    if is_decimal(raw) {
        return number_of(raw);
    }
    if raw == "true" || raw == "false" {
        return Json::Bool(raw == "true");
    }
    if raw == "null" {
        return Json::Null;
    }
    if is_iso_date(raw) {
        return json!({ "$date": raw });
    }
    if key == "_id" && is_object_id_text(raw) {
        return json!({ "$oid": raw });
    }
    if raw.starts_with('[') || raw.starts_with('{') {
        return json_parse(raw).unwrap_or_else(|_| Json::String(raw.to_owned()));
    }
    Json::String(raw.to_owned())
}

/// Sets the value at the path, making each step that is not a sub-document an empty one.
fn set_path(document: &mut JsonDocument, path: &[String], value: Json) {
    let Some((last, steps)) = path.split_last() else {
        document.insert(String::new(), value);
        return;
    };
    let mut current = document;
    for step in steps {
        if !current.get(step).is_some_and(is_subdocument) {
            current.insert(step.clone(), Json::Object(JsonDocument::new()));
        }
        let Some(Json::Object(sub)) = current.get_mut(step) else {
            return;
        };
        current = sub;
    }
    current.insert(last.clone(), value);
}

/// The documents of CSV rows, header first, as relaxed Extended JSON.
///
/// # Errors
/// A row with more fields than the header: *Row \<n\> has \<k\> fields, the header has \<h\>*, the header counted as
/// row 1.
pub fn csv_to_documents<R: AsRef<[String]>>(rows: &[R]) -> Result<Vec<JsonDocument>, Failure> {
    let Some((header, data)) = rows.split_first() else {
        return Ok(Vec::new());
    };
    let header = header.as_ref();
    if header.is_empty() {
        return Ok(Vec::new());
    }
    let paths: Vec<Vec<String>> =
        header.iter().map(|name| js_trim(name).split('.').map(str::to_owned).collect()).collect();
    let mut documents = Vec::with_capacity(data.len());
    for (index, row) in data.iter().enumerate() {
        let row = row.as_ref();
        if row.len() > header.len() {
            return Err(Failure::new(csv_text::row_fields((index + 2) as f64, row.len() as f64, header.len() as f64)));
        }
        let mut document = JsonDocument::new();
        for (raw, path) in row.iter().zip(&paths) {
            if !raw.is_empty() {
                set_path(&mut document, path, cell_value(raw, &path.join(".")));
            }
        }
        documents.push(document);
    }
    Ok(documents)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use crate::transfer::csv_write::{csv_table, plain_columns, to_csv};
    use crate::transfer::values::canonical::canonical;
    use datardo_shared::js::json_text;

    fn rows(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|row| row.iter().map(|cell| (*cell).to_owned()).collect()).collect()
    }

    fn value(cell: &str, header: &str) -> Option<Json> {
        csv_to_documents(&rows(&[&[header], &[cell]]))
            .unwrap()
            .first()
            .and_then(|document| document.get(header).cloned())
    }

    fn documents_json(documents: &[JsonDocument]) -> Json {
        Json::Array(documents.iter().cloned().map(Json::Object).collect())
    }

    fn fixture() -> Json {
        serde_json::from_str(include_str!("../../tests/fixtures/transfer/csv.json")).unwrap()
    }

    mod transfer_csv_read {
        use super::*;

        #[test]
        fn reads_each_cell_of_the_table_of_examples_as_its_value() {
            assert_eq!(value("00123", "v"), Some(json!("00123")));
            assert_eq!(value("12345678901234567890", "v"), Some(json!({ "$numberLong": "12345678901234567890" })));
            assert_eq!(value("1e3", "v"), Some(json!(1000)));
            assert_eq!(value("2024-01-02", "v"), Some(json!("2024-01-02")));
            assert_eq!(value("2024-01-02T03:04:05Z", "v"), Some(json!({ "$date": "2024-01-02T03:04:05Z" })));
            assert_eq!(value("{nope", "v"), Some(json!("{nope")));
            let read = csv_to_documents(&rows(&[&["a.b", "a.c", "d"], &["1", "", "x"]])).unwrap();
            assert_eq!(documents_json(&read), json!([{ "a": { "b": 1 }, "d": "x" }]));
            let read = csv_to_documents(&parse_csv("a,b\r\n,\r\n").unwrap()).unwrap();
            assert_eq!(documents_json(&read), json!([{}]));
            assert_eq!(value("64b000000000000000000001", "ref"), Some(json!("64b000000000000000000001")));
            assert_eq!(value("64b000000000000000000001", "_id"), Some(json!({ "$oid": "64b000000000000000000001" })));
            let error = csv_to_documents(&rows(&[&["a", "b"], &["1", "2", "3"]])).unwrap_err();
            assert_eq!(error.message, "Row 2 has 3 fields, the header has 2");
            assert!(csv_to_documents(&parse_csv("").unwrap()).unwrap().is_empty());
        }

        #[test]
        fn reads_lf_cr_and_crlf_alike_and_a_last_row_without_a_new_line() {
            let expected = rows(&[&["a", "b"], &["1", "2"]]);
            assert_eq!(parse_csv("a,b\n1,2").unwrap(), expected);
            assert_eq!(parse_csv("a,b\r1,2\r").unwrap(), expected);
            assert_eq!(parse_csv("\u{FEFF}a,b\r\n1,2\r\n\r\n").unwrap(), expected);
        }

        #[test]
        fn reads_a_header_that_names_proto_and_constructor_as_the_fields_it_names() {
            let read = csv_to_documents(&parse_csv("__proto__,constructor\nx,1\n").unwrap()).unwrap();
            assert_eq!(json_text(&documents_json(&read)), r#"[{"__proto__":"x","constructor":1}]"#);
            let read =
                csv_to_documents(&parse_csv("__proto__.polluted,constructor.prototype.p\nx,y\n").unwrap()).unwrap();
            assert_eq!(
                json_text(&documents_json(&read)),
                r#"[{"__proto__":{"polluted":"x"},"constructor":{"prototype":{"p":"y"}}}]"#
            );
        }

        #[test]
        fn reads_doubled_quotes_as_one_and_says_an_open_quote_at_the_end() {
            assert_eq!(parse_csv("\"a \"\"quoted\"\" word\"").unwrap(), rows(&[&["a \"quoted\" word"]]));
            assert_eq!(parse_csv("a\"b,c").unwrap(), rows(&[&["a\"b", "c"]]));
            assert_eq!(parse_csv("\"open").unwrap_err().message, "Unterminated quoted field");
        }

        #[test]
        fn reads_the_table_written_as_csv_back_with_the_same_values() {
            let documents = [
                json!({ "_id": { "$oid": "64b000000000000000000001" }, "n": 42, "at": { "$date": "2024-01-02T03:04:05.000Z" }, "tags": ["a", "b"] }),
                json!({ "_id": { "$oid": "64b000000000000000000002" }, "n": 1.5, "ok": true, "note": "x, \"y\"" }),
            ];
            let text = to_csv(&csv_table(&documents, &plain_columns(&documents)));
            assert_eq!(documents_json(&csv_to_documents(&parse_csv(&text).unwrap()).unwrap()), json!(documents));
        }

        #[test]
        fn reads_the_recorded_sample() {
            let text = include_str!("../../../../test/fixtures/transfer/orders.csv");
            assert_eq!(
                documents_json(&csv_to_documents(&parse_csv(text).unwrap()).unwrap()),
                json!([
                    { "_id": { "$oid": "64b000000000000000000001" }, "customer": { "name": "Ada", "city": "Rome" }, "total": 12.5, "paid": true },
                    { "_id": { "$oid": "64b000000000000000000002" }, "customer": { "name": "Lin \"Li\"" }, "total": 7, "note": "two\nlines" },
                ])
            );
        }

        #[test]
        fn reads_the_texts_cells_and_rows_as_the_typescript_read_them() {
            let fixture = fixture();
            for case in fixture["parsed"].as_array().unwrap() {
                let text = case["text"].as_str().unwrap();
                match (parse_csv(text), case.get("json"), case.get("error")) {
                    (Ok(read), Some(Json::String(expected)), _) => {
                        assert_eq!(json_text(&json!(read)), *expected, "{text:?}");
                    }
                    (Err(error), _, Some(Json::String(expected))) => assert_eq!(error.message, *expected, "{text:?}"),
                    (read, _, _) => panic!("{text:?}: {read:?}, expected {case}"),
                }
            }
            for case in fixture["cellReads"].as_array().unwrap() {
                let (raw, key) = (case["raw"].as_str().unwrap(), case["key"].as_str().unwrap());
                let read = cell_value(raw, key);
                // `Infinity` is a number in JavaScript, `null` in its JSON: the canonical value says it.
                if raw != "1e400" {
                    assert_eq!(json_text(&read), case["value"].as_str().unwrap(), "{raw:?}");
                }
                match (canonical(&read), &case["canonical"]) {
                    (Ok(value), expected) if expected.get("json").is_some() => {
                        assert_eq!(json_text(&value), expected["json"].as_str().unwrap(), "{raw:?}");
                    }
                    (Err(error), expected) => assert_eq!(error.message, expected["error"].as_str().unwrap()),
                    (value, expected) => panic!("{raw:?}: {value:?}, expected {expected}"),
                }
            }
            for case in fixture["documentReads"].as_array().unwrap() {
                let read: Vec<Vec<String>> = serde_json::from_value(case["rows"].clone()).unwrap();
                match (csv_to_documents(&read), case.get("json"), case.get("error")) {
                    (Ok(documents), Some(Json::String(expected)), _) => {
                        assert_eq!(json_text(&documents_json(&documents)), *expected, "{read:?}");
                    }
                    (Err(error), _, Some(Json::String(expected))) => assert_eq!(error.message, *expected, "{read:?}"),
                    (documents, _, _) => panic!("{read:?}: {documents:?}, expected {case}"),
                }
            }
        }
    }
}
