//! Ported from `src/features/value/format.ts`
//! Feature: value.format — decides whether bytes are shown as text, as formatted JSON or in hexadecimal, and writes
//! them so, in the full form of an editor or the compact form of a cell. What the user chooses wins over what it
//! decides. Nothing is decompressed or decoded: bytes that are not text are shown in hexadecimal.
//!
//! JSON is read by its own tokenizer (RFC 8259), so that formatting changes only the white space between tokens: every
//! number keeps its digits, every string its escapes, every object the order and the repetitions of its names.
//!
//! Positions in the problems are those of JavaScript: columns count UTF-16 code units.

use super::types::{ByteUnit, byte_units, character_of, is_control, is_utf8, utf8_text};
use datardo_shared::js::{json_quoted, json_quoted_units};
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};

/// How bytes are shown.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Format {
    Text,
    Json,
    Hex,
}

impl Format {
    /// The format as the window names it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Json => "json",
            Self::Hex => "hex",
        }
    }

    /// The format a text names, when it names one.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        match text {
            "text" => Some(Self::Text),
            "json" => Some(Self::Json),
            "hex" => Some(Self::Hex),
            _ => None,
        }
    }
}

/// The two forms of a value (glossary): in a cell or the inspector island, and in an editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Form {
    Full,
    Compact,
}

/// What `value.format` gives: the format, its text, a note when the choice could not be kept, and whether it can be
/// edited.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Shown {
    /// The format.
    pub format: Format,
    /// The text.
    pub text: String,
    /// Whether it can be edited.
    pub editable: bool,
    /// The note when the choice could not be kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Text is shown as JSON with no choice only up to 1,048,576 bytes (Datardo's choice).
pub const JSON_LIMIT: usize = 1_048_576;

/// A cell shows the first 200 characters of a text (Datardo's choice).
pub const COMPACT_CHARACTERS: usize = 200;

/// A cell shows the first 32 bytes of a value that is not text (Datardo's choice).
pub const COMPACT_BYTES: usize = 32;

/// JSON nested deeper than this is not read (R14.4).
pub const JSON_DEPTH: usize = 1000;

/// The notes of a choice that could not be kept.
pub mod format_text {
    /// The bytes are not valid UTF-8.
    pub const NOT_UTF8: &str = "Not valid UTF-8: the bytes that are not text are shown as �. Edit the value as Hex.";
    /// The text holds control characters.
    pub const CONTROLS: &str = "Holds control characters: edit the value as Hex.";
    /// The text is not JSON.
    #[must_use]
    pub fn not_json(problem: &str) -> String {
        format!("Not JSON: {problem}")
    }
}

/// The kind of a token of JSON.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum TokenKind {
    Open,
    Close,
    Colon,
    Comma,
    Scalar,
}

/// A token of JSON as it is written.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct JsonToken {
    /// Its kind.
    pub kind: TokenKind,
    /// Its text.
    pub text: String,
    /// Where it starts, in UTF-16 code units.
    pub at: usize,
}

/// The tokens of a JSON text, or the parser's problem with its line and column.
pub type JsonRead = Result<Vec<JsonToken>, String>;

/// The text's characters, with the UTF-16 index of each.
struct Chars {
    characters: Vec<char>,
    /// The UTF-16 index of each character, and one more for the end.
    units: Vec<usize>,
}

impl Chars {
    fn new(text: &str) -> Self {
        let characters: Vec<char> = text.chars().collect();
        let mut units = Vec::with_capacity(characters.len() + 1);
        let mut unit = 0;
        for character in &characters {
            units.push(unit);
            unit += character.len_utf16();
        }
        units.push(unit);
        Self { characters, units }
    }

    fn get(&self, index: usize) -> Option<char> {
        self.characters.get(index).copied()
    }

    fn unit(&self, index: usize) -> usize {
        self.units.get(index).copied().unwrap_or(0)
    }

    /// `line <n>, column <m>` of the character at `index`, the column in UTF-16 code units from 1.
    fn place(&self, index: usize) -> String {
        let before = self.characters.get(..index).unwrap_or_default();
        let line = before.iter().filter(|character| **character == '\n').count() + 1;
        let start = before.iter().rposition(|character| *character == '\n').map_or(0, |at| at + 1);
        let column = self.unit(index) - self.unit(start) + 1;
        format!("line {line}, column {column}")
    }
}

/// The length of a string token at `index`: `"(?:[ !#-[\]-\u{10FFFF}]|\\["\\/bfnrt]|\\u[0-9a-fA-F]{4})*"`.
fn string_length(chars: &Chars, index: usize) -> usize {
    if chars.get(index) != Some('"') {
        return 0;
    }
    let mut at = index + 1;
    loop {
        match chars.get(at) {
            Some('"') => return at + 1 - index,
            Some('\\') => match chars.get(at + 1) {
                Some('"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't') => at += 2,
                Some('u') if (2..6).all(|next| chars.get(at + next).is_some_and(|each| each.is_ascii_hexdigit())) => {
                    at += 6;
                }
                _ => return 0,
            },
            Some(character) if character >= ' ' => at += 1,
            _ => return 0,
        }
    }
}

fn digits_from(chars: &Chars, index: usize) -> usize {
    let mut at = index;
    while chars.get(at).is_some_and(|each| each.is_ascii_digit()) {
        at += 1;
    }
    at - index
}

/// The length of a number token at `index`: `-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?`.
fn number_length(chars: &Chars, index: usize) -> usize {
    let mut at = index;
    if chars.get(at) == Some('-') {
        at += 1;
    }
    match chars.get(at) {
        Some('0') => at += 1,
        Some('1'..='9') => at += digits_from(chars, at),
        _ => return 0,
    }
    if chars.get(at) == Some('.') {
        let fraction = digits_from(chars, at + 1);
        if fraction > 0 {
            at += 1 + fraction;
        }
    }
    if matches!(chars.get(at), Some('e' | 'E')) {
        let sign = usize::from(matches!(chars.get(at + 1), Some('+' | '-')));
        let exponent = digits_from(chars, at + 1 + sign);
        if exponent > 0 {
            at += 1 + sign + exponent;
        }
    }
    at - index
}

/// The length of `true`, `false` or `null` at `index`.
fn literal_length(chars: &Chars, index: usize) -> usize {
    ["true", "false", "null"]
        .iter()
        .find(|word| word.chars().enumerate().all(|(offset, each)| chars.get(index + offset) == Some(each)))
        .map_or(0, |word| word.len())
}

fn punctuation(character: char) -> Option<TokenKind> {
    match character {
        '{' | '[' => Some(TokenKind::Open),
        '}' | ']' => Some(TokenKind::Close),
        ':' => Some(TokenKind::Colon),
        ',' => Some(TokenKind::Comma),
        _ => None,
    }
}

/// `JSON.stringify` of the character JavaScript's `charAt` gives at a place: the first half of a pair alone.
fn char_at_quoted(character: char) -> String {
    let mut units = [0_u16; 2];
    let encoded = character.encode_utf16(&mut units);
    json_quoted_units(encoded.get(..1).unwrap_or_default())
}

/// A token with the characters it holds, by their indexes.
struct Lexed {
    token: JsonToken,
    /// The index of its first character.
    start: usize,
}

/// The tokens of a text, or the first character that starts none.
fn lexed(chars: &Chars) -> Result<Vec<Lexed>, String> {
    let mut tokens = Vec::new();
    let mut index = 0;
    while let Some(character) = chars.get(index) {
        if matches!(character, ' ' | '\t' | '\n' | '\r') {
            index += 1;
            continue;
        }
        if let Some(kind) = punctuation(character) {
            tokens.push(Lexed {
                token: JsonToken { kind, text: character.to_string(), at: chars.unit(index) },
                start: index,
            });
            index += 1;
            continue;
        }
        let length = [string_length, number_length, literal_length]
            .iter()
            .map(|pattern| pattern(chars, index))
            .find(|length| *length > 0)
            .unwrap_or(0);
        if length == 0 {
            return Err(format!("Unexpected character {} at {}", char_at_quoted(character), chars.place(index)));
        }
        let text: String = chars.characters.get(index..index + length).unwrap_or_default().iter().collect();
        tokens.push(Lexed { token: JsonToken { kind: TokenKind::Scalar, text, at: chars.unit(index) }, start: index });
        index += length;
    }
    Ok(tokens)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Expecting {
    Value,
    FirstValue,
    Name,
    FirstName,
    Colon,
    After,
}

/// What is expected after a token, or none when the token cannot come there.
fn next_expected(expecting: Expecting, token: &JsonToken, stack: &mut Vec<char>) -> Option<Expecting> {
    let top = stack.last().copied();
    let closes = token.kind == TokenKind::Close && if token.text == "}" { top == Some('{') } else { top == Some('[') };
    match expecting {
        Expecting::Value | Expecting::FirstValue => {
            if token.kind == TokenKind::Open {
                let open = if token.text == "{" { '{' } else { '[' };
                stack.push(open);
                return Some(if open == '{' { Expecting::FirstName } else { Expecting::FirstValue });
            }
            if expecting == Expecting::FirstValue && closes {
                stack.pop();
                return Some(Expecting::After);
            }
            (token.kind == TokenKind::Scalar).then_some(Expecting::After)
        }
        Expecting::Name | Expecting::FirstName => {
            if expecting == Expecting::FirstName && closes {
                stack.pop();
                return Some(Expecting::After);
            }
            (token.kind == TokenKind::Scalar && token.text.starts_with('"')).then_some(Expecting::Colon)
        }
        Expecting::Colon => (token.kind == TokenKind::Colon).then_some(Expecting::Value),
        Expecting::After => {
            if token.kind == TokenKind::Comma
                && let Some(top) = top
            {
                return Some(if top == '{' { Expecting::Name } else { Expecting::Value });
            }
            if !closes {
                return None;
            }
            stack.pop();
            Some(Expecting::After)
        }
    }
}

/// The tokens of a JSON text (RFC 8259), or the parser's problem: `Unexpected "}" at line 1, column 6`.
///
/// # Errors
/// The parser's problem.
#[allow(clippy::cast_precision_loss)]
pub fn json_tokens(text: &str) -> JsonRead {
    let chars = Chars::new(text);
    let lexed = lexed(&chars)?;
    let mut stack = Vec::new();
    let mut expecting = Expecting::Value;
    for each in &lexed {
        let Some(next) = next_expected(expecting, &each.token, &mut stack) else {
            return Err(format!("Unexpected {} at {}", json_quoted(&each.token.text), chars.place(each.start)));
        };
        if stack.len() > JSON_DEPTH {
            return Err(format!(
                "Nested more than {} levels at {}",
                group_thousands(JSON_DEPTH as f64),
                chars.place(each.start)
            ));
        }
        expecting = next;
    }
    if expecting != Expecting::After || !stack.is_empty() {
        return Err(format!("Unexpected end of the text at {}", chars.place(chars.characters.len())));
    }
    Ok(lexed.into_iter().map(|each| each.token).collect())
}

/// The parser's problem with a JSON text, or none when it parses.
#[must_use]
pub fn json_problem(text: &str) -> Option<String> {
    json_tokens(text).err()
}

/// The tokens indented by two spaces, one member or element a line; an empty object or array stays on its line.
#[must_use]
pub fn pretty_json(tokens: &[JsonToken]) -> String {
    let mut text = String::new();
    let mut depth: usize = 0;
    let new_line = |depth: usize| format!("\n{}", "  ".repeat(depth));
    for (index, token) in tokens.iter().enumerate() {
        let previous = index.checked_sub(1).and_then(|before| tokens.get(before));
        let next = tokens.get(index + 1);
        match token.kind {
            TokenKind::Open => {
                if next.is_some_and(|next| next.kind == TokenKind::Close) {
                    text.push_str(&token.text);
                } else {
                    depth += 1;
                    text.push_str(&token.text);
                    text.push_str(&new_line(depth));
                }
            }
            TokenKind::Close => {
                if previous.is_some_and(|previous| previous.kind == TokenKind::Open) {
                    text.push_str(&token.text);
                } else {
                    depth = depth.saturating_sub(1);
                    text.push_str(&new_line(depth));
                    text.push_str(&token.text);
                }
            }
            TokenKind::Comma => {
                text.push(',');
                text.push_str(&new_line(depth));
            }
            TokenKind::Colon => text.push_str(": "),
            TokenKind::Scalar => text.push_str(&token.text),
        }
    }
    text
}

/// The tokens with no white space between them: the compact form of a JSON text.
#[must_use]
pub fn compact_json(tokens: &[JsonToken]) -> String {
    tokens.iter().map(|token| token.text.as_str()).collect()
}

/// The bytes as text, each byte that starts no character as `�`, and each control character by `picture`.
fn units_text(units: &[ByteUnit], picture: impl Fn(u32) -> String) -> String {
    units
        .iter()
        .map(|unit| match unit {
            ByteUnit::Byte { .. } => "\u{fffd}".to_owned(),
            ByteUnit::Character { code_point, .. } => picture(*code_point),
        })
        .collect()
}

/// The picture of a control character (`␀`, `␛`, `␡`); `�` for the controls of Latin-1, which have none.
fn control_picture(code_point: u32) -> String {
    if !is_control(code_point) {
        return character_of(code_point).to_string();
    }
    if code_point <= 0x1f {
        return character_of(0x2400 + code_point).to_string();
    }
    if code_point == 0x7f { "␡".to_owned() } else { "\u{fffd}".to_owned() }
}

fn is_unit_unreadable(unit: &ByteUnit) -> bool {
    match unit {
        ByteUnit::Byte { .. } => true,
        ByteUnit::Character { code_point, .. } => is_control(*code_point),
    }
}

/// The format chosen with no choice (rules 1 to 5 of the card).
#[must_use]
pub fn decided_format(bytes: &[u8]) -> Format {
    if bytes.is_empty() {
        return Format::Text;
    }
    let units = byte_units(bytes);
    if units.iter().any(is_unit_unreadable) {
        return Format::Hex;
    }
    if bytes.len() > JSON_LIMIT {
        return Format::Text;
    }
    let text = units_text(&units, |code_point| character_of(code_point).to_string());
    let opens = text.trim_start_matches([' ', '\t', '\n', '\r']).starts_with(['{', '[']);
    if opens && json_problem(&text).is_none() { Format::Json } else { Format::Text }
}

/// The bytes as pairs of lower-case hexadecimal digits with a space between: `68 65 6c 6c 6f`.
#[must_use]
pub fn hex_pairs(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ")
}

/// Lines of 16 bytes: the offset, the bytes in two groups of 8, and the same bytes as ASCII between `|`.
#[must_use]
pub fn hex_dump(bytes: &[u8]) -> String {
    bytes
        .chunks(16)
        .enumerate()
        .map(|(index, line)| {
            let left = hex_pairs(line.get(..8.min(line.len())).unwrap_or_default());
            let right = hex_pairs(line.get(8.min(line.len())..).unwrap_or_default());
            let ascii: String =
                line.iter().map(|byte| if (0x20..0x7f).contains(byte) { char::from(*byte) } else { '.' }).collect();
            format!("{:08x}  {left:<23}  {right:<23}  |{ascii}|", index * 16)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A text on one line for a cell: a line break as `↵`, a tab as `→`, cut after 200 characters with `…`.
#[must_use]
pub fn one_line(text: &str) -> String {
    let replaced = text.replace("\r\n", "↵").replace(['\r', '\n'], "↵").replace('\t', "→");
    let characters: Vec<char> = replaced.chars().collect();
    if characters.len() > COMPACT_CHARACTERS {
        let mut cut: String = characters.get(..COMPACT_CHARACTERS).unwrap_or_default().iter().collect();
        cut.push('…');
        cut
    } else {
        replaced
    }
}

/// The first 32 bytes as pairs, then `…` and the length: `00 01 … (1,024 bytes)`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn compact_hex(bytes: &[u8]) -> String {
    if bytes.len() <= COMPACT_BYTES {
        return hex_pairs(bytes);
    }
    format!(
        "{}… ({} bytes)",
        hex_pairs(bytes.get(..COMPACT_BYTES).unwrap_or_default()),
        group_thousands(bytes.len() as f64)
    )
}

fn hex_shown(bytes: &[u8], form: Form) -> Shown {
    Shown {
        format: Format::Hex,
        text: if form == Form::Full { hex_dump(bytes) } else { compact_hex(bytes) },
        editable: form == Form::Full,
        note: None,
    }
}

fn text_shown(bytes: &[u8], form: Form) -> Shown {
    let units = byte_units(bytes);
    let invalid = units.iter().any(|unit| matches!(unit, ByteUnit::Byte { .. }));
    let controls = !invalid && units.iter().any(is_unit_unreadable);
    let text = units_text(&units, control_picture);
    let written = if form == Form::Full { text } else { one_line(&text) };
    if invalid {
        return Shown {
            format: Format::Text,
            text: written,
            editable: false,
            note: Some(format_text::NOT_UTF8.to_owned()),
        };
    }
    if controls {
        Shown { format: Format::Text, text: written, editable: false, note: Some(format_text::CONTROLS.to_owned()) }
    } else {
        Shown { format: Format::Text, text: written, editable: form == Form::Full, note: None }
    }
}

fn json_shown(bytes: &[u8], form: Form) -> Shown {
    if !is_utf8(bytes) {
        return text_shown(bytes, form);
    }
    let text = utf8_text(bytes);
    match json_tokens(&text) {
        Err(problem) => Shown { note: Some(format_text::not_json(&problem)), ..text_shown(bytes, form) },
        Ok(tokens) => Shown {
            format: Format::Json,
            text: if form == Form::Full { pretty_json(&tokens) } else { one_line(&text) },
            editable: form == Form::Full,
            note: None,
        },
    }
}

/// Feature: value.format — the bytes as shown, in the format chosen or, with no choice, the one the card's rules
/// decide; in the full form of an editor or the compact form of a cell.
#[must_use]
pub fn shown(bytes: &[u8], choice: Option<Format>, form: Form) -> Shown {
    match choice.unwrap_or_else(|| decided_format(bytes)) {
        Format::Hex => hex_shown(bytes, form),
        Format::Json => json_shown(bytes, form),
        Format::Text => text_shown(bytes, form),
    }
}

#[cfg(test)]
mod tests {
    mod value_format {
        use super::super::*;
        use crate::value::testing::{bytes, utf8};

        #[test]
        fn each_row_of_the_table_gives_its_format() {
            let table: Vec<(&str, Vec<u8>, Format)> = vec![
                ("hello", bytes("68 65 6c 6c 6f"), Format::Text),
                ("café", bytes("63 61 66 c3 a9"), Format::Text),
                ("two lines with a tab", bytes("6c 31 0a 6c 32 09 78"), Format::Text),
                ("an object", bytes("7b 22 61 22 3a 31 7d"), Format::Json),
                ("an array and a line feed", utf8("[1, 2]\n"), Format::Json),
                ("big numbers", utf8(r#"{"id":12345678901234567890,"n":1.0}"#), Format::Json),
                ("a number alone", bytes("34 32"), Format::Text),
                ("a string alone", bytes("22 68 69 22"), Format::Text),
                ("JSON that does not parse", utf8(r#"{"a":1"#), Format::Text),
                ("café in Latin-1", bytes("63 61 66 e9"), Format::Hex),
                ("a NUL", bytes("61 62 63 00"), Format::Hex),
                ("an escape character", bytes("1b 5b 33 31 6d 72 65 64"), Format::Hex),
                ("control characters", bytes("00 00 00 2a"), Format::Hex),
                ("UTF-16", bytes("ff fe 68 00 69 00"), Format::Hex),
                ("an overlong form", bytes("c0 af"), Format::Hex),
                ("a character cut short", bytes("e2 82"), Format::Hex),
                ("gzip", bytes("1f 8b 08 00"), Format::Hex),
                ("MessagePack", bytes("82 a1 61 01"), Format::Hex),
                ("a serialized Java object", bytes("ac ed 00 05"), Format::Hex),
            ];
            for (name, value, format) in table {
                assert_eq!(decided_format(&value), format, "{name}");
            }
        }

        #[test]
        fn shows_an_object_as_json_on_three_lines_and_text_and_tab_as_they_are() {
            assert_eq!(shown(&bytes("7b 22 61 22 3a 31 7d"), None, Form::Full).text, "{\n  \"a\": 1\n}");
            assert_eq!(shown(&bytes("6c 31 0a 6c 32 09 78"), None, Form::Full).text, "l1\nl2\tx");
        }

        #[test]
        fn the_16_bytes_of_the_example_give_exactly_the_line_shown() {
            assert_eq!(
                hex_dump(&bytes("de ad be ef 00 01 02 03 68 65 6c 6c 6f 0a ff fe")),
                "00000000  de ad be ef 00 01 02 03  68 65 6c 6c 6f 0a ff fe  |........hello...|"
            );
        }

        #[test]
        fn keeps_big_numbers_and_numbers_as_written() {
            let text = shown(&utf8(r#"{"id":12345678901234567890,"n":1.0}"#), Some(Format::Json), Form::Full).text;
            assert!(text.contains(r#""id": 12345678901234567890"#));
            assert!(text.contains(r#""n": 1.0"#));
            assert!(!text.contains("12345678901234567000"));
        }

        #[test]
        fn keeps_both_members_of_the_same_name() {
            assert_eq!(
                shown(&utf8(r#"{"a":1,"a":2}"#), Some(Format::Json), Form::Full).text,
                "{\n  \"a\": 1,\n  \"a\": 2\n}"
            );
        }

        #[test]
        fn shows_hex_on_hello_as_pairs_and_text_on_bytes_that_are_not_utf_8_read_only_with_a_note() {
            assert!(shown(&utf8("hello"), Some(Format::Hex), Form::Full).text.contains("68 65 6c 6c 6f"));
            let text = shown(&bytes("63 61 66 e9"), Some(Format::Text), Form::Full);
            assert_eq!(text.text, "caf\u{fffd}");
            assert!(!text.editable);
            assert!(text.note.unwrap_or_default().contains("UTF-8"));
        }

        #[test]
        fn shows_json_chosen_on_hello_as_text_with_a_note_that_starts_with_not_json() {
            let json = shown(&utf8("hello"), Some(Format::Json), Form::Full);
            assert_eq!(json.text, "hello");
            assert!(json.note.unwrap_or_default().starts_with("Not JSON:"));
        }

        #[test]
        fn cuts_a_long_text_in_a_cell_at_200_characters_and_a_long_value_that_is_not_text_at_32_pairs() {
            let text = shown(&utf8(&"a".repeat(500)), None, Form::Compact).text;
            assert_eq!(text, format!("{}…", "a".repeat(200)));
            let binary = shown(&[0xff; 1024], None, Form::Compact).text;
            assert_eq!(binary, format!("{}… (1,024 bytes)", vec!["ff"; 32].join(" ")));
        }

        #[test]
        fn shows_a_text_of_2_mb_that_is_valid_json_as_text_until_json_is_chosen() {
            let big = utf8(&format!("[{}1]", "1,".repeat(1_048_576)));
            assert_eq!(decided_format(&big), Format::Text);
            assert_eq!(shown(&big, Some(Format::Json), Form::Full).format, Format::Json);
        }

        #[test]
        fn says_where_json_stops_in_utf_16_columns() {
            assert_eq!(json_problem(r#"{"a":}"#).as_deref(), Some(r#"Unexpected "}" at line 1, column 6"#));
            assert_eq!(
                json_problem("[1,\n 😀]").as_deref(),
                Some(r#"Unexpected character "\ud83d" at line 2, column 2"#)
            );
            assert_eq!(json_problem("[1,\n \"😀\"").as_deref(), Some("Unexpected end of the text at line 2, column 6"));
            assert_eq!(json_problem("[1.]").as_deref(), Some(r#"Unexpected character "." at line 1, column 3"#));
        }
    }
}
