//! Ported from `src/features/server/read-memory.ts`
//! Feature: server.read-memory
//!
//! Where the server's memory goes, by its own account (`MEMORY STATS`, at every refresh), and what it advises (`MEMORY
//! DOCTOR`, when the section is chosen and with **Refresh**). The statistics are pairs of a name and a value, a map on
//! RESP3 and a flat array on RESP2; both give the same result. A name the server does not give is missing, not 0.

use super::types::{PartRead, args_of, number_of_reply, pairs_of, server_command, text_arg, text_of};
use super::unavailable::part_of;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{serialize_opt_js_number, string_to_number};
use datardo_shared::json::{Json, js_number, serialize_js_number, to_json};
use serde::{Serialize, Serializer};

/// A value of `MEMORY STATS`: a number (bytes, a count, a percentage, a ratio), a text, or pairs of its own.
#[derive(Clone, PartialEq, Debug)]
pub enum MemoryValue {
    /// A number.
    Number(f64),
    /// A text.
    Text(String),
    /// Pairs of a name and a value, in the order the server gave them.
    Pairs(Vec<(String, MemoryValue)>),
}

impl Serialize for MemoryValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Number(number) => js_number(*number).serialize(serializer),
            Self::Text(text) => serializer.serialize_str(text),
            Self::Pairs(pairs) => pairs.serialize(serializer),
        }
    }
}

/// The tables of one database: `db.0` with `overhead.hashtable.main` and `overhead.hashtable.expires`.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DatabaseTables {
    /// The number of the database.
    #[serde(serialize_with = "serialize_js_number")]
    pub database: f64,
    /// The bytes of its main table.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub main: Option<f64>,
    /// The bytes of its table of expiries.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub expires: Option<f64>,
}

/// The statistics of the server, in the order it gave them.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct MemoryStats {
    /// Every value.
    pub values: Vec<(String, MemoryValue)>,
    /// The tables of each database.
    pub databases: Vec<DatabaseTables>,
}

/// What a read of the memory gives: the statistics, and the advice when it was asked for.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct MemoryRead {
    /// The statistics.
    pub stats: PartRead<MemoryStats>,
    /// The advice of `MEMORY DOCTOR`, when it was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doctor: Option<PartRead<String>>,
}

/// Whether the arguments ask for the advice: `doctor: true`.
fn doctor_asked(args: &Json) -> bool {
    args_of(Some(args)).and_then(|args| args.get("doctor")) == Some(&Json::Bool(true))
}

/// Feature: server.read-memory — `MEMORY STATS`, and `MEMORY DOCTOR` with `{ connection, doctor: true }`.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = ConnectionId::from(text_arg(Some(args), "connection"));
    let mut requests = vec![server_command(&["MEMORY", "STATS"])];
    if doctor_asked(args) {
        requests.push(server_command(&["MEMORY", "DOCTOR"]));
    }
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: requests
            .into_iter()
            .map(|each| ConnectionRequest { connection: connection.clone(), request: EngineRequest::Redis(each) })
            .collect(),
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

fn memory_value(reply: Option<&RedisReply>) -> MemoryValue {
    if let Some(number) = number_of_reply(reply) {
        return MemoryValue::Number(number);
    }
    // An array or an object (a map, an error): its pairs, none for an error.
    if matches!(reply, Some(RedisReply::Array(_) | RedisReply::Map { .. } | RedisReply::Error { .. })) {
        return MemoryValue::Pairs(
            pairs_of(reply).into_iter().map(|(name, value)| (name, memory_value(value))).collect(),
        );
    }
    MemoryValue::Text(text_of(reply))
}

fn pair_number(value: &MemoryValue, name: &str) -> Option<f64> {
    let MemoryValue::Pairs(pairs) = value else {
        return None;
    };
    match pairs.iter().find(|(each, _)| each == name).map(|(_, value)| value) {
        Some(MemoryValue::Number(number)) => Some(*number),
        _ => None,
    }
}

/// The digits of a name `db.<digits>`, as `/^db\.(\d+)$/u` matches it.
fn database_digits(name: &str) -> Option<&str> {
    name.strip_prefix("db.").filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The statistics of a reply of `MEMORY STATS`.
#[must_use]
pub fn memory_stats(reply: Option<&RedisReply>) -> MemoryStats {
    let values: Vec<(String, MemoryValue)> =
        pairs_of(reply).into_iter().map(|(name, value)| (name, memory_value(value))).collect();
    let databases = values
        .iter()
        .filter_map(|(name, value)| {
            let digits = database_digits(name)?;
            Some(DatabaseTables {
                database: string_to_number(digits),
                main: pair_number(value, "overhead.hashtable.main"),
                expires: pair_number(value, "overhead.hashtable.expires"),
            })
        })
        .collect();
    MemoryStats { values, databases }
}

/// A number of the statistics; `None` when the server does not give it.
#[must_use]
pub fn stat_number(stats: &MemoryStats, name: &str) -> Option<f64> {
    match stats.values.iter().find(|(each, _)| each == name).map(|(_, value)| value) {
        Some(MemoryValue::Number(number)) => Some(*number),
        _ => None,
    }
}

/// The bytes the tables of a database take: its two values added.
#[must_use]
pub fn tables_bytes(tables: &DatabaseTables) -> f64 {
    tables.main.unwrap_or(0.0) + tables.expires.unwrap_or(0.0)
}

/// Feature: server.read-memory — the statistics and the advice, each with its own sentence when refused.
#[must_use]
pub fn parse_read(replies: &[Reply], args: &Json) -> MemoryRead {
    MemoryRead {
        stats: part_of("MEMORY STATS", replies.first(), memory_stats),
        doctor: doctor_asked(args).then(|| part_of("MEMORY DOCTOR", replies.get(1), text_of)),
    }
}

/// Feature: server.read-memory — the read as its JSON.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&parse_read(replies, args)))
}

#[cfg(test)]
mod tests {
    mod server_read_memory {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::server::testing::{bytes, cache_local, commands_of, context_on_local, failed, recorded};
        use datardo_shared::engine_request::MapTag;
        use serde_json::json;

        fn redis(reply: &Reply) -> Option<&RedisReply> {
            crate::server::types::redis_of(Some(reply))
        }

        fn text(value: &str) -> RedisReply {
            RedisReply::Bytes(value.into())
        }

        /// The kind of each value: a number, a text, or pairs.
        fn kinds(reply: &Reply) -> Vec<(String, &'static str)> {
            memory_stats(redis(reply))
                .values
                .into_iter()
                .map(|(name, value)| {
                    let kind = match value {
                        MemoryValue::Number(_) => "number",
                        MemoryValue::Text(_) => "text",
                        MemoryValue::Pairs(_) => "pairs",
                    };
                    (name, kind)
                })
                .collect()
        }

        #[test]
        fn sends_memory_stats_at_every_refresh_and_memory_doctor_too_when_the_section_is_chosen_or_refreshed() {
            let context = context_on_local("server.read-memory");
            let connection = cache_local().saved.id;
            assert_eq!(commands_of(&request(&context, &json!({ "connection": connection }))), ["MEMORY STATS"]);
            assert_eq!(
                commands_of(&request(&context, &json!({ "connection": connection, "doctor": true }))),
                ["MEMORY STATS", "MEMORY DOCTOR"]
            );
        }

        #[test]
        fn the_statistics_recorded_on_resp3_and_on_resp2_give_the_same_names_each_of_the_same_kind_recorded_from_redis_7_4()
         {
            let resp3 = recorded("redis-7.4-server-memory-stats-resp3.json");
            let resp2 = recorded("redis-7.4-server-memory-stats-resp2.json");
            assert_eq!(kinds(&resp2), kinds(&resp3));
            let stats = memory_stats(redis(&resp3));
            assert!(stat_number(&stats, "total.allocated").unwrap() > 0.0);
            assert!(stat_number(&stats, "fragmentation").unwrap() > 0.0);
            assert!(stats.databases.iter().any(|each| each.database == 15.0));
            assert!(
                stats.databases.iter().find(|each| each.database == 15.0).and_then(|each| each.main).unwrap() > 0.0
            );
        }

        #[test]
        fn the_same_statistics_read_on_resp3_and_on_resp2_give_the_same_values() {
            let resp3 = RedisReply::Map {
                kind: MapTag::Map,
                entries: vec![
                    (text("total.allocated"), RedisReply::Number(1_288_490_188.0)),
                    (text("fragmentation"), RedisReply::Number(1.08)),
                    (
                        text("db.0"),
                        RedisReply::Map {
                            kind: MapTag::Map,
                            entries: vec![
                                (text("overhead.hashtable.main"), RedisReply::Number(72000.0)),
                                (text("overhead.hashtable.expires"), RedisReply::Number(4000.0)),
                            ],
                        },
                    ),
                    (text("allocator.name"), text("jemalloc")),
                ],
            };
            let resp2 = RedisReply::Array(vec![
                text("total.allocated"),
                RedisReply::Number(1_288_490_188.0),
                text("fragmentation"),
                text("1.08"),
                text("db.0"),
                RedisReply::Array(vec![
                    text("overhead.hashtable.main"),
                    RedisReply::Number(72000.0),
                    text("overhead.hashtable.expires"),
                    RedisReply::Number(4000.0),
                ]),
                text("allocator.name"),
                text("jemalloc"),
            ]);
            assert_eq!(memory_stats(Some(&resp2)), memory_stats(Some(&resp3)));
            assert_eq!(stat_number(&memory_stats(Some(&resp2)), "fragmentation"), Some(1.08));
            assert_json(
                &memory_stats(Some(&resp2)),
                &json!({
                    "values": [
                        ["total.allocated", 1_288_490_188],
                        ["fragmentation", 1.08],
                        ["db.0", [["overhead.hashtable.main", 72000], ["overhead.hashtable.expires", 4000]]],
                        ["allocator.name", "jemalloc"],
                    ],
                    "databases": [{ "database": 0, "main": 72000, "expires": 4000 }],
                }),
            );
        }

        #[test]
        fn db_0_with_72_000_and_4_000_gives_76_000_bytes_of_tables_for_db0() {
            // The row of the view (`overheadRows`, of `server/memory.ts`) stays in TypeScript.
            let stats = memory_stats(Some(&RedisReply::Array(vec![
                text("db.0"),
                RedisReply::Array(vec![
                    text("overhead.hashtable.main"),
                    RedisReply::Number(72000.0),
                    text("overhead.hashtable.expires"),
                    RedisReply::Number(4000.0),
                ]),
            ])));
            assert_json(&stats.databases, &json!([{ "database": 0, "main": 72000, "expires": 4000 }]));
            assert_eq!(tables_bytes(&stats.databases[0]), 76000.0);
        }

        #[test]
        fn on_a_redis_6_2_server_there_is_no_value_for_the_functions() {
            // The row that shows — (`overheadRows`, of `server/memory.ts`) stays in TypeScript.
            let stats = memory_stats(Some(&RedisReply::Array(vec![text("lua.caches"), RedisReply::Number(0.0)])));
            assert_eq!(stat_number(&stats, "functions.caches"), None);
        }

        #[test]
        fn memory_doctor_answers_text_kept_as_it_is() {
            let doctor = "Hi Sam, this instance is empty.\n\nI am fine.";
            let read = parse(&[Reply::Redis(RedisReply::Array(Vec::new())), bytes(doctor)], &json!({ "doctor": true }));
            assert_json(&read.unwrap()["doctor"], &json!({ "kind": "read", "value": doctor }));
        }

        #[test]
        fn a_server_that_has_memory_stats_and_not_memory_doctor_shows_the_numbers_and_the_sentence_in_place_of_the_advice()
         {
            let read = parse_read(
                &[
                    Reply::Redis(RedisReply::Array(vec![text("total.allocated"), RedisReply::Number(100.0)])),
                    failed("ERR unknown subcommand 'DOCTOR'. Try MEMORY HELP."),
                ],
                &json!({ "doctor": true }),
            );
            assert!(read.stats.value().is_some());
            assert_match(
                &read.doctor,
                &json!({
                    "kind": "unavailable",
                    "unavailable": {
                        "sentence": "This server does not allow MEMORY DOCTOR: ERR unknown subcommand 'DOCTOR'. Try MEMORY HELP.",
                    },
                }),
            );
        }
    }
}
