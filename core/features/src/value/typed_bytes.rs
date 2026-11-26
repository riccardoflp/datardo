//! Ported from `src/features/value/typed-bytes.ts`
//! Feature: value.typed-bytes — turns the text of an editor back into bytes, by the format it was typed in, changing
//! nothing the user did not type: text untouched gives the original bytes, a compact JSON value stays compact, and
//! hexadecimal is read two digits a byte.

use super::format::{Form, Format, compact_json, hex_pairs, json_tokens, shown};
use super::types::{is_utf8, utf8, utf8_text};
use datardo_shared::js::json_quoted;
use datardo_shared::json::Json;
use regress::Regex;
use std::sync::LazyLock;

/// The bytes saved, with the note the editor shows under itself; or why the text cannot be read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Typed {
    /// The bytes, with the note the editor shows.
    Bytes {
        /// The bytes.
        bytes: Vec<u8>,
        /// The note.
        note: Option<String>,
    },
    /// Why the text cannot be read.
    Problem(String),
}

impl Typed {
    fn bytes(bytes: Vec<u8>) -> Self {
        Self::Bytes { bytes, note: None }
    }
}

/// What is typed, in which format: what an editor or a form sends.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TypedText {
    /// The text.
    pub text: String,
    /// Its format.
    pub format: Format,
}

/// The texts of this card.
pub mod typed_text {
    use super::json_quoted;

    /// The text is not JSON.
    #[must_use]
    pub fn not_json(problem: &str) -> String {
        format!("Not valid JSON: {problem}")
    }

    /// The JSON is saved as formatted.
    pub const FORMATTED: &str = "Saved as formatted here: the original spacing is not kept. Use Text to keep it.";

    /// An odd count of digits.
    #[must_use]
    pub fn odd_digits(count: usize) -> String {
        format!("Hexadecimal needs two digits a byte: {count} digits found.")
    }

    /// A character that is not a digit.
    #[must_use]
    pub fn not_hex(character: &str, position: usize) -> String {
        format!("Not hexadecimal: {} at position {position}.", json_quoted(character))
    }
}

/// Whether the original value's first line break is a carriage return and a line feed.
fn breaks_with_return(original: Option<&[u8]>) -> bool {
    let Some(original) = original else {
        return false;
    };
    original
        .iter()
        .position(|byte| *byte == 0x0a)
        .is_some_and(|index| index > 0 && original.get(index - 1) == Some(&0x0d))
}

fn from_text(text: &str, original: Option<&[u8]>) -> Typed {
    if !breaks_with_return(original) {
        return Typed::bytes(utf8(text));
    }
    let mut written = String::with_capacity(text.len());
    let mut previous = None;
    for character in text.chars() {
        if character == '\n' && previous != Some('\r') {
            written.push('\r');
        }
        written.push(character);
        previous = Some(character);
    }
    Typed::bytes(utf8(&written))
}

/// Whether the original bytes are JSON written with no white space between its tokens.
fn is_compact_json(original: Option<&[u8]>) -> bool {
    let Some(original) = original.filter(|original| is_utf8(original)) else {
        return false;
    };
    let text = utf8_text(original);
    json_tokens(&text).is_ok_and(|tokens| compact_json(&tokens) == text)
}

fn from_json(text: &str, original: Option<&[u8]>) -> Typed {
    let tokens = match json_tokens(text) {
        Ok(tokens) => tokens,
        Err(problem) => return Typed::Problem(typed_text::not_json(&problem)),
    };
    if is_compact_json(original) {
        return Typed::bytes(utf8(&compact_json(&tokens)));
    }
    if original.is_none() && !text.contains('\n') {
        Typed::bytes(utf8(text))
    } else {
        Typed::Bytes { bytes: utf8(text), note: Some(typed_text::FORMATTED.to_owned()) }
    }
}

/// A line of the full hexadecimal form: the offset, the pairs, and the same bytes as ASCII between `|`.
static DUMP_LINE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::with_flags(r"^[0-9a-fA-F]{8} {2}((?:[0-9a-fA-F]{2} {1,2}){0,15}[0-9a-fA-F]{2})\s*\|.*\|$", "u").ok()
});

/// The pairs of a line of the full form, when it has that form.
fn dump_pairs(line: &str) -> Option<String> {
    let found = DUMP_LINE.as_ref()?.find(line)?;
    let range = found.group(1)?;
    line.get(range).map(str::to_owned)
}

/// The text without the offsets and the ASCII of the full form, when every line has that form.
fn without_dump(text: &str) -> String {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| !datardo_shared::js::js_trim(line).is_empty())
        .collect();
    let pairs: Option<Vec<String>> = lines.iter().map(|line| dump_pairs(line)).collect();
    match pairs {
        Some(pairs) if !lines.is_empty() => pairs.join(" "),
        _ => text.to_owned(),
    }
}

fn from_hex(typed: &str) -> Typed {
    let text = without_dump(typed);
    let mut digits = Vec::new();
    for (index, character) in text.chars().enumerate() {
        if character.is_ascii_hexdigit() {
            digits.push(character);
        } else if !datardo_shared::js::is_js_space(character) {
            return Typed::Problem(typed_text::not_hex(&character.to_string(), index + 1));
        }
    }
    if digits.len() % 2 == 1 {
        return Typed::Problem(typed_text::odd_digits(digits.len()));
    }
    let bytes = digits
        .chunks(2)
        .map(|pair| {
            let high = pair.first().and_then(|digit| digit.to_digit(16)).unwrap_or(0);
            let low = pair.get(1).and_then(|digit| digit.to_digit(16)).unwrap_or(0);
            u8::try_from(high * 16 + low).unwrap_or(0)
        })
        .collect();
    Typed::bytes(bytes)
}

/// Whether the text is what the editor showed of the original bytes in this format.
fn is_as_shown(text: &str, format: Format, original: &[u8]) -> bool {
    text == shown(original, Some(format), Form::Full).text || (format == Format::Hex && text == hex_pairs(original))
}

/// Feature: value.typed-bytes — the bytes of a text typed as **Text**, **JSON** or **Hex**, from the bytes the editor
/// started from (none for a new value), or why the text cannot be read.
#[must_use]
pub fn typed_bytes(text: &str, format: Format, original: Option<&[u8]>) -> Typed {
    if let Some(original) = original
        && is_as_shown(text, format, original)
    {
        return Typed::bytes(original.to_vec());
    }
    match format {
        Format::Text => from_text(text, original),
        Format::Json => from_json(text, original),
        Format::Hex => from_hex(text),
    }
}

/// What an answer holds of a text typed in a format: `{ text, format }`; a bare text is **Text**.
#[must_use]
pub fn typed_text_of(value: Option<&Json>) -> Option<TypedText> {
    match value? {
        Json::String(text) => Some(TypedText { text: text.clone(), format: Format::Text }),
        Json::Object(fields) => {
            let format = match fields.get("format").and_then(Json::as_str) {
                Some("json") => Format::Json,
                Some("hex") => Format::Hex,
                _ => Format::Text,
            };
            let text = fields.get("text")?.as_str()?;
            Some(TypedText { text: text.to_owned(), format })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    mod value_typed_bytes {
        use super::super::*;
        use crate::value::testing::{bytes, utf8};

        fn bytes_of(result: &Typed) -> Vec<u8> {
            match result {
                Typed::Bytes { bytes, .. } => bytes.clone(),
                Typed::Problem(problem) => panic!("{problem}"),
            }
        }

        fn problem_of(result: &Typed) -> Option<String> {
            match result {
                Typed::Problem(problem) => Some(problem.clone()),
                Typed::Bytes { .. } => None,
            }
        }

        /// The text an editor shows for bytes in a format.
        fn editor_text(value: &[u8], format: Format) -> String {
            shown(value, Some(format), Form::Full).text
        }

        fn text(bytes: &[u8]) -> String {
            String::from_utf8(bytes.to_vec()).unwrap()
        }

        #[test]
        fn text_hello_typed_as_hello_world() {
            assert_eq!(
                bytes_of(&typed_bytes("hello world", Format::Text, Some(&utf8("hello")))),
                bytes("68 65 6c 6c 6f 20 77 6f 72 6c 64")
            );
        }

        #[test]
        fn text_cafe_typed_for_a_new_value() {
            assert_eq!(bytes_of(&typed_bytes("café", Format::Text, None)), bytes("63 61 66 c3 a9"));
        }

        #[test]
        fn text_a_third_line_added_to_a_value_with_cr_lf() {
            assert_eq!(
                bytes_of(&typed_bytes("a\nb\nc", Format::Text, Some(&bytes("61 0d 0a 62")))),
                bytes("61 0d 0a 62 0d 0a 63")
            );
        }

        #[test]
        fn json_a_compact_original_stays_compact_with_its_other_tokens_as_they_were() {
            let original = utf8(r#"{"a":1,"id":12345678901234567890}"#);
            let typed = editor_text(&original, Format::Json).replacen(r#""a": 1"#, r#""a": 2"#, 1);
            assert_eq!(
                text(&bytes_of(&typed_bytes(&typed, Format::Json, Some(&original)))),
                r#"{"a":2,"id":12345678901234567890}"#
            );
        }

        #[test]
        fn json_an_original_with_spacing_is_saved_as_formatted_with_the_note() {
            let original = utf8(r#"{ "a": 1 }"#);
            let typed = editor_text(&original, Format::Json).replacen(r#""a": 1"#, r#""a": 2"#, 1);
            let result = typed_bytes(&typed, Format::Json, Some(&original));
            assert_eq!(text(&bytes_of(&result)), "{\n  \"a\": 2\n}");
            let Typed::Bytes { note, .. } = result else { panic!() };
            assert_eq!(
                note.as_deref(),
                Some("Saved as formatted here: the original spacing is not kept. Use Text to keep it.")
            );
        }

        #[test]
        fn json_the_formatted_text_untouched_gives_the_original_7_bytes() {
            let original = utf8(r#"{"a":1}"#);
            let typed = editor_text(&original, Format::Json);
            assert_eq!(bytes_of(&typed_bytes(&typed, Format::Json, Some(&original))), original);
        }

        #[test]
        fn json_text_that_does_not_parse_is_refused() {
            let problem = problem_of(&typed_bytes(r#"{"a":}"#, Format::Json, Some(&utf8(r#"{"a":1}"#))));
            assert!(problem.unwrap_or_default().starts_with("Not valid JSON: "));
        }

        #[test]
        fn hex_00_ff_0a() {
            assert_eq!(bytes_of(&typed_bytes("00 FF 0a", Format::Hex, Some(&bytes("00 ff")))), vec![0x00, 0xff, 0x0a]);
        }

        #[test]
        fn hex_an_odd_number_of_digits_and_a_character_that_is_not_a_digit() {
            assert_eq!(
                problem_of(&typed_bytes("0 ff", Format::Hex, None)).as_deref(),
                Some("Hexadecimal needs two digits a byte: 3 digits found.")
            );
            assert_eq!(
                problem_of(&typed_bytes("zz", Format::Hex, None)).as_deref(),
                Some(r#"Not hexadecimal: "z" at position 1."#)
            );
        }

        #[test]
        fn writes_nothing_new_for_a_value_opened_in_json_and_saved_without_typing() {
            let original = utf8(r#"{"b": [1, 2],  "a": "x"}"#);
            let typed = editor_text(&original, Format::Json);
            assert_eq!(bytes_of(&typed_bytes(&typed, Format::Json, Some(&original))), original);
        }

        #[test]
        fn saves_a_compact_value_of_three_members_compact_the_other_two_members_with_the_same_bytes() {
            let original = utf8(r#"{"name":"Ada","n":1.50,"tags":["x"]}"#);
            let typed = editor_text(&original, Format::Json).replacen(r#""Ada""#, r#""Grace""#, 1);
            assert_eq!(
                text(&bytes_of(&typed_bytes(&typed, Format::Json, Some(&original)))),
                r#"{"name":"Grace","n":1.50,"tags":["x"]}"#
            );
        }

        #[test]
        fn saves_a_text_that_ends_without_a_line_break_without_one() {
            assert_eq!(
                bytes_of(&typed_bytes("last line", Format::Text, Some(&utf8("first\nsecond")))),
                utf8("last line")
            );
        }

        #[test]
        fn reads_back_the_full_hexadecimal_form() {
            let original = bytes("de ad be ef 00 01 02 03 68 65 6c 6c 6f 0a ff fe 41");
            let dump = editor_text(&original, Format::Hex).replacen("41  ", "42  ", 1);
            let mut wanted = original.clone();
            wanted[16] = 0x42;
            assert_eq!(bytes_of(&typed_bytes(&dump, Format::Hex, Some(&original))), wanted);
        }
    }
}
