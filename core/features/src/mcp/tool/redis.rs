//! Ported from `src/features/mcp/tool/redis.ts`
//! The commands the Redis tools send, each in the database asked for and with the time limit of `mcp.output-limits`,
//! and how their replies are read: bytes as text or as `hex:`, numbers, and the names of keys written with `\x` for the
//! bytes that are not UTF-8 (`mcp.arguments`).

use super::program::{ToolResult, problem};
use crate::mcp::output_limits::{LONGEST_VALUE, MAX_TIME_MS, clipped_value};
use crate::mcp::types::{failed_reply, is_timed_out};
use crate::query::mongosh::ejson::{js_string_to_number, js_to_string, json_quoted};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, redis_command_bytes};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, json_bytes};
use datardo_shared::text_units::js_trim;
use std::fmt::Write as _;

/// A Redis command in a database, with the time limit (30 s).
#[must_use]
pub fn redis_call(connection: &ConnectionId, database: u32, words: Vec<Bytes>) -> ConnectionRequest {
    let mut request = redis_command_bytes(database, words);
    request.time_limit_ms = Some(MAX_TIME_MS);
    ConnectionRequest { connection: connection.clone(), request: EngineRequest::Redis(request) }
}

/// [`redis_call`] of words of text: `redis_text_call(&id, 0, &["TYPE", "orders:42"])`.
#[must_use]
pub fn redis_text_call(connection: &ConnectionId, database: u32, words: &[&str]) -> ConnectionRequest {
    redis_call(connection, database, words.iter().map(|word| Bytes::from_text(word)).collect())
}

/// The text `TextDecoder` gives, which drops a byte order mark at the start.
fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// The bytes as text when they are valid UTF-8 (a byte order mark at the start dropped, as `TextDecoder` drops it).
#[must_use]
pub fn utf8_text(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes).ok().map(without_bom)
}

/// The bytes of a reply that is a string: the engine gives strings as bytes.
#[must_use]
pub fn reply_bytes(reply: &Json) -> Option<Vec<u8>> {
    json_bytes(reply)
}

/// A reply as text: bytes decoded (invalid sequences replaced), numbers written; empty otherwise.
#[must_use]
pub fn reply_text(reply: &Json) -> String {
    if let Some(bytes) = reply_bytes(reply) {
        return without_bom(&String::from_utf8_lossy(&bytes)).to_owned();
    }
    if reply.is_number() { js_to_string(reply) } else { String::new() }
}

/// A reply as a number: an integer reply, or digits as bytes.
#[must_use]
pub fn reply_number(reply: &Json) -> Option<f64> {
    if let Some(number) = reply.as_f64() {
        return Some(number);
    }
    let text = reply_text(reply);
    let text = js_trim(&text);
    let number = js_string_to_number(text);
    (!text.is_empty() && number.is_finite()).then_some(number)
}

/// The items of an array reply.
#[must_use]
pub fn reply_items(reply: &Json) -> &[Json] {
    reply.as_array().map_or(&[], Vec::as_slice)
}

/// The bytes as `hex:` and two digits a byte.
fn hex_of(bytes: &[u8]) -> String {
    let mut written = String::from("hex:");
    for byte in bytes {
        let _ = write!(written, "{byte:02x}");
    }
    written
}

/// A value, a field, an element or a member as the model reads it (`value.format`): valid UTF-8 as text in double
/// quotes, anything else as `hex:` and its bytes; cut at 1,500 characters with `… (<n> more characters)`.
#[must_use]
pub fn value_text(bytes: &[u8]) -> String {
    let written = utf8_text(bytes).map_or_else(|| hex_of(bytes), json_quoted);
    clipped_value(&written, LONGEST_VALUE)
}

/// A name of a key as the tools write it: its text, with `\xHH` for a byte that is not UTF-8 and `\\` for `\`.
#[must_use]
pub fn key_text(bytes: &[u8]) -> String {
    let mut written = String::new();
    let mut index = 0;
    while index < bytes.len() {
        let length = sequence_length(bytes, index);
        match bytes.get(index..index + length).filter(|_| length > 0).and_then(utf8_text) {
            Some(text) => {
                // Each character is decoded alone, as TypeScript does: a byte order mark gives no text.
                written.push_str(&text.replace('\\', "\\\\"));
                index += length;
            }
            None => {
                let _ = write!(written, "\\x{:02x}", bytes.get(index).copied().unwrap_or(0));
                index += 1;
            }
        }
    }
    written
}

/// The length of the valid UTF-8 character at `index`, or 0 when its byte is not one.
fn sequence_length(bytes: &[u8], index: usize) -> usize {
    let first = bytes.get(index).copied().unwrap_or(0);
    // As TypeScript reckons it: a first byte from 0xf5 is taken as the start of three bytes, which then fail.
    let length = if first < 0x80 {
        1
    } else if (0xf0..0xf5).contains(&first) {
        4
    } else if first >= 0xe0 {
        3
    } else if first >= 0xc2 {
        2
    } else {
        0
    };
    if length == 0 || index + length > bytes.len() {
        return 0;
    }
    match bytes.get(index..index + length) {
        Some(sequence) if std::str::from_utf8(sequence).is_ok() => length,
        _ => 0,
    }
}

/// The bytes of a name written as [`key_text`] writes it: `cache:\xff\x01`, `a\\b`.
#[must_use]
pub fn key_bytes(written: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut rest = written;
    while let Some(character) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("\\x")
            && let Some(digits) = after.get(..2)
            && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
            && let Ok(byte) = u8::from_str_radix(digits, 16)
        {
            bytes.push(byte);
            rest = &after[2..];
        } else if let Some(after) = rest.strip_prefix("\\\\") {
            bytes.push(0x5c);
            rest = after;
        } else {
            let mut buffer = [0; 4];
            bytes.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
            rest = &rest[character.len_utf8()..];
        }
    }
    bytes
}

/// The words a reply that failed gives the model; a database the server does not have, or no answer in time.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RedisWhere {
    /// The name of the connection.
    pub connection_name: String,
    /// The database.
    pub database: u32,
}

/// The reply, or the sentence of its failure: no answer within 30 s, a database out of range, the server's message.
///
/// # Errors
/// [`super::program::Stop::Problem`] when the reply is a failure or timed out.
pub fn redis_reply<'a>(reply: &'a Json, place: &RedisWhere) -> ToolResult<&'a Json> {
    if is_timed_out(reply) {
        return Err(problem(format!("{} did not answer within 30 s.", place.connection_name)));
    }
    if let Some(failure) = failed_reply(reply) {
        let lower = failure.message.to_lowercase();
        if lower.contains("db index is out of range") || lower.contains("invalid db index") {
            return Err(problem(format!("{} has no database {}.", place.connection_name, place.database)));
        }
        return Err(problem(failure.message));
    }
    Ok(reply)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_key_with_x_for_bytes_that_are_not_utf_8_and_reads_it_back() {
        let bytes = b"cache:\xff\x01a\\b\xc3\xa9".to_vec();
        let written = key_text(&bytes);
        assert_eq!(written, "cache:\\xff\u{1}a\\\\bé");
        assert_eq!(key_bytes(&written), bytes);
        assert_eq!(value_text(b"\xff\x00"), "hex:ff00");
        assert_eq!(value_text("a\"b".as_bytes()), "\"a\\\"b\"");
    }
}
