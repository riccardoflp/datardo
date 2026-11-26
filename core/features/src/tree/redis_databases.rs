//! Ported from `src/features/tree/redis-databases.ts`
//! Feature: tree.redis-databases
//!
//! Reads how many databases a Redis server has (`CONFIG GET databases`) and how many keys each holds (`INFO
//! keyspace`): the counts the server keeps, with no key scanned. When `CONFIG` is refused, the number of databases is
//! the highest of `INFO keyspace` plus one, and at least 16; no error is shown.

use super::types::{RedisDatabase, RedisDatabases, failure_of, is_object, text_arg};
use datardo_shared::js::{js_trim, string_to_number, text_decode};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisRequest, redis_command};
use datardo_shared::feature::{Context, Decided, FailedRequests, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, json_bytes, to_json};
use datardo_shared::state::JsNumber;
use std::collections::HashMap;

/// How many databases a Redis server has unless it says otherwise.
pub const DEFAULT_DATABASE_COUNT: u32 = 16;

/// How long the server may take for each request, in ms (R9.2; Datardo's choice).
pub const REDIS_TIME_LIMIT_MS: u64 = 5000;

/// The longest list JavaScript can make (`Array.from` throws beyond it).
const MOST_ARRAY_LENGTH: f64 = 4_294_967_295.0;

/// Feature: tree.redis-databases, as the runner starts it.
pub const REDIS_DATABASES: ReadFeature =
    ReadFeature { id: "tree.redis-databases", request: start, parse: parse_json, after: None };

/// `INFO keyspace`, then `CONFIG GET databases`.
#[must_use]
pub fn redis_databases_requests() -> Vec<RedisRequest> {
    vec![
        RedisRequest { time_limit_ms: Some(REDIS_TIME_LIMIT_MS), ..redis_command(0, &["INFO", "keyspace"]) },
        RedisRequest { time_limit_ms: Some(REDIS_TIME_LIMIT_MS), ..redis_command(0, &["CONFIG", "GET", "databases"]) },
    ]
}

/// Feature: tree.redis-databases — the requests for `args.connection`.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    let connection = ConnectionId::from(text_arg(args, "connection", ""));
    // `CONFIG` refused (an ACL, a hosted service) gives the number from `INFO keyspace`, with no error shown (`parse`).
    ReadRequest::Engine {
        requests: redis_databases_requests()
            .into_iter()
            .map(|each| ConnectionRequest { connection: connection.clone(), request: EngineRequest::Redis(each) })
            .collect(),
        failed_requests: Some(FailedRequests::AreReplies),
    }
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

/// The text of a reply: bytes read as UTF-8, a text as it is, anything else empty.
fn text_of(reply: Option<&Json>) -> String {
    let Some(reply) = reply else {
        return String::new();
    };
    match json_bytes(reply) {
        Some(bytes) => text_decode(&bytes),
        None => reply.as_str().unwrap_or_default().to_owned(),
    }
}

fn whole_number(value: Option<&str>) -> f64 {
    let number = value.map_or(f64::NAN, string_to_number);
    if number.is_finite() { number } else { 0.0 }
}

/// The part of a line after `db<digits>:`, as `/^db(\d+):(.*)$/u` finds it: the digits and the rest, which holds no
/// line terminator.
fn keyspace_line(line: &str) -> Option<(&str, &str)> {
    let after = line.strip_prefix("db")?;
    let digits_end = after.find(|each: char| !each.is_ascii_digit()).unwrap_or(after.len());
    let (digits, rest) = after.split_at(digits_end);
    let rest = rest.strip_prefix(':')?;
    if digits.is_empty() || rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    Some((digits, rest))
}

/// The databases `INFO keyspace` names: `db0:keys=1204,expires=310,avg_ttl=86400000` and parts it does not know.
#[must_use]
pub fn keyspace_of(info: &str) -> Vec<RedisDatabase> {
    info.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter_map(|line| keyspace_line(js_trim(line)))
        .map(|(digits, rest)| {
            let mut fields: HashMap<String, String> = HashMap::new();
            for part in rest.split(',') {
                // As `slice(0, indexOf('='))`: without `=`, the part less its last code unit, which then names no
                // field this reads when that unit is half of a character.
                let (name, value) = match part.split_once('=') {
                    Some((name, value)) => (Some(name), value),
                    None => {
                        let mut characters = part.chars();
                        let last = characters.next_back();
                        let name = if last.is_some_and(|last| last.len_utf16() == 2) {
                            None
                        } else {
                            Some(characters.as_str())
                        };
                        (name, part)
                    }
                };
                if let Some(name) = name {
                    fields.insert(js_trim(name).to_owned(), js_trim(value).to_owned());
                }
            }
            let field = |name: &str| whole_number(fields.get(name).map(String::as_str));
            RedisDatabase {
                number: JsNumber(string_to_number(digits)),
                keys: JsNumber(field("keys")),
                expires: JsNumber(field("expires")),
                average_ttl_ms: JsNumber(field("avg_ttl")),
            }
        })
        .collect()
}

/// The value of `CONFIG GET databases`, as an array (RESP2) or a map (RESP3); `None` when refused.
#[must_use]
pub fn configured_count(reply: Option<&Json>) -> Option<f64> {
    if reply.and_then(failure_of).is_some() {
        return None;
    }
    let pairs: Vec<(Option<&Json>, Option<&Json>)> = match reply {
        Some(Json::Array(items)) => {
            items.iter().step_by(2).enumerate().map(|(at, name)| (Some(name), items.get(at * 2 + 1))).collect()
        }
        Some(map) if is_object(map) && map.get("kind").and_then(Json::as_str) == Some("map") => {
            match map.get("entries").and_then(Json::as_array) {
                Some(entries) => entries.iter().map(|pair| (pair.get(0), pair.get(1))).collect(),
                None => Vec::new(),
            }
        }
        _ => Vec::new(),
    };
    let value = pairs.into_iter().find(|(name, _)| text_of(*name) == "databases").and_then(|(_, value)| value);
    let text = text_of(value);
    let count = if text.is_empty() { f64::NAN } else { string_to_number(&text) };
    (count.is_finite() && count.fract() == 0.0 && count > 0.0).then_some(count)
}

/// Feature: tree.redis-databases — every database from 0 to the number the server has, with its keys, its keys with
/// an expiry and their average time to live; a database `INFO keyspace` does not name has 0 keys.
///
/// # Errors
/// The server's message, when `INFO keyspace` failed; `Invalid array length` for more databases than a list holds.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<RedisDatabases> {
    let info = replies.first().map(Reply::to_json);
    let config = replies.get(1).map(Reply::to_json);
    if let Some(failure) = info.as_ref().and_then(failure_of) {
        return Err(Failure::new(failure));
    }
    let named = keyspace_of(&text_of(info.as_ref()));
    let highest = named.iter().map(|each| each.number.0).fold(-1.0, f64::max);
    let count =
        configured_count(config.as_ref()).unwrap_or_else(|| f64::from(DEFAULT_DATABASE_COUNT).max(highest + 1.0));
    let mut by_number: HashMap<u64, RedisDatabase> = HashMap::new();
    for each in &named {
        by_number.insert(each.number.0.to_bits(), *each);
    }
    let length = count.max(highest + 1.0);
    if length > MOST_ARRAY_LENGTH {
        return Err(Failure::new("Invalid array length"));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let length = length as u32;
    let databases: Vec<RedisDatabase> = (0..length)
        .map(|number| {
            let number = f64::from(number);
            by_number.get(&number.to_bits()).copied().unwrap_or(RedisDatabase {
                number: JsNumber(number),
                keys: JsNumber(0.0),
                expires: JsNumber(0.0),
                average_ttl_ms: JsNumber(0.0),
            })
        })
        .collect();
    Ok(RedisDatabases { count: u64::from(length), databases })
}

fn parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    parse(replies, args).map(|databases| to_json(&databases))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::testing::{context_of, default_state, failed, recorded_bytes, recorded_redis, redis_text};
    use datardo_shared::engine_request::RedisReply;
    use datardo_shared::json::Bytes;
    use serde_json::json;

    fn found(replies: &[Reply]) -> RedisDatabases {
        parse(replies, &Json::Null).unwrap_or_default()
    }

    mod tree_redis_databases {
        use super::*;

        #[test]
        fn asks_info_keyspace_and_config_get_databases_and_scans_no_key() {
            let read =
                request(&context_of("tree.redis-databases", default_state()), &json!({ "connection": "c-cache" }));
            let requests = match read {
                ReadRequest::Engine { requests, .. } => requests,
                ReadRequest::App { .. } => Vec::new(),
            };
            let commands: Vec<String> = requests
                .iter()
                .map(|each| match &each.request {
                    EngineRequest::Redis(redis) => {
                        redis.command.iter().map(|word| text_decode(word.as_slice())).collect::<Vec<_>>().join(" ")
                    }
                    EngineRequest::Mongodb(_) => String::new(),
                })
                .collect();
            assert_eq!(commands, ["INFO keyspace", "CONFIG GET databases"]);
        }

        #[test]
        fn db0_keys_1204_expires_310_avg_ttl_86400000_gives_database_0_with_1_204_keys_310_expiring_and_ignores_subexpiry()
         {
            assert_eq!(
                to_json(&keyspace_of("# Keyspace\r\ndb0:keys=1204,expires=310,avg_ttl=86400000,subexpiry=0\r\n")),
                json!([{ "number": 0, "keys": 1204, "expires": 310, "averageTtlMs": 86_400_000 }])
            );
        }

        #[test]
        fn every_database_up_to_the_answer_of_config_get_databases_those_with_no_line_with_0_keys_recorded_from_redis_7_4()
         {
            let found = found(&[
                recorded_bytes(include_bytes!("../../../../test/fixtures/replies/redis-7.4-info-keyspace.txt")),
                recorded_redis(include_str!("../../../../test/fixtures/replies/redis-7.4-config-get-databases.json")),
            ]);
            assert_eq!(found.count, 16);
            assert_eq!(found.databases.len(), 16);
            assert_eq!(
                found.databases.get(15).map(to_json),
                Some(json!({ "number": 15, "keys": 2, "expires": 1, "averageTtlMs": 0 }))
            );
            assert_eq!(
                found.databases.first().map(to_json),
                Some(json!({ "number": 0, "keys": 0, "expires": 0, "averageTtlMs": 0 }))
            );
        }

        #[test]
        fn config_get_databases_answered_as_an_array_resp2_says_32_databases() {
            let array = Reply::Redis(RedisReply::Array(vec![
                RedisReply::Bytes(Bytes::from_text("databases")),
                RedisReply::Bytes(Bytes::from_text("32")),
            ]));
            assert_eq!(found(&[redis_text("# Keyspace\r\n"), array]).count, 32);
        }

        #[test]
        fn when_config_is_refused_the_highest_database_of_info_keyspace_plus_one_at_least_16_and_no_error() {
            let refused = || failed("NOPERM User has no permissions to run the 'config|get' command");
            assert_eq!(found(&[redis_text("db3:keys=1,expires=0,avg_ttl=0\r\n"), refused()]).count, 16);
            assert_eq!(found(&[redis_text("db20:keys=1,expires=0,avg_ttl=0\r\n"), refused()]).count, 21);
        }

        #[test]
        fn a_server_with_no_key_at_all_gives_db0_to_db15_each_with_0_keys() {
            let found = found(&[redis_text("# Keyspace\r\n"), failed("refused")]);
            let lines: Vec<String> =
                found.databases.iter().map(|each| format!("{}:{}", each.number.0, each.keys.0)).collect();
            let expected: Vec<String> = (0..16).map(|index| format!("{index}:0")).collect();
            assert_eq!(lines, expected);
        }

        #[test]
        fn a_refused_config_get_is_given_to_parse_which_goes_on_with_the_keyspace_alone() {
            let read =
                request(&context_of("tree.redis-databases", default_state()), &json!({ "connection": "c-cache" }));
            assert!(matches!(read, ReadRequest::Engine { failed_requests: Some(FailedRequests::AreReplies), .. }));
        }
    }

    #[test]
    fn reads_the_parts_of_a_line_as_typescript_does() {
        let databases = keyspace_of("db2:keys= 0x10 ,expires,avg_ttl=abc\ndb:keys=1\n  db7:keys=3  \nxdb1:keys=1");
        assert_eq!(
            to_json(&databases),
            json!([
                { "number": 2, "keys": 16, "expires": 0, "averageTtlMs": 0 },
                { "number": 7, "keys": 3, "expires": 0, "averageTtlMs": 0 },
            ])
        );
        assert_eq!(
            configured_count(Some(&json!({ "kind": "map", "entries": [
            [Bytes::from_text("databases").to_json(), Bytes::from_text("8").to_json()]
        ] }))),
            Some(8.0)
        );
        assert_eq!(configured_count(Some(&json!([Bytes::from_text("databases").to_json()]))), None);
    }
}
