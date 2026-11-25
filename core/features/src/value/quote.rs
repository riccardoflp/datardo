//! Ported from `src/features/value/quote.ts`
//! Feature: value.quote. Writes a name or a value as one argument of a Redis command, as the confirmation, the Log, a
//! copied command and an exported file show it, so that `redis-cli` and the console read the same bytes back.

use datardo_shared::text_units::group_thousands;
use datardo_shared::utf8::{ByteUnit, byte_units};
use serde::{Deserialize, Serialize};

/// Where an argument is written: in a step shown to the user, where long ones are cut; or whole, in a file or on the
/// clipboard.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuoteWhere {
    /// In a step shown to the user.
    Step,
    /// Whole.
    Whole,
}

/// In a step, an argument longer than 256 bytes is cut (Datardo's choice).
pub const LONGEST_ARGUMENT: usize = 256;

/// A cut argument shows its first 64 bytes (Datardo's choice).
pub const SHOWN_OF_LONG: usize = 64;

fn escape_of(code_point: u32) -> Option<&'static str> {
    match code_point {
        0x22 => Some("\\\""),
        0x5c => Some("\\\\"),
        0x0a => Some("\\n"),
        0x0d => Some("\\r"),
        0x09 => Some("\\t"),
        _ => None,
    }
}

fn is_bare(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(|first| *first != 0x23)
        && bytes.iter().all(|byte| (0x21..=0x7e).contains(byte) && !matches!(byte, 0x22 | 0x27 | 0x5c))
}

fn unit_span(unit: &ByteUnit) -> (usize, usize) {
    match unit {
        ByteUnit::Byte { start, .. } => (*start, 1),
        ByteUnit::Character { start, length, .. } => (*start, *length),
    }
}

fn hex_escapes(bytes: &[u8], unit: &ByteUnit) -> String {
    let (start, length) = unit_span(unit);
    bytes.get(start..start + length).unwrap_or_default().iter().map(|byte| format!("\\x{byte:02x}")).collect()
}

/// One unit between double quotes: an escape, a printable character, or `\xHH` for each of its bytes.
fn quoted_unit(bytes: &[u8], unit: &ByteUnit) -> String {
    let ByteUnit::Character { code_point, .. } = unit else {
        return hex_escapes(bytes, unit);
    };
    if let Some(escape) = escape_of(*code_point) {
        return escape.to_owned();
    }
    if ((0x20..=0x7e).contains(code_point) || *code_point > 0x9f)
        && let Some(character) = char::from_u32(*code_point)
    {
        return character.to_string();
    }
    hex_escapes(bytes, unit)
}

/// Feature: value.quote — the bytes as one argument: bare when every byte is a printable ASCII character other than
/// the space, `"`, `'` and `\` and it does not start with `#`; otherwise between double quotes with `\"`, `\\`, `\n`,
/// `\r`, `\t`, characters above U+009F as themselves and every other byte as `\xHH`. In a step, an argument of more
/// than 256 bytes is cut after its first 64, with its length: `"{\"user\":7,…" (12,345 bytes)`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn quoted(bytes: &[u8], place: QuoteWhere) -> String {
    let cut = place == QuoteWhere::Step && bytes.len() > LONGEST_ARGUMENT;
    let length = group_thousands(bytes.len() as f64);
    if is_bare(bytes) {
        let shown = if cut { bytes.get(..SHOWN_OF_LONG).unwrap_or(bytes) } else { bytes };
        let more = if cut { format!("… ({length} bytes)") } else { String::new() };
        return format!("{}{more}", String::from_utf8_lossy(shown));
    }
    let text: String = byte_units(bytes)
        .iter()
        .filter(|unit| {
            let (start, length) = unit_span(unit);
            !cut || start + length <= SHOWN_OF_LONG
        })
        .map(|unit| quoted_unit(bytes, unit))
        .collect();
    if cut { format!("\"{text}…\" ({length} bytes)") } else { format!("\"{text}\"") }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes written in hexadecimal, separated by spaces: `63 61 66 e9`.
    fn hex(text: &str) -> Vec<u8> {
        text.split(' ').filter_map(|byte| u8::from_str_radix(byte, 16).ok()).collect()
    }

    /// One byte of a quoted argument from `at`, and where the next one starts.
    fn quoted_byte(input: &[u8], at: usize) -> (u8, usize) {
        let byte = input.get(at).copied().unwrap_or(0);
        if byte != 0x5c {
            return (byte, at + 1);
        }
        let next = input.get(at + 1).copied().unwrap_or(0);
        if next == b'x' {
            let digits = String::from_utf8_lossy(input.get(at + 2..at + 4).unwrap_or_default()).into_owned();
            return (u8::from_str_radix(&digits, 16).unwrap_or(0), at + 4);
        }
        let escaped = match next {
            b'n' => 0x0a,
            b'r' => 0x0d,
            b't' => 0x09,
            b'b' => 0x08,
            b'a' => 0x07,
            other => other,
        };
        (escaped, at + 2)
    }

    /// Splits a line as `redis-cli` does (`sdssplitargs`), giving the bytes of each argument.
    fn split_args(line: &str) -> Vec<Vec<u8>> {
        let input = line.as_bytes();
        let mut args = Vec::new();
        let mut at = 0;
        while at < input.len() {
            if input.get(at) == Some(&0x20) {
                at += 1;
                continue;
            }
            let mut word = Vec::new();
            if input.get(at) == Some(&0x22) {
                at += 1;
                while at < input.len() && input.get(at) != Some(&0x22) {
                    let (byte, next) = quoted_byte(input, at);
                    word.push(byte);
                    at = next;
                }
                at += 1;
            } else {
                while at < input.len() && input.get(at) != Some(&0x20) {
                    word.push(input.get(at).copied().unwrap_or(0));
                    at += 1;
                }
            }
            args.push(word);
        }
        args
    }

    mod value_quote {
        use super::*;

        #[test]
        fn each_row_of_the_table_gives_its_text() {
            let table: [(Vec<u8>, &str); 12] = [
                (b"orders:42".to_vec(), "orders:42"),
                (b"hello world".to_vec(), "\"hello world\""),
                (Vec::new(), "\"\""),
                (b"{\"a\":1}".to_vec(), "\"{\\\"a\\\":1}\""),
                (b"C:\\tmp".to_vec(), "\"C:\\\\tmp\""),
                (b"it's".to_vec(), "\"it's\""),
                (b"#tag".to_vec(), "\"#tag\""),
                (hex("63 61 66 c3 a9"), "\"café\""),
                (hex("63 61 66 e9"), "\"caf\\xe9\""),
                (hex("00 ff"), "\"\\x00\\xff\""),
                (b"a\nb".to_vec(), "\"a\\nb\""),
                (b"1.5".to_vec(), "1.5"),
            ];
            for (value, text) in table {
                assert_eq!(quoted(&value, QuoteWhere::Step), text);
                assert_eq!(quoted(&value, QuoteWhere::Whole), text);
            }
        }

        #[test]
        fn gives_one_argument_with_the_same_bytes_for_any_bytes_split_as_redis_cli_splits_a_line() {
            let mut seed: u64 = 7;
            for round in 0..200 {
                let value: Vec<u8> = (0..round % 40)
                    .map(|_| {
                        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
                        u8::try_from(seed % 256).unwrap_or(0)
                    })
                    .collect();
                let args = split_args(&quoted(&value, QuoteWhere::Whole));
                assert_eq!(args, vec![value]);
            }
        }

        #[test]
        fn cuts_a_value_of_12_345_bytes_in_a_step_at_64_bytes_and_writes_it_whole_elsewhere() {
            let value = "x y".repeat(4115);
            assert_eq!(value.len(), 12_345);
            let shown: String = "x y".repeat(22).chars().take(64).collect();
            assert_eq!(quoted(value.as_bytes(), QuoteWhere::Step), format!("\"{shown}…\" (12,345 bytes)"));
            assert_eq!(quoted(value.as_bytes(), QuoteWhere::Whole), format!("\"{value}\""));
        }
    }
}
