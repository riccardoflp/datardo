//! Ported from `src/features/codegen/layout.ts`
//! Feature: codegen.layout. One rule decides where a value is broken over several lines, in every language: a
//! document, an array or a list is on one line when its text, with the indentation of its level, is at most 80 columns
//! long and none of its items is broken; otherwise each item is on its own line, one level deeper, and the closing
//! bracket is on its own line.

use crate::js_like::json_text;
use datardo_shared::json::Json;

/// The width of the code, in columns.
pub const CODE_WIDTH: usize = 80;

/// How a language writes a document, an array or a list.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct LayoutStyle {
    /// One level of indentation: 2 spaces, 4 spaces, or a tab, which counts as one column.
    pub indent: String,
    /// The opening bracket.
    pub open: String,
    /// The closing bracket.
    pub close: String,
    /// A space inside the brackets on one line: `{ a: 1 }`.
    pub spaced: bool,
    /// A comma after the last item of a broken value, as Go's formatter writes it.
    pub trailing_comma: bool,
}

/// The indentation of a level.
#[must_use]
pub fn indentation(indent: &str, level: usize) -> String {
    indent.repeat(level)
}

/// The length of a text as JavaScript counts it, in UTF-16 code units.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Whether a text stays on one line at a level: it is not broken and fits in 80 columns with its indentation.
#[must_use]
pub fn fits_on_one_line(text: &str, indent: &str, level: usize) -> bool {
    !text.contains('\n') && length(&indentation(indent, level)) + length(text) <= CODE_WIDTH
}

/// Feature: codegen.layout — the items, written one level deeper, on one line or one per line.
#[must_use]
pub fn laid_out(items: &[String], level: usize, style: &LayoutStyle) -> String {
    let inner = if style.spaced && !items.is_empty() { format!(" {} ", items.join(", ")) } else { items.join(", ") };
    let single = format!("{}{inner}{}", style.open, style.close);
    if items.is_empty() || fits_on_one_line(&single, &style.indent, level) {
        return single;
    }
    let pad = indentation(&style.indent, level + 1);
    let lines = items.iter().map(|item| format!("{pad}{item}")).collect::<Vec<_>>().join(",\n");
    format!(
        "{}\n{lines}{}\n{}{}",
        style.open,
        if style.trailing_comma { "," } else { "" },
        indentation(&style.indent, level),
        style.close
    )
}

/// A string between double quotes, with the escapes of JSON.
#[must_use]
pub fn quoted(value: &str) -> String {
    json_text(&Json::String(value.to_owned()))
}

/// A byte as `0x0a`.
#[must_use]
pub fn hex_byte(value: u32) -> String {
    format!("0x{value:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn braces() -> LayoutStyle {
        LayoutStyle {
            indent: "  ".to_owned(),
            open: "{".to_owned(),
            close: "}".to_owned(),
            spaced: true,
            trailing_comma: false,
        }
    }

    fn go(open: &str) -> LayoutStyle {
        LayoutStyle {
            indent: "\t".to_owned(),
            open: open.to_owned(),
            close: "}".to_owned(),
            spaced: false,
            trailing_comma: true,
        }
    }

    fn items(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    mod codegen_layout {
        use super::*;

        #[test]
        fn keeps_a_value_on_one_line_when_it_fits_in_80_columns_with_its_indentation_and_breaks_it_otherwise() {
            let fits = vec!["a".repeat(36), "b".repeat(36)];
            assert_eq!(laid_out(&fits, 0, &braces()), format!("{{ {} }}", fits.join(", ")));
            assert_eq!(laid_out(&fits, 1, &braces()), format!("{{ {} }}", fits.join(", ")));
            assert_eq!(laid_out(&fits, 2, &braces()), format!("{{\n      {},\n      {}\n    }}", fits[0], fits[1]));
        }

        #[test]
        fn breaks_a_value_when_one_of_its_items_is_broken() {
            assert_eq!(
                laid_out(&items(&["a: {\n  b: 1\n}", "c: 2"]), 0, &braces()),
                "{\n  a: {\n  b: 1\n},\n  c: 2\n}"
            );
        }

        #[test]
        fn never_breaks_an_empty_document_or_array() {
            assert_eq!(laid_out(&[], 40, &braces()), "{}");
            assert_eq!(laid_out(&[], 40, &go("bson.A{")), "bson.A{}");
        }

        #[test]
        fn counts_a_tab_as_one_column_and_puts_a_comma_after_the_last_item_of_a_broken_value_of_go() {
            let long = vec!["x".repeat(70)];
            assert_eq!(laid_out(&long, 2, &go("{")), format!("{{{}}}", long[0]));
            assert_eq!(laid_out(&["y".repeat(80)], 0, &go("{")), format!("{{\n\t{},\n}}", "y".repeat(80)));
        }

        #[test]
        fn lays_a_value_on_one_line_only_when_it_is_at_most_80_columns_long_with_its_indentation() {
            for length in 70..=90 {
                for level in [0, 1, 3] {
                    let text = laid_out(&["z".repeat(length - 4)], level, &braces());
                    if !text.contains('\n') {
                        assert!(2 * level + text.len() <= CODE_WIDTH);
                    }
                }
            }
        }

        #[test]
        fn writes_a_byte_and_a_string() {
            assert_eq!(hex_byte(10), "0x0a");
            assert_eq!(quoted("a\"b\n"), "\"a\\\"b\\n\"");
        }
    }
}
