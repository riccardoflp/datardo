//! Ported from `src/features/mcp/tool/value-parts.ts`
//! How `redis_read_value` reads a part of a value, by the key's type: the commands of the part, and the lines and the
//! `from` of the next part from their replies (`mcp.redis-key-tools`).

use super::program::{ToolResult, problem, reply_at};
use super::redis::{key_text, redis_call, reply_bytes, reply_items, reply_number, reply_text, utf8_text, value_text};
use crate::mcp::output_limits::{STRING_PART, counted};
use crate::query::mongosh::ejson::json_quoted;
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json};
use datardo_shared::text_units::{group_thousands, js_number_text};

/// What a part is read from: the key, where the part starts, how many items, and the pattern of a hash or a set.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PartAsked {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: u32,
    /// The key.
    pub key: Vec<u8>,
    /// Its type: `string`, `hash`, `set`, `list`, `zset`, `stream`.
    pub kind: String,
    /// Where the part starts: a byte, an index, a cursor or an entry ID.
    pub from: Option<String>,
    /// How many items.
    pub count: u32,
    /// The pattern of a hash or a set.
    pub matching: Option<String>,
}

/// The lines of a part and where the next part starts, or that the value ends there.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PartRead {
    /// The line before the items.
    pub head: String,
    /// The items.
    pub lines: Vec<String>,
    /// Where the next part starts, when there is one.
    pub next: Option<String>,
}

/// The most items of one page of a hash or a set that are shown.
pub const MOST_SHOWN: usize = 100;

const WHOLE_SENTENCE: &str = "from must be a whole number for a string, a list or a sorted set.";

/// Whether a text is ASCII digits only, one at least: `/^\d+$/u`.
fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn whole_from(asked: &PartAsked) -> ToolResult<f64> {
    let from = asked.from.as_deref().unwrap_or("0");
    if !all_digits(from) {
        return Err(problem(WHOLE_SENTENCE));
    }
    // Digits only: the number is read as `Number` reads it, a long one rounded.
    Ok(from.parse::<f64>().unwrap_or(f64::NAN))
}

fn cursor_from(asked: &PartAsked) -> ToolResult<String> {
    let from = asked.from.as_deref().unwrap_or("0");
    if !all_digits(from) {
        return Err(problem("from must be the cursor of the next part, a whole number, for a hash or a set."));
    }
    Ok(from.to_owned())
}

/// Whether a text is an entry ID or `-`: `/^(?:-|\(?\d+(?:-\d+)?)$/u`.
fn is_stream_from(text: &str) -> bool {
    if text == "-" {
        return true;
    }
    let text = text.strip_prefix('(').unwrap_or(text);
    match text.split_once('-') {
        Some((milliseconds, sequence)) => all_digits(milliseconds) && all_digits(sequence),
        None => all_digits(text),
    }
}

fn stream_from(asked: &PartAsked) -> ToolResult<String> {
    let from = asked.from.as_deref().unwrap_or("-");
    if !is_stream_from(from) {
        return Err(problem("from must be an entry ID like 1700000000000-0 for a stream."));
    }
    Ok(from.to_owned())
}

/// The commands of the part, in the order [`part_of`] reads their replies.
///
/// # Errors
/// [`super::program::Stop::Problem`] when `from` does not suit the key's type.
pub fn part_requests(asked: &PartAsked) -> ToolResult<Vec<ConnectionRequest>> {
    let call = |words: Vec<Bytes>| redis_call(&asked.connection, asked.database, words);
    let word = |text: &str| Bytes::from_text(text);
    let number = |value: f64| Bytes::from_text(&js_number_text(value));
    let key = Bytes(asked.key.clone());
    let count = f64::from(asked.count);
    let matching: Vec<Bytes> =
        asked.matching.as_deref().map_or_else(Vec::new, |pattern| vec![word("MATCH"), word(pattern)]);
    let scan = |name: &str, cursor: String| {
        let mut words = vec![word(name), key.clone(), word(&cursor)];
        words.extend(matching.iter().cloned());
        words.extend([word("COUNT"), number(count)]);
        call(words)
    };
    Ok(match asked.kind.as_str() {
        "string" => {
            let from = whole_from(asked)?;
            vec![
                call(vec![word("STRLEN"), key.clone()]),
                call(vec![word("GETRANGE"), key.clone(), number(from), number(from + f64::from(STRING_PART) - 1.0)]),
            ]
        }
        "hash" => vec![call(vec![word("HLEN"), key.clone()]), scan("HSCAN", cursor_from(asked)?)],
        "set" => vec![call(vec![word("SCARD"), key.clone()]), scan("SSCAN", cursor_from(asked)?)],
        "list" => {
            let from = whole_from(asked)?;
            vec![
                call(vec![word("LLEN"), key.clone()]),
                call(vec![word("LRANGE"), key.clone(), number(from), number(from + count - 1.0)]),
            ]
        }
        "zset" => {
            let from = whole_from(asked)?;
            vec![
                call(vec![word("ZCARD"), key.clone()]),
                call(vec![word("ZRANGE"), key.clone(), number(from), number(from + count - 1.0), word("WITHSCORES")]),
            ]
        }
        _ => vec![
            call(vec![word("XLEN"), key.clone()]),
            call(vec![
                word("XRANGE"),
                key.clone(),
                word(&stream_from(asked)?),
                word("+"),
                word("COUNT"),
                number(count),
            ]),
        ],
    })
}

/// The length of the bytes that end before a character of several bytes cut at the end.
#[must_use]
pub fn whole_characters(bytes: &[u8]) -> usize {
    if utf8_text(bytes).is_some() {
        return bytes.len();
    }
    let mut back = 1;
    while back <= 3 && back < bytes.len() {
        if utf8_text(bytes.get(..bytes.len() - back).unwrap_or_default()).is_some() {
            return bytes.len() - back;
        }
        back += 1;
    }
    bytes.len()
}

#[allow(clippy::cast_precision_loss)]
fn number_of_length(length: usize) -> f64 {
    length as f64
}

fn string_part(asked: &PartAsked, length: f64, reply: &Json) -> ToolResult<PartRead> {
    let from = whole_from(asked)?;
    let got = reply_bytes(reply).unwrap_or_default();
    let kept = if from + number_of_length(got.len()) < length {
        got.get(..whole_characters(&got)).unwrap_or_default()
    } else {
        got.as_slice()
    };
    let end = from + number_of_length(kept.len());
    let last = end - 1.0;
    let written = utf8_text(kept).map_or_else(|| value_text(kept), json_quoted);
    Ok(PartRead {
        head: format!(
            "{} (string, {}), bytes {}–{}:",
            key_text(&asked.key),
            counted(length, "byte", None),
            group_thousands(from),
            group_thousands(from.max(last))
        ),
        lines: vec![written],
        next: (end < length).then(|| js_number_text(end)),
    })
}

fn name_of(reply: &Json) -> String {
    match reply_bytes(reply) {
        Some(bytes) => utf8_text(&bytes).map_or_else(|| value_text(&bytes), str::to_owned),
        None => value_text(&[]),
    }
}

fn bytes_of(reply: &Json) -> Vec<u8> {
    reply_bytes(reply).unwrap_or_else(|| reply_text(reply).into_bytes())
}

/// The pairs of a reply: a list of pairs (RESP3), or the items two by two (RESP2).
fn pairs(items: &[Json]) -> Vec<(&Json, &Json)> {
    if items.iter().all(Json::is_array) {
        return items
            .iter()
            .map(|item| {
                let pair = reply_items(item);
                (reply_at(pair, 0), reply_at(pair, 1))
            })
            .collect();
    }
    items.as_chunks::<2>().0.iter().map(|[one, other]| (one, other)).collect()
}

fn scan_part(asked: &PartAsked, length: f64, reply: &Json, word: &str) -> ToolResult<PartRead> {
    let items = reply_items(reply);
    let next = reply_text(reply_at(items, 0));
    let found = reply_items(reply_at(items, 1));
    let mut lines: Vec<String> = if asked.kind == "hash" {
        pairs(found)
            .into_iter()
            .map(|(field, value)| format!("- {}: {}", name_of(field), value_text(&bytes_of(value))))
            .collect()
    } else {
        found.iter().map(|member| format!("- {}", value_text(&bytes_of(member)))).collect()
    };
    let hidden = lines.len().saturating_sub(MOST_SHOWN);
    lines.truncate(MOST_SHOWN);
    if hidden > 0 {
        lines.push(format!(
            "{} more in this page are not shown: narrow them with match.",
            group_thousands(number_of_length(hidden))
        ));
    }
    Ok(PartRead {
        head: format!(
            "{} ({}, {}), from cursor {}:",
            key_text(&asked.key),
            asked.kind,
            counted(length, word, None),
            cursor_from(asked)?
        ),
        lines,
        next: (next != "0" && !next.is_empty()).then_some(next),
    })
}

fn range_part(asked: &PartAsked, length: f64, reply: &Json) -> ToolResult<PartRead> {
    let from = whole_from(asked)?;
    let items = reply_items(reply);
    let lines: Vec<String> = if asked.kind == "list" {
        items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                format!("- [{}] {}", js_number_text(from + number_of_length(index)), value_text(&bytes_of(item)))
            })
            .collect()
    } else {
        pairs(items)
            .into_iter()
            .map(|(member, score)| format!("- {} · score {}", value_text(&bytes_of(member)), reply_text(score)))
            .collect()
    };
    let word = if asked.kind == "list" { "element" } else { "member" };
    let shown = number_of_length(lines.len());
    Ok(PartRead {
        head: format!(
            "{} ({}, {}), from {}:",
            key_text(&asked.key),
            asked.kind,
            counted(length, word, None),
            group_thousands(from)
        ),
        lines,
        next: (from + shown < length && shown > 0.0).then(|| js_number_text(from + shown)),
    })
}

fn entry_line(entry: &Json) -> (String, String) {
    let items = reply_items(entry);
    let id = reply_text(reply_at(items, 0));
    let shown: Vec<String> = pairs(reply_items(reply_at(items, 1)))
        .into_iter()
        .map(|(field, value)| format!("{}: {}", name_of(field), value_text(&bytes_of(value))))
        .collect();
    let line = format!("- {id}: {{ {} }}", shown.join(", "));
    (id, line)
}

fn stream_part(asked: &PartAsked, length: f64, reply: &Json) -> ToolResult<PartRead> {
    let entries: Vec<(String, String)> = reply_items(reply).iter().map(entry_line).collect();
    let next = match entries.last() {
        Some((last, _)) if entries.len() == asked.count as usize => Some(format!("({last}")),
        _ => None,
    };
    Ok(PartRead {
        head: format!(
            "{} (stream, {}), from {}:",
            key_text(&asked.key),
            counted(length, "entry", Some("entries")),
            stream_from(asked)?
        ),
        lines: entries.into_iter().map(|(_, line)| line).collect(),
        next,
    })
}

/// The part, from the replies of [`part_requests`].
///
/// # Errors
/// [`super::program::Stop::Problem`] when `from` does not suit the key's type.
pub fn part_of(asked: &PartAsked, replies: &[Json]) -> ToolResult<PartRead> {
    let length = reply_number(reply_at(replies, 0)).unwrap_or(0.0);
    let reply = reply_at(replies, 1);
    match asked.kind.as_str() {
        "string" => string_part(asked, length, reply),
        "hash" => scan_part(asked, length, reply, "field"),
        "set" => scan_part(asked, length, reply, "member"),
        "list" | "zset" => range_part(asked, length, reply),
        _ => stream_part(asked, length, reply),
    }
}
