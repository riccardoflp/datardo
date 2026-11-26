//! Ported from `src/features/mcp/redis-key-tools.ts`
//! Feature: mcp.redis-key-tools
//!
//! The keys of a Redis database a page at a time (`redis_scan_keys`), what a key is (`redis_key_details`), and its
//! value a part at a time (`redis_read_value`). They send only `SCAN`, `TYPE`, `PTTL`, `OBJECT ENCODING`, `MEMORY
//! USAGE`, the length of a type and the reads of a part, in the database asked for (the engine selects it on the MCP
//! server's own client): never `KEYS`, never a write, never a command the assistant writes.

use super::arguments::{int_arg, key_arg, one_of_arg, redis_database_arg, string_arg, tool_connection};
use super::output_limits::{BOUNDS, ITEMS_ROOM, SCAN_CALLS, SCAN_COUNT, counted, fitted_items};
use super::tool::mongo::utc_text;
use super::tool::program::{Stop, ToolResult, ToolSession, problem};
use super::tool::redis::{
    RedisWhere, key_text, redis_call, redis_reply, reply_bytes, reply_items, reply_number, reply_text,
};
use super::tool::schemas::{
    ToolDeclaration, ToolGroupOf, connection_prop, end_of, group_of, integer_prop, key_prop, names_prop,
    redis_database_prop, step_in, string_prop,
};
use super::tool::units::{short_duration, size_text};
use super::tool::value_parts::{PartAsked, part_of, part_requests};
use super::types::{PropertySchema, ToolCall, ToolEnd, ToolGroup, ToolStep};
use crate::key::types::KNOWN_TYPES;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Context, Failure};
use datardo_shared::js::js_number_text;
use datardo_shared::json::{Bytes, Json};
use datardo_shared::text_units::group_thousands;
use serde_json::json;

/// A key of a database of a connection, as the tools find it.
struct KeyPlace {
    connection: ConnectionView,
    database: u32,
}

impl KeyPlace {
    fn place(&self) -> RedisWhere {
        RedisWhere { connection_name: self.connection.saved.name.clone(), database: self.database }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn place_of(session: &mut ToolSession<'_>) -> ToolResult<KeyPlace> {
    let connection = tool_connection(session, EngineName::Redis)?;
    let database = redis_database_arg(session.args, &connection)? as u32;
    Ok(KeyPlace { connection, database })
}

/// A word of a command: a text, or the bytes of a key.
fn word(text: &str) -> Bytes {
    Bytes::from(text)
}

fn replies(session: &mut ToolSession<'_>, place: &KeyPlace, sent: Vec<Vec<Bytes>>) -> ToolResult<Vec<Json>> {
    let requests =
        sent.into_iter().map(|words| redis_call(&place.connection.saved.id, place.database, words)).collect();
    let at = place.place();
    session.send(requests)?.iter().map(|reply| redis_reply(reply, &at).cloned()).collect()
}

/// `SCAN <cursor> MATCH <pattern> COUNT <n>`, with ` TYPE <type>` when a type is given; `n` is the limit, at most 500.
#[must_use]
pub fn scan_words(cursor: &str, pattern: &str, limit: f64, kind: Option<&str>) -> Vec<String> {
    let mut words = vec![
        "SCAN".to_owned(),
        cursor.to_owned(),
        "MATCH".to_owned(),
        pattern.to_owned(),
        "COUNT".to_owned(),
        js_number_text(limit.min(f64::from(SCAN_COUNT))),
    ];
    if let Some(kind) = kind {
        words.extend(["TYPE".to_owned(), kind.to_owned()]);
    }
    words
}

/// The keys a scan found, and the cursor it stopped at.
struct ScanFound {
    keys: Vec<Vec<u8>>,
    cursor: String,
}

#[allow(clippy::cast_precision_loss)]
fn scan(
    session: &mut ToolSession<'_>,
    place: &KeyPlace,
    start: &str,
    pattern: &str,
    limit: f64,
    kind: Option<&str>,
) -> ToolResult<ScanFound> {
    let mut keys: Vec<(String, Vec<u8>)> = vec![];
    let mut cursor = start.to_owned();
    for _ in 0..SCAN_CALLS {
        let words = scan_words(&cursor, pattern, limit, kind).iter().map(|each| word(each)).collect();
        let replied = replies(session, place, vec![words])?;
        let reply = replied.first().unwrap_or(&Json::Null);
        let items = reply_items(reply);
        cursor = reply_text(items.first().unwrap_or(&Json::Null));
        for key in reply_items(items.get(1).unwrap_or(&Json::Null)) {
            if let Some(bytes) = reply_bytes(key) {
                let text = key_text(&bytes);
                match keys.iter_mut().find(|(each, _)| *each == text) {
                    Some(found) => found.1 = bytes,
                    None => keys.push((text, bytes)),
                }
            }
        }
        if keys.len() as f64 >= limit || cursor == "0" {
            break;
        }
    }
    Ok(ScanFound { keys: keys.into_iter().map(|(_, bytes)| bytes).collect(), cursor })
}

fn f64_bounds(bound: [u32; 3]) -> [f64; 3] {
    bound.map(f64::from)
}

#[allow(clippy::cast_precision_loss)]
fn scan_keys(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let place = place_of(session)?;
    let pattern = string_arg(session.args, "pattern")?.unwrap_or_else(|| "*".to_owned());
    let kind = one_of_arg(session.args, "type", &KNOWN_TYPES)?;
    let start = string_arg(session.args, "cursor")?.unwrap_or_else(|| "0".to_owned());
    if start.is_empty() || !start.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(problem("cursor must be the cursor returned by redis_scan_keys."));
    }
    let limit = int_arg(session.args, "limit", f64_bounds(BOUNDS.keys))?;
    let found = scan(session, &place, &start, &pattern, limit, kind)?;
    let types: Vec<String> = if kind.is_none() {
        let sent = found.keys.iter().map(|key| vec![word("TYPE"), Bytes(key.clone())]).collect();
        replies(session, &place, sent)?.iter().map(reply_text).collect()
    } else {
        vec![]
    };
    let lines: Vec<String> = found
        .keys
        .iter()
        .enumerate()
        .map(|(index, key)| {
            let shown =
                kind.map(str::to_owned).or_else(|| types.get(index).cloned()).unwrap_or_else(|| "none".to_owned());
            format!("- {} · {shown}", key_text(key))
        })
        .collect();
    let fitted = fitted_items(&lines, ITEMS_ROOM);
    let complete = found.cursor == "0";
    let at = format!("{} db{}", place.connection.saved.name, place.database);
    let typed = kind.map_or_else(String::new, |kind| format!(" (type {kind})"));
    let ending = if complete { "the scan is complete." } else { "the scan is not finished." };
    let count = found.keys.len();
    let head = if count == 0 {
        format!(
            "{at}: no keys match {pattern}{typed}{}",
            if complete { ", the scan is complete." } else { " so far, the scan is not finished." }
        )
    } else {
        format!(
            "{at}: {} {} {pattern}{typed}, {ending}",
            counted(count as f64, "key", None),
            if count == 1 { "matches" } else { "match" }
        )
    };
    let foot = if fitted.left > 0 {
        vec![
            format!(
                "{} didn't fit in the output: scan again from the same cursor with a smaller limit.",
                counted(fitted.left as f64, "more key", Some("more keys"))
            ),
            format!("Cursor: {start}"),
        ]
    } else if complete {
        vec![]
    } else {
        vec![format!("Cursor: {}", found.cursor), "(pass it as cursor to go on from here)".to_owned()]
    };
    let mut text = vec![head];
    if !fitted.shown.is_empty() {
        text.push(String::new());
        text.extend(fitted.shown);
    }
    if !foot.is_empty() {
        text.push(String::new());
        text.extend(foot);
    }
    Ok(text.join("\n"))
}

/// The command that gives the length of a type, and the words of its line.
fn length_command(kind: &str) -> Option<(&'static str, &'static str)> {
    match kind {
        "string" => Some(("STRLEN", "Bytes")),
        "hash" => Some(("HLEN", "Fields")),
        "list" => Some(("LLEN", "Elements")),
        "set" => Some(("SCARD", "Members")),
        "zset" => Some(("ZCARD", "Members")),
        "stream" => Some(("XLEN", "Entries")),
        _ => None,
    }
}

fn missing_key(key: &[u8], place: &KeyPlace) -> Stop {
    problem(format!(
        "The key {} doesn't exist in db{} of {}: use redis_scan_keys.",
        key_text(key),
        place.database,
        place.connection.saved.name
    ))
}

/// `Expiry: in 59 m 12 s (2026-11-18T10:20:30Z)`, or `Expiry: none (the key is persistent)`.
///
/// # Errors
/// When `Date` cannot hold the time it expires at.
pub fn expiry_line(time_left_ms: Option<f64>, now: f64) -> Result<String, Failure> {
    match time_left_ms {
        Some(left) if left >= 0.0 => {
            Ok(format!("Expiry: in {} ({})", short_duration(left / 1000.0), utc_text(now + left)?))
        }
        _ => Ok("Expiry: none (the key is persistent)".to_owned()),
    }
}

#[allow(clippy::float_cmp)]
fn key_details(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let place = place_of(session)?;
    let key = key_arg(session.args)?;
    let with_key = |words: &[&str]| -> Vec<Bytes> {
        words.iter().map(|each| word(each)).chain(std::iter::once(Bytes(key.clone()))).collect()
    };
    let replied = replies(
        session,
        &place,
        vec![
            with_key(&["TYPE"]),
            with_key(&["PTTL"]),
            with_key(&["OBJECT", "ENCODING"]),
            with_key(&["MEMORY", "USAGE"]),
        ],
    )?;
    let null = Json::Null;
    let at = |index: usize| replied.get(index).unwrap_or(&null);
    let (kind, time_left, encoding, memory) = (at(0), at(1), at(2), at(3));
    let type_name = reply_text(kind);
    if type_name == "none" || reply_number(time_left) == Some(-2.0) {
        return Err(missing_key(&key, &place));
    }
    let length = length_command(&type_name);
    let count = match length {
        None => None,
        Some((command, _)) => replies(session, &place, vec![with_key(&[command])])?.into_iter().next(),
    };
    let bytes = reply_number(memory);
    let mut lines = vec![
        format!("{} in db{} of {}", key_text(&key), place.database, place.connection.saved.name),
        format!("Type: {type_name}"),
    ];
    let encoding = reply_text(encoding);
    if !encoding.is_empty() {
        lines.push(format!("Encoding: {encoding}"));
    }
    if let Some((_, label)) = length {
        lines.push(format!("{label}: {}", group_thousands(count.as_ref().and_then(reply_number).unwrap_or(0.0))));
    }
    lines.push(format!("Memory: {}", bytes.map_or_else(|| "unknown".to_owned(), size_text)));
    lines.push(expiry_line(reply_number(time_left), session.context.now)?);
    Ok(lines.join("\n"))
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn read_value(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let place = place_of(session)?;
    let key = key_arg(session.args)?;
    let matching = string_arg(session.args, "match")?;
    let count = int_arg(session.args, "count", f64_bounds(BOUNDS.items))?;
    let replied = replies(session, &place, vec![vec![word("TYPE"), Bytes(key.clone())]])?;
    let type_name = reply_text(replied.first().unwrap_or(&Json::Null));
    if type_name == "none" {
        return Err(missing_key(&key, &place));
    }
    if !KNOWN_TYPES.contains(&type_name.as_str()) {
        return Err(problem(format!(
            "The value of {} (type {type_name}) can't be read: Datardo doesn't show the values of module types.",
            key_text(&key)
        )));
    }
    if matching.is_some() && type_name != "hash" && type_name != "set" {
        return Err(problem("match is for hashes and sets."));
    }
    let from = string_arg(session.args, "from")?;
    let asked = PartAsked {
        connection: place.connection.saved.id.clone(),
        database: place.database,
        key,
        kind: type_name,
        from,
        count: count as u32,
        matching,
    };
    let requests = part_requests(&asked)?;
    let at = place.place();
    let read: Vec<Json> =
        session.send(requests)?.iter().map(|reply| redis_reply(reply, &at).cloned()).collect::<ToolResult<_>>()?;
    let part = part_of(&asked, &read)?;
    let end = part.next.map_or_else(|| "That is the end of the value.".to_owned(), |next| format!("Next: from {next}"));
    let mut lines = vec![part.head];
    lines.extend(part.lines);
    lines.push(String::new());
    lines.push(end);
    Ok(lines.join("\n"))
}

/// A string with its default and its description.
fn string_with_default(otherwise: &str, description: &str) -> PropertySchema {
    PropertySchema { default: Some(json!(otherwise)), ..string_prop(description) }
}

fn declarations() -> Vec<ToolDeclaration> {
    vec![
        ToolDeclaration {
            name: "redis_scan_keys",
            title: "Scan the keys of a Redis database".to_owned(),
            description: "The keys of a Redis database that match a pattern, and their types, found with SCAN from a cursor (never KEYS). Call it again with the cursor it returns to go on.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", redis_database_prop()),
                ("pattern", string_with_default("*", "A glob-style pattern, e.g. orders:*.")),
                ("type", names_prop(&KNOWN_TYPES, "Only the keys of this type.")),
                ("cursor", string_with_default("0", "The cursor returned by the last call; 0 to start.")),
                ("limit", integer_prop(1.0, 1000.0, 100.0, "Keys to find.")),
            ],
            required: vec!["connection"],
            reads_data: false,
            run: scan_keys,
        },
        ToolDeclaration {
            name: "redis_key_details",
            title: "Describe a Redis key".to_owned(),
            description: "A key's type, encoding, number of fields, elements, members or entries (bytes for a string), memory used and expiry. Never its value.".to_owned(),
            properties: vec![("connection", connection_prop()), ("database", redis_database_prop()), ("key", key_prop())],
            required: vec!["connection", "key"],
            reads_data: false,
            run: key_details,
        },
        ToolDeclaration {
            name: "redis_read_value",
            title: "Read the value of a Redis key".to_owned(),
            description: "A part of the value of a key: bytes of a string, fields of a hash, elements of a list, members of a set or of a sorted set with their scores, entries of a stream; then where the next part starts (pass it as from).".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", redis_database_prop()),
                ("key", key_prop()),
                ("from", string_prop("Where the part starts: a byte offset, a cursor, an index, a rank or an entry ID.")),
                ("count", integer_prop(1.0, 100.0, 20.0, "Fields, elements, members or entries to read.")),
                ("match", string_prop("A pattern for the fields of a hash or the members of a set.")),
            ],
            required: vec!["connection", "key"],
            reads_data: true,
            run: read_value,
        },
    ]
}

/// The step of a call of a tool of this group.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn step(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step_in(&declarations(), context, call)
}

/// The tools of this group.
#[must_use]
pub fn group() -> ToolGroupOf {
    group_of(ToolGroup::RedisKeyTools, &declarations(), step)
}

/// Feature: mcp.redis-key-tools — what the tool of a call sends next, given the replies so far, or its end.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn request(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step(context, call)
}

/// Feature: mcp.redis-key-tools — the text of the answer once every round's replies are in; `None` before.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn parse(context: &Context, call: &ToolCall) -> Result<Option<ToolEnd>, Failure> {
    Ok(end_of(&request(context, call)?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    mod mcp_redis_key_tools {
        use super::super::*;
        use crate::mcp::read_data::offered_tools;
        use crate::mcp::testing::{
            Driven, NOW, Replies, StateOptions, answer_of, bytes, drive, failure_of, mcp_state, ported_step, words_of,
        };
        use datardo_shared::engine_request::EngineRequest;
        use datardo_shared::json::bytes_json;

        const READS: [&str; 17] = [
            "SCAN", "TYPE", "PTTL", "OBJECT", "MEMORY", "STRLEN", "HLEN", "LLEN", "SCARD", "ZCARD", "XLEN", "GETRANGE",
            "HSCAN", "SSCAN", "LRANGE", "ZRANGE", "XRANGE",
        ];

        type Reply = Box<dyn Fn(&[String]) -> Option<Json>>;

        fn key_of(kind: &'static str, more: impl Fn(&[String]) -> Option<Json> + 'static) -> Reply {
            Box::new(move |words| if words[0] == "TYPE" { Some(bytes(kind)) } else { more(words) })
        }

        fn run(tool: &str, args: Json, reply: &Reply) -> Driven {
            drive(ported_step, tool, args, &Replies::redis(|words, _| reply(words)), mcp_state(StateOptions::default()))
        }

        fn run_without(tool: &str, args: Json) -> Driven {
            drive(ported_step, tool, args, &Replies::default(), mcp_state(StateOptions::default()))
        }

        fn sent_words(driven: &Driven) -> Vec<Vec<String>> {
            driven
                .sent
                .iter()
                .map(|each| match &each.request {
                    EngineRequest::Redis(request) => words_of(request),
                    EngineRequest::Mongodb(_) => vec![],
                })
                .collect()
        }

        fn only_reads(driven: &Driven) {
            for words in sent_words(driven) {
                assert!(READS.contains(&words.first().map_or("", String::as_str)));
            }
        }

        fn keys(from: usize, count: usize) -> Json {
            Json::Array((from..from + count).map(|index| bytes(&format!("orders:{index}"))).collect())
        }

        fn strings(words: &[&str]) -> Vec<String> {
            words.iter().map(|word| (*word).to_owned()).collect()
        }

        #[test]
        fn scans_with_scan_its_count_the_limit_up_to_500() {
            assert_eq!(
                scan_words("0", "orders:*", 100.0, Some("hash")),
                strings(&["SCAN", "0", "MATCH", "orders:*", "COUNT", "100", "TYPE", "hash"])
            );
            assert_eq!(
                scan_words("0", "orders:*", 1000.0, None),
                strings(&["SCAN", "0", "MATCH", "orders:*", "COUNT", "500"])
            );
        }

        #[test]
        fn lists_the_keys_of_a_page_with_their_type_and_the_cursor_to_go_on() {
            let reply: Reply = Box::new(|_| Some(Json::Array(vec![bytes("4096"), keys(0, 100)])));
            let driven = run(
                "redis_scan_keys",
                json!({ "connection": "Cache local", "pattern": "orders:*", "type": "hash" }),
                &reply,
            );
            let text = answer_of(&driven);
            assert_eq!(
                sent_words(&driven)[0],
                strings(&["SCAN", "0", "MATCH", "orders:*", "COUNT", "100", "TYPE", "hash"])
            );
            assert_eq!(
                text.split('\n').next().unwrap(),
                "Cache local db0: 100 keys match orders:* (type hash), the scan is not finished."
            );
            assert!(text.contains("- orders:42 · hash"));
            assert!(text.ends_with("Cursor: 4096\n(pass it as cursor to go on from here)"));
            only_reads(&driven);
        }

        #[test]
        fn says_a_complete_scan_and_gives_no_cursor() {
            let reply: Reply = Box::new(|words| {
                Some(if words[0] == "SCAN" { Json::Array(vec![bytes("0"), keys(0, 2)]) } else { bytes("string") })
            });
            let text = answer_of(&run(
                "redis_scan_keys",
                json!({ "connection": "Cache local", "pattern": "orders:*" }),
                &reply,
            ));
            assert!(text.contains("2 keys match orders:*, the scan is complete."));
            assert!(text.contains("- orders:1 · string"));
            assert!(!text.contains("Cursor"));
        }

        #[test]
        fn says_an_empty_answer_of_20_calls_is_not_the_end() {
            let reply: Reply = Box::new(|_| Some(json!([bytes("77"), []])));
            let driven = run("redis_scan_keys", json!({ "connection": "Cache local", "pattern": "orders:*" }), &reply);
            let text = answer_of(&driven);
            assert_eq!(driven.sent.len(), 20);
            assert_eq!(
                text.split('\n').next().unwrap(),
                "Cache local db0: no keys match orders:* so far, the scan is not finished."
            );
            assert!(text.contains("Cursor: 77"));
        }

        #[test]
        fn lists_whole_pages_and_gives_back_the_starting_cursor_when_they_do_not_fit() {
            let long = |index: usize| bytes(&format!("orders:{}:{index}", "x".repeat(2000)));
            let reply: Reply =
                Box::new(move |_| Some(Json::Array(vec![bytes("99"), Json::Array((0..40).map(long).collect())])));
            let text = answer_of(&run(
                "redis_scan_keys",
                json!({ "connection": "Cache local", "pattern": "orders:*", "type": "hash", "cursor": "12", "limit": 1 }),
                &reply,
            ));
            let ending = " more keys didn't fit in the output: scan again from the same cursor with a smaller limit.\nCursor: 12";
            assert!(text.ends_with(ending));
            let before = &text[..text.len() - ending.len()];
            let digits = before.rsplit('\n').next().unwrap();
            assert!(!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()));
        }

        #[test]
        fn refuses_a_type_it_does_not_know_and_a_cursor_that_is_not_digits() {
            assert_eq!(
                failure_of(&run_without("redis_scan_keys", json!({ "connection": "Cache local", "type": "json" }))),
                "type must be one of string, hash, list, set, zset, stream."
            );
            assert_eq!(
                failure_of(&run_without("redis_scan_keys", json!({ "connection": "Cache local", "cursor": "abc" }))),
                "cursor must be the cursor returned by redis_scan_keys."
            );
        }

        #[test]
        fn describes_a_hash_its_type_encoding_fields_memory_and_expiry() {
            let reply = key_of("hash", |words| match words[0].as_str() {
                "PTTL" => Some(json!(3_552_000)),
                "OBJECT" => Some(bytes("listpack")),
                "MEMORY" => Some(json!(1229)),
                "HLEN" => Some(json!(12)),
                _ => None,
            });
            let driven = run("redis_key_details", json!({ "connection": "Cache local", "key": "orders:42" }), &reply);
            assert_eq!(
                answer_of(&driven),
                [
                    "orders:42 in db0 of Cache local",
                    "Type: hash",
                    "Encoding: listpack",
                    "Fields: 12",
                    "Memory: 1.2 KB",
                    "Expiry: in 59 m 12 s (2025-11-17T18:19:12Z)",
                ]
                .join("\n")
            );
            assert_eq!(expiry_line(Some(-1.0), NOW).unwrap(), "Expiry: none (the key is persistent)");
            only_reads(&driven);
        }

        #[test]
        fn refuses_a_key_that_does_not_exist_in_both_tools() {
            let sentence = "The key orders:42 doesn't exist in db0 of Cache local: use redis_scan_keys.";
            let none = key_of("none", |words| Some(if words[0] == "PTTL" { json!(-2) } else { Json::Null }));
            assert_eq!(
                failure_of(&run(
                    "redis_key_details",
                    json!({ "connection": "Cache local", "key": "orders:42" }),
                    &none
                )),
                sentence
            );
            assert_eq!(
                failure_of(&run("redis_read_value", json!({ "connection": "Cache local", "key": "orders:42" }), &none)),
                sentence
            );
        }

        #[test]
        fn gives_the_type_of_a_module_as_the_server_names_it_without_a_length_and_refuses_its_value() {
            let module = key_of("ReJSON-RL", |words| match words[0].as_str() {
                "PTTL" => Some(json!(-1)),
                "OBJECT" => Some(bytes("raw")),
                "MEMORY" => Some(json!(300)),
                _ => None,
            });
            let text = answer_of(&run(
                "redis_key_details",
                json!({ "connection": "Cache local", "key": "orders:idx" }),
                &module,
            ));
            assert!(text.contains("Type: ReJSON-RL"));
            for word in ["Fields", "Elements", "Members", "Entries", "Bytes"] {
                assert!(!text.contains(word));
            }
            assert_eq!(
                failure_of(&run(
                    "redis_read_value",
                    json!({ "connection": "Cache local", "key": "orders:idx" }),
                    &module
                )),
                "The value of orders:idx (type ReJSON-RL) can't be read: Datardo doesn't show the values of module types."
            );
        }

        #[test]
        fn reads_a_string_of_10_240_bytes_in_parts() {
            let value = "a".repeat(10_240);
            let string = key_of("string", move |words| {
                if words[0] == "STRLEN" {
                    return Some(json!(10_240));
                }
                let from: usize = words[2].parse().unwrap();
                let to: usize = words[3].parse().unwrap();
                Some(bytes(&value[from.min(value.len())..(to + 1).min(value.len())]))
            });
            let first = answer_of(&run(
                "redis_read_value",
                json!({ "connection": "Cache local", "key": "orders:42:note" }),
                &string,
            ));
            assert_eq!(first.split('\n').next().unwrap(), "orders:42:note (string, 10,240 bytes), bytes 0–3,999:");
            assert!(first.ends_with("Next: from 4000"));
            let last = answer_of(&run(
                "redis_read_value",
                json!({ "connection": "Cache local", "key": "orders:42:note", "from": "8000" }),
                &string,
            ));
            assert!(last.ends_with("That is the end of the value."));
        }

        #[test]
        fn reads_a_hash_page_by_page_and_shows_100_fields_of_a_page_returned_whole() {
            let hash = key_of("hash", |words| {
                Some(if words[0] == "HLEN" {
                    json!(512)
                } else {
                    Json::Array(vec![bytes("96"), Json::Array(vec![bytes("status"), bytes("paid")])])
                })
            });
            let text =
                answer_of(&run("redis_read_value", json!({ "connection": "Cache local", "key": "orders:42" }), &hash));
            assert!(text.contains("- status: \"paid\""));
            assert!(text.ends_with("Next: from 96"));
            let whole = key_of("hash", |words| {
                Some(if words[0] == "HLEN" {
                    json!(512)
                } else {
                    let fields = (0..512).flat_map(|index| [bytes(&format!("f{index}")), bytes("v")]).collect();
                    Json::Array(vec![bytes("0"), Json::Array(fields)])
                })
            });
            let all =
                answer_of(&run("redis_read_value", json!({ "connection": "Cache local", "key": "orders:42" }), &whole));
            assert!(all.contains("412 more in this page are not shown: narrow them with match."));
            assert!(all.ends_with("That is the end of the value."));
        }

        #[test]
        fn reads_a_list_a_sorted_set_and_a_stream() {
            let list = key_of("list", |words| Some(if words[0] == "LLEN" { json!(1) } else { json!([bytes("a")]) }));
            assert!(
                answer_of(&run("redis_read_value", json!({ "connection": "Cache local", "key": "l" }), &list))
                    .contains("- [0] \"a\"")
            );
            let zset = key_of("zset", |words| {
                Some(if words[0] == "ZCARD" { json!(1) } else { json!([bytes("ada"), bytes("12.5")]) })
            });
            assert!(
                answer_of(&run("redis_read_value", json!({ "connection": "Cache local", "key": "z" }), &zset))
                    .contains("- \"ada\" · score 12.5")
            );
            let stream = key_of("stream", |words| {
                Some(if words[0] == "XLEN" {
                    json!(1)
                } else {
                    json!([[
                        bytes("1700000000000-0"),
                        [bytes("status"), bytes("paid"), bytes("total"), bytes("42.50")]
                    ]])
                })
            });
            assert!(
                answer_of(&run("redis_read_value", json!({ "connection": "Cache local", "key": "s" }), &stream))
                    .contains("- 1700000000000-0: { status: \"paid\", total: \"42.50\" }")
            );
        }

        #[test]
        fn returns_a_value_that_is_not_utf_8_as_hex() {
            let list = key_of("list", |words| {
                Some(if words[0] == "LLEN" { json!(1) } else { Json::Array(vec![bytes_json(&[0xff, 0xfe])]) })
            });
            let text = answer_of(&run("redis_read_value", json!({ "connection": "Cache local", "key": "l" }), &list));
            assert!(text.contains("- [0] hex:fffe"));
        }

        #[test]
        fn refuses_match_on_other_types_and_a_from_it_cannot_read() {
            let list = key_of("list", |_| Some(json!(0)));
            assert_eq!(
                failure_of(&run(
                    "redis_read_value",
                    json!({ "connection": "Cache local", "key": "l", "match": "a*" }),
                    &list
                )),
                "match is for hashes and sets."
            );
            assert_eq!(
                failure_of(&run(
                    "redis_read_value",
                    json!({ "connection": "Cache local", "key": "l", "from": "x" }),
                    &list
                )),
                "from must be a whole number for a string, a list or a sorted set."
            );
            let stream = key_of("stream", |_| Some(json!(0)));
            assert_eq!(
                failure_of(&run(
                    "redis_read_value",
                    json!({ "connection": "Cache local", "key": "s", "from": "x" }),
                    &stream
                )),
                "from must be an entry ID like 1700000000000-0 for a stream."
            );
        }

        #[test]
        fn offers_the_scan_and_the_details_without_read_data_not_the_value() {
            let offered: Vec<String> = offered_tools(&group().tools, false).into_iter().map(|tool| tool.name).collect();
            assert!(offered.contains(&"redis_scan_keys".to_owned()));
            assert!(offered.contains(&"redis_key_details".to_owned()));
            assert!(!offered.contains(&"redis_read_value".to_owned()));
        }
    }
}
