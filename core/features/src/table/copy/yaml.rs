//! Ported from `src/features/table/copy/yaml.ts`
//! Block-style YAML of plain values (`table.copy-text`), ported from Mongoster's `toYaml`.

use super::plain::Plain;
use crate::query::mongosh::ejson::json_quoted;
use datardo_shared::text_units::{is_js_space, js_number_text};

/// Words YAML 1.1 reads as booleans, null or numbers (as PyYAML does: not y and n).
const NOT_PLAIN_WORDS: [&str; 9] = ["true", "false", "yes", "no", "on", "off", "null", "nan", "inf"];

/// Text YAML reads back as the same string without quotes.
#[must_use]
pub fn is_plain_scalar(written: &str) -> bool {
    let mut characters = written.chars();
    let starts = characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_');
    let rest = characters.all(|each| each.is_ascii_alphanumeric() || " _.@/+-".contains(each));
    if !starts || !rest || written.ends_with(is_js_space) {
        return false;
    }
    !NOT_PLAIN_WORDS.iter().any(|word| written.eq_ignore_ascii_case(word))
}

fn key_of(key: &str) -> String {
    if is_plain_scalar(key) { key.to_owned() } else { json_quoted(key) }
}

/// A text of several lines as a literal block, when YAML gives it back unchanged.
fn literal_block(written: &str, level: usize) -> Option<String> {
    let fits = written.contains('\n')
        && !written.starts_with(is_js_space)
        && !written.chars().any(|each| each != '\n' && each.is_control())
        && !written.ends_with("\n\n")
        && !written.contains(" \n")
        && !written.ends_with(' ');
    if !fits {
        return None;
    }
    let pad = "  ".repeat(level);
    let body = written.strip_suffix('\n').unwrap_or(written);
    let lines: Vec<String> =
        body.split('\n').map(|line| if line.is_empty() { String::new() } else { format!("{pad}{line}") }).collect();
    let indicator = if written.ends_with('\n') { "|" } else { "|-" };
    Some(format!("{indicator}\n{}", lines.join("\n")))
}

fn scalar(value: &Plain, level: usize) -> String {
    match value {
        Plain::Null => "null".to_owned(),
        Plain::Array(_) => "[]".to_owned(),
        Plain::Date(date) => date.clone(),
        Plain::Object(_) => "{}".to_owned(),
        Plain::Number(number) if number.is_finite() => js_number_text(*number),
        Plain::Number(number) if number.is_nan() => ".nan".to_owned(),
        Plain::Number(number) => (if *number > 0.0 { ".inf" } else { "-.inf" }).to_owned(),
        Plain::Bool(flag) => flag.to_string(),
        Plain::String(text) if is_plain_scalar(text) => text.clone(),
        Plain::String(text) => literal_block(text, level).unwrap_or_else(|| json_quoted(text)),
    }
}

fn block(value: &Plain, level: usize) -> String {
    let pad = "  ".repeat(level);
    match value {
        Plain::Array(items) if !items.is_empty() => items
            .iter()
            .map(|each| {
                let inner = block(each, level + 1);
                // A mapping inside a list starts on the dash line: "- a: 1\n  b: 2".
                if inner.starts_with('\n') {
                    format!("\n{pad}- {}", inner.get(pad.len() + 3..).unwrap_or_default())
                } else {
                    format!("\n{pad}-{inner}")
                }
            })
            .collect(),
        Plain::Object(entries) if !entries.is_empty() => {
            entries.iter().map(|(key, inner)| format!("\n{pad}{}:{}", key_of(key), block(inner, level + 1))).collect()
        }
        _ => format!(" {}", scalar(value, level)),
    }
}

/// The YAML of a plain value, with a line break at the end.
#[must_use]
pub fn yaml_of(value: &Plain) -> String {
    let written = block(value, 0);
    format!("{}\n", written.strip_prefix('\n').unwrap_or(&written))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::table::copy::plain::plain_value;
    use serde_json::json;

    /// The YAML `table.copy-text` writes of documents: one alone, several as a list.
    fn yaml(documents: &[serde_json::Value]) -> String {
        match documents {
            [one] => yaml_of(&plain_value(one, true)),
            _ => yaml_of(&plain_value(&serde_json::Value::Array(documents.to_vec()), true)),
        }
    }

    #[test]
    fn writes_one_document_quoting_an_id_and_leaving_a_date_plain() {
        let order = json!({
            "_id": { "$oid": "65f1c0de65f1c0de65f1c0de" }, "status": "paid", "total": { "$numberDouble": "42.5" },
            "createdAt": { "$date": { "$numberLong": "1710498600000" } }, "tags": ["a", "b"],
        });
        assert_eq!(
            yaml(&[order]),
            "_id: \"65f1c0de65f1c0de65f1c0de\"\nstatus: paid\ntotal: 42.5\ncreatedAt: 2024-03-15T10:30:00.000Z\ntags:\n  - a\n  - b\n"
        );
    }

    #[test]
    fn writes_two_documents_as_a_list_of_mappings() {
        let two = [
            json!({ "_id": { "$numberInt": "1" }, "status": "new" }),
            json!({ "_id": { "$numberInt": "2" }, "status": "paid", "tags": ["x"] }),
        ];
        assert_eq!(yaml(&two), "- _id: 1\n  status: new\n- _id: 2\n  status: paid\n  tags:\n    - x\n");
    }

    #[test]
    fn writes_a_decimal_as_a_number_only_when_it_holds_it_as_written() {
        let prices = json!({ "price": { "$numberDecimal": "12.50" }, "n": { "$numberDecimal": "12.5" } });
        assert_eq!(yaml(&[prices]), "price: \"12.50\"\nn: 12.5\n");
    }

    #[test]
    fn writes_a_note_of_two_lines_as_a_block_a_string_yes_and_a_key_yes_in_quotes() {
        assert_eq!(yaml(&[json!({ "note": "line one\nline two" })]), "note: |-\n  line one\n  line two\n");
        assert_eq!(yaml(&[json!({ "yes": "yes" })]), "\"yes\": \"yes\"\n");
        assert_eq!(yaml(&[json!({ "note": "end\n" })]), "note: |\n  end\n");
        assert_eq!(yaml(&[json!({ "note": "a \nb" })]), "note: \"a \\nb\"\n");
    }

    #[test]
    fn writes_empty_values_numbers_beyond_and_plain_scalars() {
        // A value that is not a mapping or a list keeps the space before it, as the TypeScript writes it.
        assert_eq!(yaml_of(&Plain::Array(vec![])), " []\n");
        assert_eq!(yaml_of(&Plain::Object(vec![("a".into(), Plain::Object(vec![]))])), "a: {}\n");
        assert_eq!(yaml_of(&Plain::Object(vec![("n".into(), Plain::Number(f64::NAN))])), "n: .nan\n");
        assert_eq!(yaml_of(&Plain::Array(vec![Plain::Number(f64::NEG_INFINITY)])), "- -.inf\n");
        assert!(is_plain_scalar("bob@example.com"));
        assert!(!is_plain_scalar("Off"));
        assert!(!is_plain_scalar("1a"));
        assert!(!is_plain_scalar("a "));
    }
}
