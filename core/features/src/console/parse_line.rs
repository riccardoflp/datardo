//! Ported from `src/features/console/parse-line.ts`
//! Feature: console.parse-line
//!
//! Turns the line the user typed into the arguments the server receives, with the quoting rules of `redis-cli`
//! (`sdssplitargs` in Redis's `sds.c`), so that a line copied from a terminal or from Redis's documentation means the
//! same in Datardo. Text is encoded as UTF-8; `\xNN` inside double quotes is the only way to write a byte that is not
//! text. Positions are in UTF-16 code units, as in the TypeScript.

use super::text;
use super::types::CommandArguments;
use datardo_shared::json::Bytes;
use serde::{Deserialize, Serialize};

/// Where an argument is in the line: from `start` to `end` (excluded), in UTF-16 code units.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ArgumentSpan {
    /// Where it starts.
    pub start: usize,
    /// Where it ends, excluded.
    pub end: usize,
}

/// What a line reads as: its arguments with where each is, or why it cannot be read and at which column (from 1).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ReadLine {
    /// The arguments.
    Arguments {
        /// The arguments, the name first.
        arguments: CommandArguments,
        /// Where each is.
        spans: Vec<ArgumentSpan>,
    },
    /// Why it cannot be read.
    Invalid {
        /// The column, from 1.
        column: usize,
        /// The message.
        message: String,
    },
}

/// Why a line cannot be read.
struct Invalid {
    column: usize,
    message: String,
}

/// The bytes of one argument, gathered from text and from bytes written as `\xNN`.
#[derive(Default)]
struct ArgumentBytes {
    bytes: Vec<u8>,
    pending: Vec<u16>,
}

impl ArgumentBytes {
    fn add_text(&mut self, units: &[u16]) {
        self.pending.extend_from_slice(units);
    }

    fn add_byte(&mut self, byte: u8) {
        self.flush();
        self.bytes.push(byte);
    }

    fn finish(mut self) -> Vec<u8> {
        self.flush();
        self.bytes
    }

    /// The text gathered, as `TextEncoder` encodes it: a lone surrogate becomes U+FFFD.
    fn flush(&mut self) {
        if !self.pending.is_empty() {
            self.bytes.extend_from_slice(String::from_utf16_lossy(&self.pending).as_bytes());
            self.pending.clear();
        }
    }
}

const QUOTE: u16 = b'"' as u16;
const APOSTROPHE: u16 = b'\'' as u16;
const BACKSLASH: u16 = b'\\' as u16;

fn escape(unit: u16) -> Option<u16> {
    match u8::try_from(unit).ok()? {
        b'n' => Some(u16::from(b'\n')),
        b'r' => Some(u16::from(b'\r')),
        b't' => Some(u16::from(b'\t')),
        b'b' => Some(0x08),
        b'a' => Some(0x07),
        _ => None,
    }
}

fn is_separator(unit: Option<u16>) -> bool {
    unit == Some(u16::from(b' ')) || unit == Some(u16::from(b'\t'))
}

fn hex_digit(unit: Option<u16>) -> Option<u8> {
    let digit = char::from_u32(u32::from(unit?))?.to_digit(16)?;
    u8::try_from(digit).ok()
}

fn unclosed(open: usize) -> Invalid {
    Invalid { column: open + 1, message: text::parse_line::unclosed(open + 1) }
}

/// The end of a quoted part after its closing quote at `close`, or the refusal when no space follows it.
fn after_closing(line: &[u16], close: usize) -> Result<usize, Invalid> {
    let next = line.get(close + 1).copied();
    if next.is_none() || is_separator(next) {
        Ok(close + 1)
    } else {
        Err(Invalid { column: close + 1, message: text::parse_line::closing_quote(close + 1) })
    }
}

/// Text in double quotes from `open`: the escapes `\n`, `\r`, `\t`, `\b`, `\a`, `\xNN`, and `\` before any other.
fn read_double_quoted(line: &[u16], open: usize, bytes: &mut ArgumentBytes) -> Result<usize, Invalid> {
    let mut index = open + 1;
    while let Some(&unit) = line.get(index) {
        let next = line.get(index + 1).copied();
        if let (BACKSLASH, Some(next)) = (unit, next) {
            let high = hex_digit(line.get(index + 2).copied());
            let low = hex_digit(line.get(index + 3).copied());
            match (next == u16::from(b'x'), high, low) {
                (true, Some(high), Some(low)) => {
                    bytes.add_byte(high * 16 + low);
                    index += 4;
                }
                _ => {
                    bytes.add_text(&[escape(next).unwrap_or(next)]);
                    index += 2;
                }
            }
        } else if unit == QUOTE {
            return after_closing(line, index);
        } else {
            bytes.add_text(&[unit]);
            index += 1;
        }
    }
    Err(unclosed(open))
}

/// Text in single quotes from `open`: only `\'` is an escape.
fn read_single_quoted(line: &[u16], open: usize, bytes: &mut ArgumentBytes) -> Result<usize, Invalid> {
    let mut index = open + 1;
    while let Some(&unit) = line.get(index) {
        if unit == BACKSLASH && line.get(index + 1) == Some(&APOSTROPHE) {
            bytes.add_text(&[APOSTROPHE]);
            index += 2;
        } else if unit == APOSTROPHE {
            return after_closing(line, index);
        } else {
            bytes.add_text(&[unit]);
            index += 1;
        }
    }
    Err(unclosed(open))
}

/// One argument from `start`, which is not a separator: where it ends and its bytes.
fn read_argument(line: &[u16], start: usize) -> Result<(usize, Vec<u8>), Invalid> {
    let mut bytes = ArgumentBytes::default();
    let mut index = start;
    while let Some(&unit) = line.get(index) {
        if is_separator(Some(unit)) {
            break;
        }
        if unit == QUOTE {
            index = read_double_quoted(line, index, &mut bytes)?;
        } else if unit == APOSTROPHE {
            index = read_single_quoted(line, index, &mut bytes)?;
        } else {
            bytes.add_text(&[unit]);
            index += 1;
        }
    }
    Ok((index, bytes.finish()))
}

/// Feature: console.parse-line — the arguments of a line, or why it cannot be read.
#[must_use]
pub fn command_arguments(line: &str) -> ReadLine {
    let units: Vec<u16> = line.encode_utf16().collect();
    let mut found: CommandArguments = Vec::new();
    let mut spans = Vec::new();
    let mut index = 0;
    loop {
        while is_separator(units.get(index).copied()) {
            index += 1;
        }
        if index >= units.len() {
            return ReadLine::Arguments { arguments: found, spans };
        }
        match read_argument(&units, index) {
            Err(invalid) => return ReadLine::Invalid { column: invalid.column, message: invalid.message },
            Ok((end, bytes)) => {
                found.push(Bytes(bytes));
                spans.push(ArgumentSpan { start: index, end });
                index = end;
            }
        }
    }
}

/// The arguments of a line, or none when it cannot be read.
#[must_use]
pub fn arguments_or_none(line: &str) -> CommandArguments {
    match command_arguments(line) {
        ReadLine::Arguments { arguments, .. } => arguments,
        ReadLine::Invalid { .. } => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::testing::{bytes, words};

    fn arguments_of(line: &str) -> Result<CommandArguments, String> {
        match command_arguments(line) {
            ReadLine::Arguments { arguments, .. } => Ok(arguments),
            ReadLine::Invalid { message, .. } => Err(message),
        }
    }

    mod console_parse_line {
        use super::*;

        #[test]
        fn gives_each_row_of_the_table_its_arguments() {
            let with_bin = {
                let mut command = words(&["SET", "bin"]);
                command.push(bytes(&[0x00, 0xff, 0x41]));
                command
            };
            let rows: Vec<(&str, CommandArguments)> = vec![
                ("GET greeting", words(&["GET", "greeting"])),
                ("  get   greeting  ", words(&["get", "greeting"])),
                ("SET greeting \"hello world\"", words(&["SET", "greeting", "hello world"])),
                ("SET note 'it\\'s here'", words(&["SET", "note", "it's here"])),
                ("SET note \"say \\\"hi\\\"\"", words(&["SET", "note", "say \"hi\""])),
                ("SET text \"line1\\nline2\"", words(&["SET", "text", "line1\nline2"])),
                ("SET text 'line1\\nline2'", words(&["SET", "text", "line1\\nline2"])),
                ("SET text line1\\nline2", words(&["SET", "text", "line1\\nline2"])),
                ("SET bin \"\\x00\\xff\\x41\"", with_bin),
                ("SET name \"caf\\xc3\\xa9\"", words(&["SET", "name", "café"])),
                ("SET name café", words(&["SET", "name", "café"])),
                ("SET empty \"\"", words(&["SET", "empty", ""])),
                ("SET k a\"b c\"", words(&["SET", "k", "ab c"])),
                ("SET k \"\\q\\x4\"", words(&["SET", "k", "qx4"])),
                ("    ", vec![]),
                ("", vec![]),
            ];
            for (line, expected) in rows {
                assert_eq!(arguments_of(line), Ok(expected), "{line}");
            }
        }

        #[test]
        fn counts_the_bytes_of_a_line_feed_of_text_in_utf_8_and_of_the_xnn_escapes() {
            let third = |line: &str| arguments_of(line).ok().and_then(|each| each.get(2).map(|each| each.0.len()));
            assert_eq!(third("SET text \"line1\\nline2\""), Some(11));
            assert_eq!(third("SET text 'line1\\nline2'"), Some(12));
            assert_eq!(third("SET bin \"\\x00\\xff\\x41\""), Some(3));
            assert_eq!(third("SET name café"), Some(5));
        }

        #[test]
        fn reads_the_escapes_r_t_b_a_and_backslash_in_double_quotes_and_xnn_in_either_case() {
            let mut expected = words(&["SET", "k"]);
            expected.push(bytes(&[0x0d, 0x09, 0x08, 0x07, 0x5c, 0xff, 0xfe]));
            assert_eq!(arguments_of("SET k \"\\r\\t\\b\\a\\\\\\xFF\\xfe\""), Ok(expected));
        }

        #[test]
        fn refuses_a_quote_that_is_never_closed_with_its_column() {
            assert_eq!(
                command_arguments("SET k \"abc"),
                ReadLine::Invalid { column: 7, message: "The quote opened at column 7 is never closed.".into() }
            );
            assert_eq!(arguments_of("SET k 'abc"), Err("The quote opened at column 7 is never closed.".into()));
        }

        #[test]
        fn refuses_a_closing_quote_not_followed_by_a_space_with_its_column() {
            assert_eq!(
                command_arguments("SET k \"a\"b"),
                ReadLine::Invalid {
                    column: 9,
                    message: "The closing quote at column 9 must be followed by a space.".into()
                }
            );
        }

        #[test]
        fn gives_where_each_argument_is_in_the_line() {
            let spans = match command_arguments("  SET k \"a b\"") {
                ReadLine::Arguments { spans, .. } => spans,
                ReadLine::Invalid { .. } => vec![],
            };
            assert_eq!(
                spans,
                vec![
                    ArgumentSpan { start: 2, end: 5 },
                    ArgumentSpan { start: 6, end: 7 },
                    ArgumentSpan { start: 8, end: 13 }
                ]
            );
        }
    }
}
