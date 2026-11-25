//! Ported from `src/features/console/reply.ts`
//! Feature: console.reply
//!
//! Writes a reply of the server as lines of text that say what type each part is, close to what `redis-cli` prints,
//! so that nil, an empty string, the text `nil` and the number 0 never look alike. A bulk string is written in double
//! quotes so that `console.parse-line` reads the same bytes back. Nothing is cut here: `console.output` decides how
//! much is drawn.

use super::types::{Protocol, Reply, upper_words};
use datardo_shared::json::Bytes;
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};

/// The color a line of a reply is drawn in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ReplyLineKind {
    Value,
    Error,
    Note,
}

/// One line of a reply, with the bulk strings it shows, for **Copy value** and the inspector island.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ReplyLine {
    /// The text.
    pub text: String,
    /// Its color.
    pub kind: ReplyLineKind,
    /// The bulk strings it shows.
    pub strings: Vec<Bytes>,
}

/// The commands whose bulk string is written as a verbatim string on RESP2, as `redis-cli` does.
const VERBATIM_ON_RESP2: &[&str] = &[
    "INFO",
    "CLIENT LIST",
    "CLIENT INFO",
    "MEMORY DOCTOR",
    "MEMORY MALLOC-STATS",
    "LATENCY DOCTOR",
    "CLUSTER INFO",
    "CLUSTER NODES",
];

/// The text of bytes that are valid UTF-8, or none (a byte order mark is kept, as `ignoreBOM` says).
#[must_use]
pub fn utf8_text(bytes: &[u8]) -> Option<String> {
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

fn value(line: impl Into<String>) -> ReplyLine {
    ReplyLine { text: line.into(), kind: ReplyLineKind::Value, strings: vec![] }
}

fn hex_byte(byte: u8) -> String {
    format!("\\x{byte:02x}")
}

fn escaped_character(character: char) -> String {
    match character {
        '"' => "\\\"".to_owned(),
        '\\' => "\\\\".to_owned(),
        '\n' => "\\n".to_owned(),
        '\r' => "\\r".to_owned(),
        '\t' => "\\t".to_owned(),
        '\u{8}' => "\\b".to_owned(),
        '\u{7}' => "\\a".to_owned(),
        // `\p{Cc}`: the control characters, written byte by byte.
        _ if character.is_control() => {
            let mut buffer = [0; 4];
            character.encode_utf8(&mut buffer).bytes().map(hex_byte).collect()
        }
        _ => character.to_string(),
    }
}

fn escaped_byte(byte: u8) -> String {
    match byte {
        0x22 => "\\\"".to_owned(),
        0x5c => "\\\\".to_owned(),
        0x20..0x7f => char::from(byte).to_string(),
        _ => hex_byte(byte),
    }
}

/// A bulk string in double quotes: as text when it is valid UTF-8, byte by byte otherwise.
#[must_use]
pub fn quoted_string(bytes: &[u8]) -> String {
    let inside: String = match std::str::from_utf8(bytes) {
        Ok(decoded) => decoded.chars().map(escaped_character).collect(),
        Err(_) => bytes.iter().copied().map(escaped_byte).collect(),
    };
    format!("\"{inside}\"")
}

fn double_text(number: f64) -> String {
    if number.is_nan() {
        return "nan".to_owned();
    }
    if number.is_infinite() {
        return if number > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    js_number_text(number)
}

/// The lines of a text: split at `\n` or `\r\n`, without the empty line after a last line break.
fn text_lines(text: &str) -> Vec<ReplyLine> {
    let mut lines: Vec<&str> = text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
    if lines.len() > 1 && lines.last() == Some(&"") {
        lines.pop();
    }
    lines.into_iter().map(value).collect()
}

/// The length of a text in UTF-16 code units, as JavaScript counts it.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The lines of a part, under a prefix: the first line after it, the others under the first.
fn under(prefix: &str, lines: Vec<ReplyLine>) -> Vec<ReplyLine> {
    let indent = " ".repeat(units(prefix));
    lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| ReplyLine {
            text: format!("{}{}", if index == 0 { prefix } else { &indent }, line.text),
            ..line
        })
        .collect()
}

fn numbered(index: usize, count: usize, mark: &str) -> String {
    let width = count.to_string().len();
    format!("{:>width$}{mark} ", index + 1)
}

fn aggregate_lines(items: &[Reply], mark: &str, empty: &str) -> Vec<ReplyLine> {
    if items.is_empty() {
        return vec![value(empty)];
    }
    items
        .iter()
        .enumerate()
        .flat_map(|(index, item)| under(&numbered(index, items.len(), mark), lines_of(item)))
        .collect()
}

fn pair_lines(key: &Reply, each: &Reply) -> Vec<ReplyLine> {
    let mut key_lines = lines_of(key);
    let last = key_lines.pop().unwrap_or_else(|| value(""));
    let value_lines =
        under(&format!("{} => ", last.text), lines_of(each)).into_iter().enumerate().map(|(index, line)| {
            if index == 0 {
                ReplyLine { strings: last.strings.iter().chain(&line.strings).cloned().collect(), ..line }
            } else {
                line
            }
        });
    key_lines.extend(value_lines);
    key_lines
}

fn map_lines(entries: &[(Reply, Reply)]) -> Vec<ReplyLine> {
    if entries.is_empty() {
        return vec![value("(empty map)")];
    }
    entries
        .iter()
        .enumerate()
        .flat_map(|(index, (key, each))| under(&numbered(index, entries.len(), "#"), pair_lines(key, each)))
        .collect()
}

fn lines_of(reply: &Reply) -> Vec<ReplyLine> {
    match reply {
        Reply::Null => vec![value("(nil)")],
        Reply::Integer { value: number } => vec![value(format!("(integer) {}", number.0))],
        Reply::Simple { text } => vec![value(text.clone())],
        Reply::Bulk { bytes } => {
            vec![ReplyLine {
                text: quoted_string(bytes.as_slice()),
                kind: ReplyLineKind::Value,
                strings: vec![bytes.clone()],
            }]
        }
        Reply::Verbatim { text, .. } => text_lines(text),
        Reply::Double { value: number } => vec![value(format!("(double) {}", double_text(*number)))],
        Reply::Boolean { value: true } => vec![value("(true)")],
        Reply::Boolean { value: false } => vec![value("(false)")],
        Reply::BigNumber { digits } => vec![value(format!("(big number) {digits}"))],
        Reply::Error { message } => {
            vec![ReplyLine { text: format!("(error) {message}"), kind: ReplyLineKind::Error, strings: vec![] }]
        }
        Reply::Array { items } => aggregate_lines(items, ")", "(empty array)"),
        Reply::Set { items } => aggregate_lines(items, "~", "(empty set)"),
        Reply::Push { items } => under("(push) ", aggregate_lines(items, ")", "(empty array)")),
        Reply::Map { entries } => map_lines(entries),
    }
}

fn is_verbatim_on_resp2(command: &[Bytes]) -> bool {
    let words = upper_words(command);
    let name = words.first().map_or("", String::as_str);
    VERBATIM_ON_RESP2.contains(&name)
        || words.get(1).is_some_and(|second| VERBATIM_ON_RESP2.contains(&format!("{name} {second}").as_str()))
}

/// Feature: console.reply — the lines of a reply to `command`, read in `protocol`.
#[must_use]
pub fn reply_lines(reply: &Reply, command: &[Bytes], protocol: Protocol) -> Vec<ReplyLine> {
    if let (Protocol::Resp2, Reply::Bulk { bytes }) = (protocol, reply)
        && is_verbatim_on_resp2(command)
    {
        return text_lines(&String::from_utf8_lossy(bytes.as_slice()));
    }
    lines_of(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::parse_line::arguments_or_none;
    use crate::console::testing::{bulk, bytes, simple, words};
    use datardo_shared::json::BigInt;

    fn texts(reply: &Reply, command: &str, protocol: Protocol) -> Vec<String> {
        reply_lines(reply, &arguments_or_none(command), protocol).into_iter().map(|line| line.text).collect()
    }

    fn texts3(reply: &Reply, command: &str) -> Vec<String> {
        texts(reply, command, Protocol::Resp3)
    }

    fn integer(value: i128) -> Reply {
        Reply::Integer { value: BigInt(value) }
    }

    fn array(items: Vec<Reply>) -> Reply {
        Reply::Array { items }
    }

    mod console_reply {
        use super::*;

        #[test]
        fn gives_each_row_of_the_table_its_lines() {
            assert_eq!(texts3(&Reply::Null, "GET missing"), ["(nil)"]);
            assert_eq!(texts3(&bulk(""), "GET empty"), ["\"\""]);
            assert_eq!(texts3(&bulk("nil"), "GET word"), ["\"nil\""]);
            assert_eq!(texts3(&integer(42), "INCR counter"), ["(integer) 42"]);
            assert_eq!(texts3(&simple("OK"), "SET greeting hi"), ["OK"]);
            assert_eq!(texts3(&bulk("hello world"), "GET greeting"), ["\"hello world\""]);
            assert_eq!(texts3(&bulk("café"), "GET name"), ["\"café\""]);
            assert_eq!(texts3(&bulk("line1\nline2"), "GET text"), ["\"line1\\nline2\""]);
            assert_eq!(texts3(&bulk("{\"a\":\"b\"}"), "GET json"), ["\"{\\\"a\\\":\\\"b\\\"}\""]);
            assert_eq!(texts3(&Reply::Bulk { bytes: bytes(&[0x00, 0xff, 0x41]) }, "GET bin"), ["\"\\x00\\xffA\""]);
            assert_eq!(texts3(&array(vec![bulk("a"), bulk("b")]), "LRANGE queue 0 -1"), ["1) \"a\"", "2) \"b\""]);
            assert_eq!(texts3(&array(vec![]), "LRANGE queue 0 -1"), ["(empty array)"]);
            let customer = Reply::Map { entries: vec![(bulk("name"), bulk("Ada")), (bulk("age"), bulk("36"))] };
            assert_eq!(texts3(&customer, "HGETALL customer:1"), ["1# \"name\" => \"Ada\"", "2# \"age\" => \"36\""]);
            let flat = array(vec![bulk("name"), bulk("Ada"), bulk("age"), bulk("36")]);
            assert_eq!(
                texts(&flat, "HGETALL customer:1", Protocol::Resp2),
                ["1) \"name\"", "2) \"Ada\"", "3) \"age\"", "4) \"36\""]
            );
            assert_eq!(
                texts3(&Reply::Set { items: vec![bulk("red"), bulk("blue")] }, "SMEMBERS tags"),
                ["1~ \"red\"", "2~ \"blue\""]
            );
            assert_eq!(texts3(&Reply::Double { value: 12.5 }, "ZSCORE board ada"), ["(double) 12.5"]);
            assert_eq!(texts(&bulk("12.5"), "ZSCORE board ada", Protocol::Resp2), ["\"12.5\""]);
            assert_eq!(texts3(&array(vec![simple("OK"), integer(2)]), "EXEC"), ["1) OK", "2) (integer) 2"]);
            let wrong_type = "WRONGTYPE Operation against a key holding the wrong kind of value";
            assert_eq!(
                texts3(&Reply::Error { message: wrong_type.into() }, "LPUSH greeting x"),
                [format!("(error) {wrong_type}")]
            );
            let info = "# Server\r\nredis_version:7.2.4\r\n";
            assert_eq!(
                texts3(&Reply::Verbatim { format: "txt".into(), text: info.into() }, "INFO server"),
                ["# Server", "redis_version:7.2.4"]
            );
        }

        #[test]
        fn writes_the_bulk_string_of_info_on_resp2_as_a_verbatim_string_and_other_bulk_strings_in_quotes() {
            let info = bulk("# Server\r\nredis_version:6.2.14\r\n");
            assert_eq!(texts(&info, "INFO server", Protocol::Resp2), ["# Server", "redis_version:6.2.14"]);
            assert_eq!(texts(&bulk("id=3 addr=x\n"), "client list", Protocol::Resp2), ["id=3 addr=x"]);
            assert_eq!(texts(&bulk("a\nb"), "GET k", Protocol::Resp2), ["\"a\\nb\""]);
        }

        #[test]
        fn writes_the_resp3_types_apart_booleans_big_numbers_infinities_nan_push() {
            assert_eq!(texts3(&Reply::Boolean { value: true }, "GET k"), ["(true)"]);
            assert_eq!(texts3(&Reply::Boolean { value: false }, "GET k"), ["(false)"]);
            let digits = "3492890328409238509324850943850943825024385";
            assert_eq!(
                texts3(&Reply::BigNumber { digits: digits.into() }, "GET k"),
                [format!("(big number) {digits}")]
            );
            assert_eq!(texts3(&Reply::Double { value: f64::INFINITY }, "GET k"), ["(double) inf"]);
            assert_eq!(texts3(&Reply::Double { value: f64::NEG_INFINITY }, "GET k"), ["(double) -inf"]);
            assert_eq!(texts3(&Reply::Double { value: f64::NAN }, "GET k"), ["(double) nan"]);
            assert_eq!(
                texts3(&Reply::Push { items: vec![bulk("message"), bulk("orders"), bulk("hi")] }, "GET k"),
                ["(push) 1) \"message\"", "       2) \"orders\"", "       3) \"hi\""]
            );
            assert_eq!(texts3(&Reply::Map { entries: vec![] }, "GET k"), ["(empty map)"]);
            assert_eq!(texts3(&Reply::Set { items: vec![] }, "GET k"), ["(empty set)"]);
        }

        #[test]
        fn nests_an_element_under_the_value_of_its_parent() {
            let scan = array(vec![array(vec![bulk("orders:1"), integer(3)]), Reply::Null]);
            assert_eq!(texts3(&scan, "GET k"), ["1) 1) \"orders:1\"", "   2) (integer) 3", "2) (nil)"]);
        }

        #[test]
        fn reads_back_the_same_bytes_from_the_line_of_a_bulk_string_through_console_parse_line() {
            let values =
                [bytes(&[0x00, 0xff, 0x41]), bytes(&[0x22, 0x5c, 0x0a, 0x7f]), Bytes::from_text("é\u{1}\t\"\\")];
            for each in values {
                let line = texts3(&Reply::Bulk { bytes: each.clone() }, "GET k").into_iter().next().unwrap_or_default();
                let mut expected = words(&["SET", "copy"]);
                expected.push(each);
                assert_eq!(arguments_or_none(&format!("SET copy {line}")), expected);
            }
        }

        #[test]
        fn writes_an_integer_of_64_bits_exactly() {
            assert_eq!(
                texts3(&integer(9_223_372_036_854_775_807), "INCRBY big 9223372036854775806"),
                ["(integer) 9223372036854775807"]
            );
        }

        #[test]
        fn numbers_an_array_of_12_elements_from_1_to_12_aligned_to_the_right() {
            let lines = texts3(&array((0..12).map(integer).collect()), "GET k");
            assert_eq!(lines[0], " 1) (integer) 0");
            assert_eq!(lines[11], "12) (integer) 11");
        }

        #[test]
        fn writes_an_error_inside_the_array_of_exec_as_error_on_its_line_in_the_error_color() {
            let exec = array(vec![
                simple("OK"),
                Reply::Error { message: "ERR value is not an integer or out of range".into() },
                integer(1),
            ]);
            let lines = reply_lines(&exec, &arguments_or_none("EXEC"), Protocol::Resp3);
            assert_eq!(
                lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>(),
                ["1) OK", "2) (error) ERR value is not an integer or out of range", "3) (integer) 1"]
            );
            assert_eq!(
                lines.iter().map(|line| line.kind).collect::<Vec<_>>(),
                [ReplyLineKind::Value, ReplyLineKind::Error, ReplyLineKind::Value]
            );
        }

        #[test]
        fn gives_each_line_the_strings_it_shows_for_copy_value() {
            let lines = reply_lines(
                &Reply::Map { entries: vec![(bulk("name"), bulk("Ada"))] },
                &arguments_or_none("HGETALL customer:1"),
                Protocol::Resp3,
            );
            assert_eq!(lines[0].strings, words(&["name", "Ada"]));
        }
    }
}
