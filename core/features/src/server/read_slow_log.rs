//! Ported from `src/features/server/read-slow-log.ts`
//! Feature: server.read-slow-log
//!
//! The commands the server logged as slow (`SLOWLOG GET 1000`, the newest 1,000 entries, and `SLOWLOG LEN`), and the
//! threshold above which it logs (`CONFIG GET slowlog-log-slower-than`). The arguments that hold a password are
//! written `***` here, in the core, before an entry goes anywhere: a server before 7.0 logs `CONFIG SET requirepass`
//! and `MIGRATE … AUTH` with their password.

use super::types::{PartRead, number_of_reply, pairs_of, server_command, text_arg, text_of};
use super::unavailable::part_of;
use crate::console::secret_arguments::masked_arguments;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, RedisRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_number_text, serialize_opt_js_number};
use datardo_shared::json::{Bytes, Json, serialize_js_number, to_json};
use serde::Serialize;

pub use crate::runner::step_text::command_line;

/// How many entries are read, the newest first (Datardo's choice).
pub const SLOW_LOG_ENTRIES_READ: u32 = 1000;

/// What is read: the entries and their count; also the threshold; or the count alone (`server.slow-log-reset`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlowLogPart {
    /// `entries`.
    Entries,
    /// `entries-and-threshold`.
    EntriesAndThreshold,
    /// `length`.
    Length,
}

/// One command the server logged as slow.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlowLogEntry {
    /// A number that grows and is not used again until the server restarts.
    #[serde(serialize_with = "serialize_js_number")]
    pub id: f64,
    /// When the command ran, a Unix time in seconds.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// How long it took, in microseconds.
    #[serde(serialize_with = "serialize_js_number")]
    pub microseconds: f64,
    /// Its arguments, each secret written `***`; an argument the server cut keeps its `... (2048 more bytes)`.
    pub arguments: Vec<Bytes>,
    /// Its arguments on one line, as the runner writes a Redis step.
    pub command: String,
    /// The address of its client.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// Its name (since Redis 4.0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
}

/// The entries read, and how many the server has.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SlowLogEntries {
    /// The entries.
    pub entries: Vec<SlowLogEntry>,
    /// `SLOWLOG LEN`; `None` when it could not be read.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub length: Option<f64>,
}

/// `slowlog-log-slower-than`, in microseconds: a positive limit, 0 for every command, a negative number for off.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct SlowLogThreshold {
    /// The threshold.
    #[serde(serialize_with = "serialize_js_number")]
    pub microseconds: f64,
}

/// What a read of the slow log gives, by the part asked for.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct SlowLogRead {
    /// The entries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<PartRead<SlowLogEntries>>,
    /// The threshold.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<PartRead<Option<SlowLogThreshold>>>,
    /// The count alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<PartRead<JsNumber>>,
}

/// A number written as JavaScript writes it: `3`, never `3.0`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(transparent)]
pub struct JsNumber(#[serde(serialize_with = "serialize_js_number")] pub f64);

fn part_of_args(args: &Json) -> SlowLogPart {
    match text_arg(Some(args), "part").as_str() {
        "length" => SlowLogPart::Length,
        "entries-and-threshold" => SlowLogPart::EntriesAndThreshold,
        _ => SlowLogPart::Entries,
    }
}

/// The commands of a part, in the order [`parse`] reads their replies.
#[must_use]
pub fn slow_log_requests(part: SlowLogPart) -> Vec<RedisRequest> {
    let length = server_command(&["SLOWLOG", "LEN"]);
    if part == SlowLogPart::Length {
        return vec![length];
    }
    let count = js_number_text(f64::from(SLOW_LOG_ENTRIES_READ));
    let mut requests = vec![server_command(&["SLOWLOG", "GET", &count]), length];
    if part == SlowLogPart::EntriesAndThreshold {
        requests.push(server_command(&["CONFIG", "GET", "slowlog-log-slower-than"]));
    }
    requests
}

/// Feature: server.read-slow-log — `{ connection, part }`; the threshold only when the section is chosen and with
/// **Refresh**.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = ConnectionId::from(text_arg(Some(args), "connection").as_str());
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: slow_log_requests(part_of_args(args))
            .into_iter()
            .map(|each| ConnectionRequest { connection: connection.clone(), request: EngineRequest::Redis(each) })
            .collect(),
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// One entry of `SLOWLOG GET`, its secrets masked; `None` for a reply that is not an entry.
#[must_use]
pub fn entry_of(reply: &RedisReply) -> Option<SlowLogEntry> {
    let RedisReply::Array(items) = reply else {
        return None;
    };
    let words: Vec<Bytes> = match items.get(3) {
        Some(RedisReply::Array(words)) => {
            words.iter().filter_map(|word| word.bytes().map(|bytes| Bytes(bytes.to_vec()))).collect()
        }
        _ => Vec::new(),
    };
    let arguments = masked_arguments(&words);
    Some(SlowLogEntry {
        id: number_of_reply(items.first()).unwrap_or(0.0),
        time: number_of_reply(items.get(1)).unwrap_or(0.0),
        microseconds: number_of_reply(items.get(2)).unwrap_or(0.0),
        command: command_line(&arguments),
        arguments,
        client: items.get(4).map(|client| text_of(Some(client))),
        client_name: items.get(5).map(|name| text_of(Some(name))),
    })
}

fn entries_of(reply: Option<&RedisReply>, length: Option<&RedisReply>) -> SlowLogEntries {
    let entries = match reply {
        Some(RedisReply::Array(items)) => items.iter().filter_map(entry_of).collect(),
        _ => Vec::new(),
    };
    SlowLogEntries { entries, length: number_of_reply(length) }
}

fn threshold_of(reply: Option<&RedisReply>) -> Option<SlowLogThreshold> {
    let pairs = pairs_of(reply);
    let value = pairs.iter().find(|(name, _)| name == "slowlog-log-slower-than").and_then(|(_, value)| *value);
    number_of_reply(value).map(|microseconds| SlowLogThreshold { microseconds })
}

/// Feature: server.read-slow-log — the entries, the threshold or the count, each with its own sentence when refused.
#[must_use]
pub fn parse_read(replies: &[Reply], args: &Json) -> SlowLogRead {
    let part = part_of_args(args);
    if part == SlowLogPart::Length {
        let length = part_of("SLOWLOG LEN", replies.first(), |reply| JsNumber(number_of_reply(reply).unwrap_or(0.0)));
        return SlowLogRead { length: Some(length), ..SlowLogRead::default() };
    }
    let length = super::types::redis_of(replies.get(1));
    SlowLogRead {
        entries: Some(part_of("SLOWLOG GET", replies.first(), |reply| entries_of(reply, length))),
        threshold: (part == SlowLogPart::EntriesAndThreshold)
            .then(|| part_of("CONFIG GET", replies.get(2), threshold_of)),
        length: None,
    }
}

/// Feature: server.read-slow-log — [`parse_read`] as the JSON the window is given.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&parse_read(replies, args)))
}

#[cfg(test)]
mod tests {
    mod server_read_slow_log {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::server::slow_log::threshold_line;
        use crate::server::testing::{cache_local, commands_of, context_on_local, failed, json_of, recorded};
        use datardo_shared::engine_request::MapTag;
        use datardo_shared::js::text_decode;
        use serde_json::json;

        fn word(value: &str) -> RedisReply {
            RedisReply::Bytes(Bytes::from_text(value))
        }

        fn words(values: &[&str]) -> RedisReply {
            RedisReply::Array(values.iter().map(|value| word(value)).collect())
        }

        fn number(value: f64) -> RedisReply {
            RedisReply::Number(value)
        }

        fn redis(reply: RedisReply) -> Reply {
            Reply::Redis(reply)
        }

        fn threshold_reply(value: &str) -> Reply {
            redis(RedisReply::Map { kind: MapTag::Map, entries: vec![(word("slowlog-log-slower-than"), word(value))] })
        }

        fn decoded(arguments: &[Bytes]) -> Vec<String> {
            arguments.iter().map(|each| text_decode(each.as_slice())).collect()
        }

        fn entries(read: &SlowLogRead) -> Vec<SlowLogEntry> {
            read.entries.as_ref().and_then(PartRead::value).map(|value| value.entries.clone()).unwrap_or_default()
        }

        #[test]
        fn sends_slowlog_get_1000_and_slowlog_len_and_config_get_slowlog_log_slower_than_when_the_section_is_chosen() {
            let context = context_on_local("server.read-slow-log");
            let id = cache_local().saved.id;
            assert_eq!(
                commands_of(&request(&context, &json!({ "connection": id }))),
                ["SLOWLOG GET 1000", "SLOWLOG LEN"]
            );
            assert_eq!(
                commands_of(&request(&context, &json!({ "connection": id, "part": "entries-and-threshold" }))),
                ["SLOWLOG GET 1000", "SLOWLOG LEN", "CONFIG GET slowlog-log-slower-than"]
            );
            assert_eq!(
                commands_of(&request(&context, &json!({ "connection": id, "part": "length" }))),
                ["SLOWLOG LEN"]
            );
        }

        #[test]
        fn the_entry_14_gives_its_id_its_duration_lrange_queue_0_1_its_client_and_its_name() {
            let entry = entry_of(&RedisReply::Array(vec![
                number(14.0),
                number(1_794_924_309.0),
                number(12345.0),
                words(&["LRANGE", "queue", "0", "-1"]),
                word("10.0.0.7:52144"),
                word("orders-api"),
            ]));
            assert_match(
                &entry,
                &json!({ "id": 14, "time": 1_794_924_309, "microseconds": 12345, "command": "LRANGE queue 0 -1",
                         "client": "10.0.0.7:52144", "clientName": "orders-api" }),
            );
        }

        #[test]
        fn config_set_requirepass_s3cret_gives_config_set_requirepass_and_s3cret_is_nowhere_in_what_parse_returns() {
            let entry = RedisReply::Array(vec![
                number(3.0),
                number(1_794_924_309.0),
                number(50.0),
                words(&["CONFIG", "SET", "requirepass", "s3cret"]),
            ]);
            let read = parse_read(&[redis(RedisReply::Array(vec![entry])), redis(number(1.0))], &Json::Null);
            let first = entries(&read).remove(0);
            assert_eq!(first.command, "CONFIG SET requirepass ***");
            assert_eq!(decoded(&first.arguments), ["CONFIG", "SET", "requirepass", "***"]);
            let all: Vec<String> = entries(&read).iter().flat_map(|entry| decoded(&entry.arguments)).collect();
            assert!(!all.iter().any(|each| each.contains("s3cret")));
            assert!(!json_of(&read).to_string().contains("s3cret"));
        }

        #[test]
        fn the_passwords_of_auth_hello_auth_migrate_auth_and_acl_setuser_are_masked_too() {
            let command = |values: &[&str]| {
                entry_of(&RedisReply::Array(vec![number(1.0), number(1.0), number(1.0), words(values)]))
                    .map(|entry| entry.command)
                    .unwrap_or_default()
            };
            assert_eq!(command(&["AUTH", "app", "pw"]), "AUTH app ***");
            assert_eq!(command(&["AUTH", "pw"]), "AUTH ***");
            assert_eq!(command(&["HELLO", "3", "AUTH", "app", "pw"]), "HELLO 3 AUTH app ***");
            assert_eq!(
                command(&["MIGRATE", "h", "6379", "", "0", "5000", "AUTH", "pw", "KEYS", "a"]),
                "MIGRATE h 6379 \"\" 0 5000 AUTH *** KEYS a"
            );
            assert_eq!(command(&["ACL", "SETUSER", "app", "on", ">pw"]), "ACL SETUSER app on ***");
            assert_eq!(
                command(&["CONFIG", "SET", "masterauth", "pw", "maxmemory", "1gb"]),
                "CONFIG SET masterauth *** maxmemory 1gb"
            );
        }

        #[test]
        fn an_argument_the_server_cut_is_shown_with_its_2048_more_bytes_recorded_from_redis_7_4() {
            let Reply::Redis(RedisReply::Array(replies)) = recorded("redis-7.4-server-slowlog.json") else {
                panic!("not an array")
            };
            let replies: Vec<Reply> = replies.into_iter().map(Reply::Redis).collect();
            let read =
                parse_read(&replies, &json!({ "connection": cache_local().saved.id, "part": "entries-and-threshold" }));
            assert!(read.entries.as_ref().is_some_and(|entries| entries.value().is_some()));
            let value = entries(&read);
            let ids: Vec<f64> = value.iter().map(|entry| entry.id).collect();
            assert_eq!(ids, [6.0, 5.0, 4.0, 3.0, 2.0, 1.0]);
            let set = value.iter().find(|entry| entry.command.starts_with("SET ")).unwrap();
            assert!(text_decode(set.arguments.last().unwrap().as_slice()).ends_with("... (2048 more bytes)"));
            assert_eq!(decoded(&value[0].arguments).last().unwrap(), "... (11 more arguments)");
            assert_match(
                &value.iter().find(|entry| entry.command == "LRANGE server:queue 0 -1"),
                &json!({ "client": "172.17.0.1:35752", "clientName": "orders-api" }),
            );
            assert_eq!(json_of(&read.threshold), json!({ "kind": "read", "value": { "microseconds": 10000 } }));
        }

        #[test]
        fn a_threshold_of_10000_is_10_ms_0_every_command_1_off() {
            let part = json!({ "part": "entries-and-threshold" });
            let line = |value: &str| {
                let read = parse_read(
                    &[redis(RedisReply::Array(Vec::new())), redis(number(0.0)), threshold_reply(value)],
                    &part,
                );
                threshold_line(read.threshold.as_ref())
            };
            assert_eq!(
                line("10000").as_deref(),
                Some("The server logs the commands that take longer than 10 ms (slowlog-log-slower-than 10000).")
            );
            assert_eq!(line("0").as_deref(), Some("The server logs every command (slowlog-log-slower-than 0)."));
            assert_eq!(
                line("-1").as_deref(),
                Some("The slow log is off (slowlog-log-slower-than -1): no command is logged.")
            );
            let flat = parse_read(
                &[
                    redis(RedisReply::Array(Vec::new())),
                    redis(number(0.0)),
                    redis(RedisReply::Array(vec![word("slowlog-log-slower-than"), word("250")])),
                ],
                &part,
            );
            assert_eq!(json_of(&flat.threshold), json!({ "kind": "read", "value": { "microseconds": 250 } }));
        }

        #[test]
        fn with_4_096_entries_on_the_server_the_1_000_read_and_slowlog_len_4_096_are_kept() {
            let list: Vec<RedisReply> = (0..1000)
                .map(|index| {
                    RedisReply::Array(vec![
                        number(f64::from(4096 - index)),
                        number(1_794_924_309.0),
                        number(10.0),
                        words(&["GET", "k"]),
                    ])
                })
                .collect();
            let read = parse_read(&[redis(RedisReply::Array(list)), redis(number(4096.0))], &Json::Null);
            let value = read.entries.as_ref().and_then(PartRead::value).unwrap();
            assert_eq!((value.entries.len(), value.length), (1000, Some(4096.0)));
        }

        #[test]
        fn slowlog_get_refused_gives_its_sentence_and_no_entries_config_get_refused_alone_keeps_the_entries() {
            let part = json!({ "part": "entries-and-threshold" });
            let refused = parse_read(&[failed("NOPERM no"), failed("NOPERM no"), failed("NOPERM no")], &part);
            assert_match(
                &refused.entries,
                &json!({ "kind": "unavailable",
                         "unavailable": { "sentence": "SLOWLOG GET needs a user that may run it: NOPERM no" } }),
            );
            let managed = parse_read(
                &[redis(RedisReply::Array(Vec::new())), redis(number(0.0)), failed("ERR unknown command 'CONFIG'")],
                &part,
            );
            assert!(managed.entries.as_ref().is_some_and(|entries| entries.value().is_some()));
            assert_eq!(
                threshold_line(managed.threshold.as_ref()).as_deref(),
                Some("The threshold is not known: This server does not allow CONFIG GET: ERR unknown command 'CONFIG'")
            );
        }
    }
}
