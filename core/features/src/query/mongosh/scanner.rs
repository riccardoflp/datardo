//! Ported from `src/features/query/mongosh/scanner.ts`
//! The lowest level of reading mongosh syntax: where the reader is in the text, spaces and comments, strings, numbers,
//! regular expressions and words. Nothing here evaluates anything (R9.1): each piece is read character by character.
//!
//! As in JavaScript, the text is read one UTF-16 code unit at a time, and the offsets are counted in code units: a
//! character beyond the Basic Multilingual Plane is two of them, which is how the window counts its columns.

use crate::query::mongosh::ejson::{double, int32, int64, radix_to_f64, regex};
use crate::query::text;
use datardo_shared::json::Json;
use datardo_shared::text_units::is_js_space;
use std::fmt;

/// Where the reader is, and what a value made from nothing needs: the time and new ids.
pub struct Cursor<'a> {
    /// The text, as UTF-16 code units.
    pub text: Vec<u16>,
    /// The offset of the reader, in code units.
    pub at: usize,
    /// How deep the reader is in arrays and objects.
    pub depth: usize,
    /// The time, for `ISODate()` and `new Date()`, in milliseconds since 1970.
    pub now: f64,
    /// The maker of new ids, for `ObjectId()`.
    pub new_id: &'a dyn Fn() -> String,
}

impl<'a> Cursor<'a> {
    /// A reader at the start of a text.
    #[must_use]
    pub fn new(source: &str, now: f64, new_id: &'a dyn Fn() -> String) -> Self {
        Self { text: source.encode_utf16().collect(), at: 0, depth: 0, now, new_id }
    }
}

/// A text that cannot be read, at the offset of its first character that cannot.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SyntaxProblem {
    /// Why.
    pub message: String,
    /// Where the problem is, from 0, in UTF-16 code units.
    pub offset: usize,
}

impl fmt::Display for SyntaxProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SyntaxProblem {}

/// What reading gives: the value, or the problem that stopped it.
pub type Scanned<T> = Result<T, SyntaxProblem>;

/// Stops reading with a message, at the reader's place.
///
/// # Errors
/// Always: the problem.
pub fn fail<T>(cursor: &Cursor<'_>, message: impl Into<String>) -> Scanned<T> {
    fail_at(message, cursor.at)
}

/// Stops reading with a message, at an offset.
///
/// # Errors
/// Always: the problem.
pub fn fail_at<T>(message: impl Into<String>, at: usize) -> Scanned<T> {
    Err(SyntaxProblem { message: message.into(), offset: at })
}

/// The code unit at the reader's place, or a later one; `None` at the end.
#[must_use]
pub fn peek(cursor: &Cursor<'_>, ahead: usize) -> Option<u16> {
    cursor.text.get(cursor.at + ahead).copied()
}

/// Whether a code unit is a character.
#[must_use]
pub fn is(unit: Option<u16>, character: char) -> bool {
    unit.is_some_and(|unit| u32::from(unit) == u32::from(character))
}

/// Whether a code unit is one of the characters of a text.
#[must_use]
pub fn is_one_of(unit: Option<u16>, characters: &str) -> bool {
    characters.chars().any(|character| is(unit, character))
}

/// Whether a code unit is an ASCII digit.
#[must_use]
pub fn is_digit(unit: Option<u16>) -> bool {
    unit.is_some_and(|unit| (u16::from(b'0')..=u16::from(b'9')).contains(&unit))
}

/// `Unexpected "x".` for the code unit at the reader's place (`Unexpected "".` at the end).
#[must_use]
pub fn unexpected_here(cursor: &Cursor<'_>) -> String {
    text::parse::unexpected_units(peek(cursor, 0).as_slice())
}

fn is_space(unit: Option<u16>) -> bool {
    unit.and_then(|unit| char::from_u32(u32::from(unit))).is_some_and(is_js_space)
}

fn index_of(cursor: &Cursor<'_>, wanted: &[u16], from: usize) -> Option<usize> {
    let rest = cursor.text.get(from..)?;
    rest.windows(wanted.len()).position(|window| window == wanted).map(|found| found + from)
}

/// Skips spaces, line ends and comments.
///
/// # Errors
/// A comment that does not close.
pub fn skip_space(cursor: &mut Cursor<'_>) -> Scanned<()> {
    loop {
        let character = peek(cursor, 0);
        if is_space(character) {
            cursor.at += 1;
        } else if is(character, '/') && is(peek(cursor, 1), '/') {
            cursor.at = index_of(cursor, &[u16::from(b'\n')], cursor.at).unwrap_or(cursor.text.len());
        } else if is(character, '/') && is(peek(cursor, 1), '*') {
            let Some(end) = index_of(cursor, &[u16::from(b'*'), u16::from(b'/')], cursor.at + 2) else {
                return fail(cursor, text::parse::OPEN_COMMENT);
            };
            cursor.at = end + 2;
        } else {
            return Ok(());
        }
    }
}

fn in_table(table: &[u16], unit: u16) -> bool {
    table.as_chunks::<2>().0.iter().any(|[low, high]| (*low..=*high).contains(&unit))
}

/// Whether a code unit can start a word: a letter, `_` or `$`.
#[must_use]
pub fn is_word_start(unit: Option<u16>) -> bool {
    is(unit, '_') || is(unit, '$') || unit.is_some_and(|unit| in_table(LETTERS, unit))
}

fn is_word_part(unit: Option<u16>) -> bool {
    is_word_start(unit) || unit.is_some_and(|unit| in_table(NUMBERS, unit))
}

/// Reads a word: letters, digits, `_` and `$`.
#[must_use]
pub fn read_word(cursor: &mut Cursor<'_>) -> String {
    let start = cursor.at;
    while is_word_part(peek(cursor, 0)) {
        cursor.at += 1;
    }
    String::from_utf16_lossy(cursor.text.get(start..cursor.at).unwrap_or_default())
}

fn simple_escape(unit: u16) -> Option<u16> {
    let escaped = match char::from_u32(u32::from(unit))? {
        'b' => '\u{8}',
        'f' => '\u{c}',
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'v' => '\u{b}',
        _ => return None,
    };
    u16::try_from(u32::from(escaped)).ok()
}

fn hex_escape(cursor: &mut Cursor<'_>, length: usize) -> Scanned<u16> {
    let end = (cursor.at + length).min(cursor.text.len());
    let digits = cursor.text.get(cursor.at.min(end)..end).unwrap_or_default();
    let digits = String::from_utf16_lossy(digits);
    if digits.len() != length || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return fail(cursor, text::parse::BAD_ESCAPE);
    }
    cursor.at += length;
    match u16::from_str_radix(&digits, 16) {
        Ok(unit) => Ok(unit),
        Err(_) => fail(cursor, text::parse::BAD_ESCAPE),
    }
}

fn escaped(cursor: &mut Cursor<'_>, value: &mut Vec<u16>) -> Scanned<()> {
    let character = peek(cursor, 0);
    cursor.at += 1;
    if is(character, 'x') {
        value.push(hex_escape(cursor, 2)?);
    } else if is(character, 'u') {
        value.push(hex_escape(cursor, 4)?);
    } else if is(character, '0') && !is_digit(peek(cursor, 0)) {
        value.push(0);
    } else if is(character, '\r') && is(peek(cursor, 0), '\n') {
        cursor.at += 1;
    } else if let Some(unit) = character
        && !is_one_of(character, "\n\r\u{2028}\u{2029}")
    {
        value.push(simple_escape(unit).unwrap_or(unit));
    }
    Ok(())
}

/// Reads a string in double or single quotes, with JSON5's escapes; it must close on its line.
///
/// # Errors
/// A string that does not close on its line, an escape that is not one.
pub fn read_string(cursor: &mut Cursor<'_>) -> Scanned<String> {
    let quote = peek(cursor, 0);
    let start = cursor.at;
    cursor.at += 1;
    let mut value: Vec<u16> = Vec::new();
    loop {
        let character = peek(cursor, 0);
        let Some(unit) = character.filter(|_| !is(character, '\n') && !is(character, '\r')) else {
            let at = if character.is_none() { cursor.at } else { start };
            return fail_at(text::parse::OPEN_STRING, at);
        };
        cursor.at += 1;
        if character == quote {
            return Ok(String::from_utf16_lossy(&value));
        }
        if is(character, '\\') {
            escaped(cursor, &mut value)?;
        } else {
            value.push(unit);
        }
    }
}

/// The length of the number that starts at an offset, as `[+-]?(?:0[xX][0-9a-fA-F]+|Infinity|NaN|(?:\d+\.?\d*|\.\d+)
/// (?:[eE][+-]?\d+)?)` matches there.
fn number_length(units: &[u16], from: usize) -> Option<usize> {
    let at = |index: usize| units.get(index).copied();
    let run = |index: usize, test: fn(u8) -> bool| {
        units.get(index..).unwrap_or_default().iter().take_while(|unit| u8::try_from(**unit).is_ok_and(test)).count()
    };
    let starts_with = |index: usize, word: &str| {
        word.encode_utf16().enumerate().all(|(offset, unit)| at(index + offset) == Some(unit))
    };
    let mut index = from + usize::from(is_one_of(at(from), "+-"));
    if is(at(index), '0') && is_one_of(at(index + 1), "xX") {
        let digits = run(index + 2, |byte| byte.is_ascii_hexdigit());
        if digits > 0 {
            return Some(index + 2 + digits - from);
        }
    }
    for word in ["Infinity", "NaN"] {
        if starts_with(index, word) {
            return Some(index + word.len() - from);
        }
    }
    let whole = run(index, |byte| byte.is_ascii_digit());
    if whole > 0 {
        index += whole;
        if is(at(index), '.') {
            index += 1 + run(index + 1, |byte| byte.is_ascii_digit());
        }
    } else if is(at(index), '.') && is_digit(at(index + 1)) {
        index += 1 + run(index + 1, |byte| byte.is_ascii_digit());
    } else {
        return None;
    }
    if is_one_of(at(index), "eE") {
        let sign = usize::from(is_one_of(at(index + 1), "+-"));
        let digits = run(index + 1 + sign, |byte| byte.is_ascii_digit());
        if digits > 0 {
            index += 1 + sign + digits;
        }
    }
    Some(index - from)
}

/// The number as written, without reading it: `-5`, `0x1F`, `1e3`, `.5`.
///
/// # Errors
/// No number starts at the reader's place.
pub fn read_number_text(cursor: &mut Cursor<'_>) -> Scanned<String> {
    let Some(length) = number_length(&cursor.text, cursor.at) else {
        return fail(cursor, unexpected_here(cursor));
    };
    let written = String::from_utf16_lossy(cursor.text.get(cursor.at..cursor.at + length).unwrap_or_default());
    cursor.at += length;
    Ok(written)
}

/// A whole number of any size, as a JavaScript `bigint` holds it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WholeNumber {
    /// Its value, when within the 128 bits that hold every range of BSON; `None` beyond.
    pub exact: Option<i128>,
    /// The nearest double, as `Number(bigint)` gives it.
    pub number: f64,
}

impl WholeNumber {
    /// Whether it is from `low` to `high`.
    #[must_use]
    pub fn within(&self, low: i128, high: i128) -> bool {
        self.exact.is_some_and(|value| (low..=high).contains(&value))
    }
}

/// The smallest and largest `Int32` and `Int64`.
const INT32_RANGE: (i128, i128) = (-2_147_483_648, 2_147_483_647);
const INT64_RANGE: (i128, i128) = (-9_223_372_036_854_775_808, 9_223_372_036_854_775_807);

/// The whole number a text of digits or of `0x…` stands for, or `None` when it has a fraction or an exponent.
#[must_use]
pub fn whole_number(written: &str) -> Option<WholeNumber> {
    let negative = written.starts_with('-');
    let unsigned = written.strip_prefix(['+', '-']).unwrap_or(written);
    let hex = unsigned.strip_prefix("0x").or_else(|| unsigned.strip_prefix("0X"));
    let (exact, number) = match hex {
        Some(digits) if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            (i128::from_str_radix(digits, 16).ok(), radix_to_f64(digits, 4)?)
        }
        _ if !unsigned.is_empty() && unsigned.bytes().all(|byte| byte.is_ascii_digit()) => {
            (unsigned.parse::<i128>().ok(), unsigned.parse::<f64>().ok()?)
        }
        _ => return None,
    };
    Some(if negative {
        WholeNumber { exact: exact.map(|value| -value), number: if number == 0.0 { 0.0 } else { -number } }
    } else {
        WholeNumber { exact, number }
    })
}

/// A number by how it is written: digits alone are an `Int32`, then an `Int64`, then a `Double`.
#[must_use]
pub fn number_value(written: &str) -> Json {
    let Some(whole) = whole_number(written) else {
        let unsigned = written.strip_prefix('+').unwrap_or(written);
        return Json::Object(double(crate::query::mongosh::ejson::js_string_to_number(unsigned)));
    };
    match whole.exact {
        Some(value) if whole.within(INT32_RANGE.0, INT32_RANGE.1) =>
        {
            #[allow(clippy::cast_precision_loss)]
            Json::Object(int32(value as f64))
        }
        Some(value) if whole.within(INT64_RANGE.0, INT64_RANGE.1) => Json::Object(int64(&value.to_string())),
        _ => Json::Object(double(whole.number)),
    }
}

/// Whether a whole number fits 32 bits, or 64 bits.
#[must_use]
pub fn fits_int(value: &WholeNumber, bits: u32) -> bool {
    let (low, high) = if bits == 32 { INT32_RANGE } else { INT64_RANGE };
    value.within(low, high)
}

fn regex_class(cursor: &mut Cursor<'_>, part: &mut Vec<u16>) -> Scanned<()> {
    loop {
        let character = peek(cursor, 0);
        let Some(unit) = character.filter(|_| !is(character, '\n')) else {
            return fail(cursor, text::parse::OPEN_REGEX);
        };
        cursor.at += 1;
        part.push(unit);
        if is(character, '\\') {
            if let Some(next) = peek(cursor, 0) {
                part.push(next);
            }
            cursor.at += 1;
        } else if is(character, ']') {
            return Ok(());
        }
    }
}

/// The options kept from the letters after a regular expression: `i`, `m`, `s`, `x`, `u`, once each, in order.
#[must_use]
pub fn regex_options(letters: &str) -> String {
    let mut kept: Vec<char> = letters.chars().filter(|letter| "imsxu".contains(*letter)).collect();
    kept.sort_unstable();
    kept.dedup();
    kept.into_iter().collect()
}

/// Reads `/pattern/options` on one line; `\/` in the pattern is a slash.
///
/// # Errors
/// A regular expression that does not close on its line.
pub fn read_regex(cursor: &mut Cursor<'_>) -> Scanned<Json> {
    cursor.at += 1;
    let mut pattern: Vec<u16> = Vec::new();
    loop {
        let character = peek(cursor, 0);
        let Some(unit) = character.filter(|_| !is_one_of(character, "\n\r")) else {
            return fail(cursor, text::parse::OPEN_REGEX);
        };
        cursor.at += 1;
        if is(character, '/') {
            break;
        }
        if is(character, '\\') {
            let next = peek(cursor, 0);
            let Some(next_unit) = next.filter(|_| !is_one_of(next, "\n\r")) else {
                return fail(cursor, text::parse::OPEN_REGEX);
            };
            cursor.at += 1;
            if !is(next, '/') {
                pattern.push(u16::from(b'\\'));
            }
            pattern.push(next_unit);
        } else {
            pattern.push(unit);
            if is(character, '[') {
                regex_class(cursor, &mut pattern)?;
            }
        }
    }
    let start = cursor.at;
    while peek(cursor, 0).is_some_and(|unit| u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphabetic())) {
        cursor.at += 1;
    }
    let letters = String::from_utf16_lossy(cursor.text.get(start..cursor.at).unwrap_or_default());
    Ok(Json::Object(regex(&String::from_utf16_lossy(&pattern), &regex_options(&letters))))
}

/// The code units JavaScript's `\p{L}` matches, as pairs of the first and the last of each range (from Node's own
/// tables, so that a word is what the TypeScript read).
#[rustfmt::skip]
const LETTERS: &[u16] = &[
    0x0041, 0x005A, 0x0061, 0x007A, 0x00AA, 0x00AA, 0x00B5, 0x00B5, 0x00BA, 0x00BA, 0x00C0, 0x00D6, 0x00D8, 0x00F6,
    0x00F8, 0x02C1, 0x02C6, 0x02D1, 0x02E0, 0x02E4, 0x02EC, 0x02EC, 0x02EE, 0x02EE, 0x0370, 0x0374, 0x0376, 0x0377,
    0x037A, 0x037D, 0x037F, 0x037F, 0x0386, 0x0386, 0x0388, 0x038A, 0x038C, 0x038C, 0x038E, 0x03A1, 0x03A3, 0x03F5,
    0x03F7, 0x0481, 0x048A, 0x052F, 0x0531, 0x0556, 0x0559, 0x0559, 0x0560, 0x0588, 0x05D0, 0x05EA, 0x05EF, 0x05F2,
    0x0620, 0x064A, 0x066E, 0x066F, 0x0671, 0x06D3, 0x06D5, 0x06D5, 0x06E5, 0x06E6, 0x06EE, 0x06EF, 0x06FA, 0x06FC,
    0x06FF, 0x06FF, 0x0710, 0x0710, 0x0712, 0x072F, 0x074D, 0x07A5, 0x07B1, 0x07B1, 0x07CA, 0x07EA, 0x07F4, 0x07F5,
    0x07FA, 0x07FA, 0x0800, 0x0815, 0x081A, 0x081A, 0x0824, 0x0824, 0x0828, 0x0828, 0x0840, 0x0858, 0x0860, 0x086A,
    0x0870, 0x0887, 0x0889, 0x088F, 0x08A0, 0x08C9, 0x0904, 0x0939, 0x093D, 0x093D, 0x0950, 0x0950, 0x0958, 0x0961,
    0x0971, 0x0980, 0x0985, 0x098C, 0x098F, 0x0990, 0x0993, 0x09A8, 0x09AA, 0x09B0, 0x09B2, 0x09B2, 0x09B6, 0x09B9,
    0x09BD, 0x09BD, 0x09CE, 0x09CE, 0x09DC, 0x09DD, 0x09DF, 0x09E1, 0x09F0, 0x09F1, 0x09FC, 0x09FC, 0x0A05, 0x0A0A,
    0x0A0F, 0x0A10, 0x0A13, 0x0A28, 0x0A2A, 0x0A30, 0x0A32, 0x0A33, 0x0A35, 0x0A36, 0x0A38, 0x0A39, 0x0A59, 0x0A5C,
    0x0A5E, 0x0A5E, 0x0A72, 0x0A74, 0x0A85, 0x0A8D, 0x0A8F, 0x0A91, 0x0A93, 0x0AA8, 0x0AAA, 0x0AB0, 0x0AB2, 0x0AB3,
    0x0AB5, 0x0AB9, 0x0ABD, 0x0ABD, 0x0AD0, 0x0AD0, 0x0AE0, 0x0AE1, 0x0AF9, 0x0AF9, 0x0B05, 0x0B0C, 0x0B0F, 0x0B10,
    0x0B13, 0x0B28, 0x0B2A, 0x0B30, 0x0B32, 0x0B33, 0x0B35, 0x0B39, 0x0B3D, 0x0B3D, 0x0B5C, 0x0B5D, 0x0B5F, 0x0B61,
    0x0B71, 0x0B71, 0x0B83, 0x0B83, 0x0B85, 0x0B8A, 0x0B8E, 0x0B90, 0x0B92, 0x0B95, 0x0B99, 0x0B9A, 0x0B9C, 0x0B9C,
    0x0B9E, 0x0B9F, 0x0BA3, 0x0BA4, 0x0BA8, 0x0BAA, 0x0BAE, 0x0BB9, 0x0BD0, 0x0BD0, 0x0C05, 0x0C0C, 0x0C0E, 0x0C10,
    0x0C12, 0x0C28, 0x0C2A, 0x0C39, 0x0C3D, 0x0C3D, 0x0C58, 0x0C5A, 0x0C5C, 0x0C5D, 0x0C60, 0x0C61, 0x0C80, 0x0C80,
    0x0C85, 0x0C8C, 0x0C8E, 0x0C90, 0x0C92, 0x0CA8, 0x0CAA, 0x0CB3, 0x0CB5, 0x0CB9, 0x0CBD, 0x0CBD, 0x0CDC, 0x0CDE,
    0x0CE0, 0x0CE1, 0x0CF1, 0x0CF2, 0x0D04, 0x0D0C, 0x0D0E, 0x0D10, 0x0D12, 0x0D3A, 0x0D3D, 0x0D3D, 0x0D4E, 0x0D4E,
    0x0D54, 0x0D56, 0x0D5F, 0x0D61, 0x0D7A, 0x0D7F, 0x0D85, 0x0D96, 0x0D9A, 0x0DB1, 0x0DB3, 0x0DBB, 0x0DBD, 0x0DBD,
    0x0DC0, 0x0DC6, 0x0E01, 0x0E30, 0x0E32, 0x0E33, 0x0E40, 0x0E46, 0x0E81, 0x0E82, 0x0E84, 0x0E84, 0x0E86, 0x0E8A,
    0x0E8C, 0x0EA3, 0x0EA5, 0x0EA5, 0x0EA7, 0x0EB0, 0x0EB2, 0x0EB3, 0x0EBD, 0x0EBD, 0x0EC0, 0x0EC4, 0x0EC6, 0x0EC6,
    0x0EDC, 0x0EDF, 0x0F00, 0x0F00, 0x0F40, 0x0F47, 0x0F49, 0x0F6C, 0x0F88, 0x0F8C, 0x1000, 0x102A, 0x103F, 0x103F,
    0x1050, 0x1055, 0x105A, 0x105D, 0x1061, 0x1061, 0x1065, 0x1066, 0x106E, 0x1070, 0x1075, 0x1081, 0x108E, 0x108E,
    0x10A0, 0x10C5, 0x10C7, 0x10C7, 0x10CD, 0x10CD, 0x10D0, 0x10FA, 0x10FC, 0x1248, 0x124A, 0x124D, 0x1250, 0x1256,
    0x1258, 0x1258, 0x125A, 0x125D, 0x1260, 0x1288, 0x128A, 0x128D, 0x1290, 0x12B0, 0x12B2, 0x12B5, 0x12B8, 0x12BE,
    0x12C0, 0x12C0, 0x12C2, 0x12C5, 0x12C8, 0x12D6, 0x12D8, 0x1310, 0x1312, 0x1315, 0x1318, 0x135A, 0x1380, 0x138F,
    0x13A0, 0x13F5, 0x13F8, 0x13FD, 0x1401, 0x166C, 0x166F, 0x167F, 0x1681, 0x169A, 0x16A0, 0x16EA, 0x16F1, 0x16F8,
    0x1700, 0x1711, 0x171F, 0x1731, 0x1740, 0x1751, 0x1760, 0x176C, 0x176E, 0x1770, 0x1780, 0x17B3, 0x17D7, 0x17D7,
    0x17DC, 0x17DC, 0x1820, 0x1878, 0x1880, 0x1884, 0x1887, 0x18A8, 0x18AA, 0x18AA, 0x18B0, 0x18F5, 0x1900, 0x191E,
    0x1950, 0x196D, 0x1970, 0x1974, 0x1980, 0x19AB, 0x19B0, 0x19C9, 0x1A00, 0x1A16, 0x1A20, 0x1A54, 0x1AA7, 0x1AA7,
    0x1B05, 0x1B33, 0x1B45, 0x1B4C, 0x1B83, 0x1BA0, 0x1BAE, 0x1BAF, 0x1BBA, 0x1BE5, 0x1C00, 0x1C23, 0x1C4D, 0x1C4F,
    0x1C5A, 0x1C7D, 0x1C80, 0x1C8A, 0x1C90, 0x1CBA, 0x1CBD, 0x1CBF, 0x1CE9, 0x1CEC, 0x1CEE, 0x1CF3, 0x1CF5, 0x1CF6,
    0x1CFA, 0x1CFA, 0x1D00, 0x1DBF, 0x1E00, 0x1F15, 0x1F18, 0x1F1D, 0x1F20, 0x1F45, 0x1F48, 0x1F4D, 0x1F50, 0x1F57,
    0x1F59, 0x1F59, 0x1F5B, 0x1F5B, 0x1F5D, 0x1F5D, 0x1F5F, 0x1F7D, 0x1F80, 0x1FB4, 0x1FB6, 0x1FBC, 0x1FBE, 0x1FBE,
    0x1FC2, 0x1FC4, 0x1FC6, 0x1FCC, 0x1FD0, 0x1FD3, 0x1FD6, 0x1FDB, 0x1FE0, 0x1FEC, 0x1FF2, 0x1FF4, 0x1FF6, 0x1FFC,
    0x2071, 0x2071, 0x207F, 0x207F, 0x2090, 0x209C, 0x2102, 0x2102, 0x2107, 0x2107, 0x210A, 0x2113, 0x2115, 0x2115,
    0x2119, 0x211D, 0x2124, 0x2124, 0x2126, 0x2126, 0x2128, 0x2128, 0x212A, 0x212D, 0x212F, 0x2139, 0x213C, 0x213F,
    0x2145, 0x2149, 0x214E, 0x214E, 0x2183, 0x2184, 0x2C00, 0x2CE4, 0x2CEB, 0x2CEE, 0x2CF2, 0x2CF3, 0x2D00, 0x2D25,
    0x2D27, 0x2D27, 0x2D2D, 0x2D2D, 0x2D30, 0x2D67, 0x2D6F, 0x2D6F, 0x2D80, 0x2D96, 0x2DA0, 0x2DA6, 0x2DA8, 0x2DAE,
    0x2DB0, 0x2DB6, 0x2DB8, 0x2DBE, 0x2DC0, 0x2DC6, 0x2DC8, 0x2DCE, 0x2DD0, 0x2DD6, 0x2DD8, 0x2DDE, 0x2E2F, 0x2E2F,
    0x3005, 0x3006, 0x3031, 0x3035, 0x303B, 0x303C, 0x3041, 0x3096, 0x309D, 0x309F, 0x30A1, 0x30FA, 0x30FC, 0x30FF,
    0x3105, 0x312F, 0x3131, 0x318E, 0x31A0, 0x31BF, 0x31F0, 0x31FF, 0x3400, 0x4DBF, 0x4E00, 0xA48C, 0xA4D0, 0xA4FD,
    0xA500, 0xA60C, 0xA610, 0xA61F, 0xA62A, 0xA62B, 0xA640, 0xA66E, 0xA67F, 0xA69D, 0xA6A0, 0xA6E5, 0xA717, 0xA71F,
    0xA722, 0xA788, 0xA78B, 0xA7DC, 0xA7F1, 0xA801, 0xA803, 0xA805, 0xA807, 0xA80A, 0xA80C, 0xA822, 0xA840, 0xA873,
    0xA882, 0xA8B3, 0xA8F2, 0xA8F7, 0xA8FB, 0xA8FB, 0xA8FD, 0xA8FE, 0xA90A, 0xA925, 0xA930, 0xA946, 0xA960, 0xA97C,
    0xA984, 0xA9B2, 0xA9CF, 0xA9CF, 0xA9E0, 0xA9E4, 0xA9E6, 0xA9EF, 0xA9FA, 0xA9FE, 0xAA00, 0xAA28, 0xAA40, 0xAA42,
    0xAA44, 0xAA4B, 0xAA60, 0xAA76, 0xAA7A, 0xAA7A, 0xAA7E, 0xAAAF, 0xAAB1, 0xAAB1, 0xAAB5, 0xAAB6, 0xAAB9, 0xAABD,
    0xAAC0, 0xAAC0, 0xAAC2, 0xAAC2, 0xAADB, 0xAADD, 0xAAE0, 0xAAEA, 0xAAF2, 0xAAF4, 0xAB01, 0xAB06, 0xAB09, 0xAB0E,
    0xAB11, 0xAB16, 0xAB20, 0xAB26, 0xAB28, 0xAB2E, 0xAB30, 0xAB5A, 0xAB5C, 0xAB69, 0xAB70, 0xABE2, 0xAC00, 0xD7A3,
    0xD7B0, 0xD7C6, 0xD7CB, 0xD7FB, 0xF900, 0xFA6D, 0xFA70, 0xFAD9, 0xFB00, 0xFB06, 0xFB13, 0xFB17, 0xFB1D, 0xFB1D,
    0xFB1F, 0xFB28, 0xFB2A, 0xFB36, 0xFB38, 0xFB3C, 0xFB3E, 0xFB3E, 0xFB40, 0xFB41, 0xFB43, 0xFB44, 0xFB46, 0xFBB1,
    0xFBD3, 0xFD3D, 0xFD50, 0xFD8F, 0xFD92, 0xFDC7, 0xFDF0, 0xFDFB, 0xFE70, 0xFE74, 0xFE76, 0xFEFC, 0xFF21, 0xFF3A,
    0xFF41, 0xFF5A, 0xFF66, 0xFFBE, 0xFFC2, 0xFFC7, 0xFFCA, 0xFFCF, 0xFFD2, 0xFFD7, 0xFFDA, 0xFFDC,
];

/// The code units JavaScript's `\p{N}` matches, as pairs of the first and the last of each range.
#[rustfmt::skip]
const NUMBERS: &[u16] = &[
    0x0030, 0x0039, 0x00B2, 0x00B3, 0x00B9, 0x00B9, 0x00BC, 0x00BE, 0x0660, 0x0669, 0x06F0, 0x06F9, 0x07C0, 0x07C9,
    0x0966, 0x096F, 0x09E6, 0x09EF, 0x09F4, 0x09F9, 0x0A66, 0x0A6F, 0x0AE6, 0x0AEF, 0x0B66, 0x0B6F, 0x0B72, 0x0B77,
    0x0BE6, 0x0BF2, 0x0C66, 0x0C6F, 0x0C78, 0x0C7E, 0x0CE6, 0x0CEF, 0x0D58, 0x0D5E, 0x0D66, 0x0D78, 0x0DE6, 0x0DEF,
    0x0E50, 0x0E59, 0x0ED0, 0x0ED9, 0x0F20, 0x0F33, 0x1040, 0x1049, 0x1090, 0x1099, 0x1369, 0x137C, 0x16EE, 0x16F0,
    0x17E0, 0x17E9, 0x17F0, 0x17F9, 0x1810, 0x1819, 0x1946, 0x194F, 0x19D0, 0x19DA, 0x1A80, 0x1A89, 0x1A90, 0x1A99,
    0x1B50, 0x1B59, 0x1BB0, 0x1BB9, 0x1C40, 0x1C49, 0x1C50, 0x1C59, 0x2070, 0x2070, 0x2074, 0x2079, 0x2080, 0x2089,
    0x2150, 0x2182, 0x2185, 0x2189, 0x2460, 0x249B, 0x24EA, 0x24FF, 0x2776, 0x2793, 0x2CFD, 0x2CFD, 0x3007, 0x3007,
    0x3021, 0x3029, 0x3038, 0x303A, 0x3192, 0x3195, 0x3220, 0x3229, 0x3248, 0x324F, 0x3251, 0x325F, 0x3280, 0x3289,
    0x32B1, 0x32BF, 0xA620, 0xA629, 0xA6E6, 0xA6EF, 0xA830, 0xA835, 0xA8D0, 0xA8D9, 0xA900, 0xA909, 0xA9D0, 0xA9D9,
    0xA9F0, 0xA9F9, 0xAA50, 0xAA59, 0xABF0, 0xABF9, 0xFF10, 0xFF19,
];
