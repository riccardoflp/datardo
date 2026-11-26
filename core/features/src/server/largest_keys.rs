//! Ported from `src/features/server/largest-keys.ts`
//! Feature: server.largest-keys
//!
//! Examines the keys of one database, a bounded number at a time, and lists the ones that take the most memory: `SCAN
//! <cursor> COUNT 500` until the cursor is 0, after each reply `MEMORY USAGE <key> SAMPLES 5` for each key it returned,
//! and at the end `TYPE <key>` for each key of the result. `KEYS` is never sent. A run stops at the first of: every key
//! examined, 100,000 keys examined, 30 seconds (checked after each reply of `SCAN`); **Examine 100,000 more** goes on
//! from the cursor with the ranking so far. Each call is one read; [`next_call`] says which follows. It changes
//! nothing, so it is allowed on a read-only connection.

use super::rank_keys::{MeasuredKey, MeasuredSize, RANKED_KEYS_LIMIT, Ranking, empty_ranking, largest_keys};
use super::read_info::KeyspaceDatabase;
use super::show::open_plan;
use super::text;
use super::types::{
    PartRead, ServerSection, Unavailable, UnavailableKind, args_of, bytes_of_hex, failure_of, hex_of,
    holds_without_case, read_part, redis_of, server_command_bytes, text_arg, text_arg_or, text_of, whole_arg,
};
use super::unavailable::{part_of, unavailable_sentence};
use crate::runner::step_text::command_line;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply};
use datardo_shared::feature::{After, Context, Decided, FailedRequests, Outcome, ReadRequest, ReadStart, Reply, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_number_text, serialize_opt_js_number, to_fixed};
use datardo_shared::json::{Bytes, Json, JsonObject, js_number, serialize_js_number, to_json};
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What each `SCAN` asks the server to look at (Datardo's choice).
pub const SCAN_COUNT: u32 = 500;

/// The elements `MEMORY USAGE` measures of a value that has many (Datardo's choice; the server's own default).
pub const MEMORY_SAMPLES: u32 = 5;

/// How many keys a run examines before it stops, until **Examine 100,000 more** (Datardo's choice).
pub const KEYS_PER_RUN: f64 = 100_000.0;

/// How long a run goes on, in ms, checked after each reply of `SCAN` (Datardo's choice).
pub const RUN_TIME_LIMIT_MS: f64 = 30_000.0;

/// One call of a search: a `SCAN`, the `MEMORY USAGE` of the keys it returned, or the `TYPE` of the keys found.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum LargestKeysCall {
    /// `SCAN <cursor> COUNT 500`.
    Scan {
        /// The cursor.
        cursor: String,
    },
    /// `MEMORY USAGE` of each key, the names in hexadecimal.
    Measure {
        /// The names in hexadecimal.
        keys: Vec<String>,
    },
    /// `TYPE` of each key, the names in hexadecimal.
    Type {
        /// The names in hexadecimal.
        keys: Vec<String>,
    },
}

fn keys_arg(args: &Json) -> Vec<Vec<u8>> {
    match args_of(Some(args)).and_then(|args| args.get("keys")) {
        Some(Json::Array(keys)) => keys.iter().filter_map(Json::as_str).map(bytes_of_hex).collect(),
        _ => Vec::new(),
    }
}

/// The key of `state.runner.remembered` under which Go to's **Find largest keys** asks the page to search.
pub const LARGEST_KEYS_ASK: &str = "server.largest-keys";

/// What Go to's **Find largest keys** asks the page of the connection: a search, asked at a time.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LargestKeysAsk {
    /// The connection.
    pub connection: String,
    /// When it was asked, in ms since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub asked: f64,
}

/// A search asked of the page, from what `state.runner.remembered` holds; `None` when it holds none.
#[must_use]
pub fn largest_keys_ask_of(remembered: Option<&Json>) -> Option<LargestKeysAsk> {
    let connection = text_arg(remembered, "connection");
    let asked = args_of(remembered).and_then(|args| args.get("asked")).and_then(Json::as_f64);
    match asked {
        Some(asked) if !connection.is_empty() => Some(LargestKeysAsk { connection, asked }),
        _ => None,
    }
}

/// Go to's **Find largest keys**, started with no call: the Server page of the connection on its Memory section, and
/// the search asked of it, which it starts on the database of its **Database** menu.
fn asked_from_go_to(context: &Context) -> Decided<Outcome> {
    let opened = open_plan(context, Some(ServerSection::Memory), None)?;
    let connection = context.target.connection().or(context.state.nav.current.as_ref());
    let (Outcome::Run { plan }, Some(connection)) = (&opened, connection) else {
        return Ok(opened);
    };
    if plan.steps.is_empty() {
        return Ok(opened);
    }
    let ask = LargestKeysAsk { connection: connection.to_string(), asked: context.now };
    let mut plan = (**plan).clone();
    plan.after.push(After::Remember { key: LARGEST_KEYS_ASK.to_owned(), value: to_json(&ask) });
    Ok(run(plan))
}

/// Feature: server.largest-keys — one call, `{ connection, database, step, cursor }` for a `SCAN`, or `{ connection,
/// database, step, keys }` with the names in hexadecimal for `MEMORY USAGE` and `TYPE`, all in one round trip.
///
/// # Errors
/// Those of the plan that opens the page, when it is started with no call.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    if args_of(Some(args)).and_then(|args| args.get("step")).is_none() {
        return asked_from_go_to(context).map(ReadStart::Outcome);
    }
    let connection = ConnectionId::from(text_arg(Some(args), "connection"));
    // A database past what a request can name is the last one it can: no server has that many.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let database = whole_arg(Some(args), "database", 0.0) as u32;
    let keys = keys_arg(args);
    let word = |text: &str| Bytes::from_text(text);
    let commands: Vec<Vec<Bytes>> = match text_arg(Some(args), "step").as_str() {
        "measure" => keys
            .into_iter()
            .map(|key| {
                vec![word("MEMORY"), word("USAGE"), Bytes(key), word("SAMPLES"), word(&MEMORY_SAMPLES.to_string())]
            })
            .collect(),
        "type" => keys.into_iter().map(|key| vec![word("TYPE"), Bytes(key)]).collect(),
        _ => vec![vec![
            word("SCAN"),
            word(&text_arg_or(Some(args), "cursor", "0")),
            word("COUNT"),
            word(&SCAN_COUNT.to_string()),
        ]],
    };
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: commands
            .into_iter()
            .map(|command| ConnectionRequest {
                connection: connection.clone(),
                request: EngineRequest::Redis(datardo_shared::engine_request::RedisRequest {
                    database,
                    ..server_command_bytes(command)
                }),
            })
            .collect(),
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// What one `SCAN` gave: the next cursor, and the names returned, as bytes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ScanPage {
    /// The next cursor; `0` when every key was returned.
    pub cursor: String,
    /// The names returned.
    pub keys: Vec<Bytes>,
}

/// What one call gave, by its step.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum LargestKeysReply {
    /// The page of a `SCAN`.
    Scan {
        /// The page, or the sentence of a refused `SCAN`.
        page: PartRead<ScanPage>,
    },
    /// The keys measured.
    Measure {
        /// The keys, or the sentence of a refused `MEMORY USAGE`.
        measured: PartRead<Vec<MeasuredKey>>,
    },
    /// The type of each key, by the hexadecimal of its name.
    Type {
        /// Pairs of the hexadecimal of a name and its type.
        types: Vec<(String, String)>,
    },
}

fn scan_page(reply: Option<&RedisReply>) -> ScanPage {
    let items: &[RedisReply] = match reply {
        Some(RedisReply::Array(items)) => items,
        _ => &[],
    };
    let keys = match items.get(1) {
        Some(RedisReply::Array(keys)) => keys
            .iter()
            .filter_map(|each| match each {
                RedisReply::Bytes(bytes) => Some(bytes.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let cursor = text_of(items.first());
    ScanPage { cursor: if cursor.is_empty() { "0".to_owned() } else { cursor }, keys }
}

/// Whether an error of `MEMORY USAGE` is of the command, not of one key: the search stops there.
fn is_command_refused(error: &str) -> bool {
    match unavailable_sentence("MEMORY USAGE", error).kind {
        UnavailableKind::NotThere => true,
        UnavailableKind::NotAllowed => holds_without_case(error, "command"),
        UnavailableKind::Loading | UnavailableKind::Other => false,
    }
}

fn measured_of(replies: &[Reply], keys: Vec<Vec<u8>>) -> PartRead<Vec<MeasuredKey>> {
    let refused = replies.iter().filter_map(|reply| failure_of(Some(reply))).find(|error| is_command_refused(error));
    if let Some(refused) = refused {
        return PartRead::Unavailable(unavailable_sentence("MEMORY USAGE", &refused));
    }
    read_part(
        keys.into_iter()
            .enumerate()
            .map(|(index, name)| {
                let reply = replies.get(index);
                let size = match (failure_of(reply), redis_of(reply)) {
                    (Some(error), _) => MeasuredSize::Error { error },
                    (None, Some(RedisReply::Number(bytes))) => MeasuredSize::Bytes(*bytes),
                    (None, _) => MeasuredSize::Gone,
                };
                MeasuredKey { name: Bytes(name), size }
            })
            .collect(),
    )
}

/// Feature: server.largest-keys — what one call gave.
#[must_use]
pub fn parse_reply(replies: &[Reply], args: &Json) -> LargestKeysReply {
    let keys = keys_arg(args);
    match text_arg(Some(args), "step").as_str() {
        "measure" => LargestKeysReply::Measure { measured: measured_of(replies, keys) },
        "type" => LargestKeysReply::Type {
            types: keys
                .iter()
                .enumerate()
                .filter_map(|(index, key)| {
                    let reply = replies.get(index);
                    (failure_of(reply).is_none() && reply.is_some()).then(|| (hex_of(key), text_of(redis_of(reply))))
                })
                .collect(),
        },
        _ => LargestKeysReply::Scan { page: part_of("SCAN", replies.first(), scan_page) },
    }
}

/// Feature: server.largest-keys — what one call gave, as its JSON.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&parse_reply(replies, args)))
}

/// How a run ended: every key examined, a bound reached, cancelled, or a command the server refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchEnd {
    /// `all`.
    All,
    /// `bound`.
    Bound,
    /// `cancelled`.
    Cancelled,
    /// `unavailable`.
    Unavailable,
}

/// A search of one database. Never kept with the tab.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LargestKeysSearch {
    /// The database.
    #[serde(serialize_with = "serialize_js_number")]
    pub database: f64,
    /// The `keys` of the database in `INFO` when the search started: the number after *about*.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub about_keys: Option<f64>,
    /// The cursor of the next `SCAN`.
    pub cursor: String,
    /// The ranking so far.
    pub ranking: Ranking,
    /// The keys `SCAN` returned, in every run.
    #[serde(serialize_with = "serialize_js_number")]
    pub returned: f64,
    /// The keys `SCAN` returned in this run.
    #[serde(serialize_with = "serialize_js_number")]
    pub returned_this_run: f64,
    /// When this run started, in ms.
    #[serde(serialize_with = "serialize_js_number")]
    pub run_started_at: f64,
    /// How long this run has gone on, in ms, at its last reply.
    #[serde(serialize_with = "serialize_js_number")]
    pub run_ms: f64,
    /// The keys of the last `SCAN`, still to be measured.
    pub pending: Vec<Bytes>,
    /// How the run ends once `pending` is measured (`all` or `bound`); set by the reply of `SCAN` that reached it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ending: Option<SearchEnd>,
    /// How it ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<SearchEnd>,
    /// The command the server refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<Unavailable>,
    /// The type of each key found, by the hexadecimal of its name; absent until `TYPE` answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<BTreeMap<String, String>>,
}

/// A search that starts on a database, with the number of its keys `INFO` gave.
#[must_use]
pub fn start_search(database: f64, about_keys: Option<f64>, now: f64) -> LargestKeysSearch {
    LargestKeysSearch {
        database,
        about_keys,
        cursor: "0".to_owned(),
        ranking: empty_ranking(),
        returned: 0.0,
        returned_this_run: 0.0,
        run_started_at: now,
        run_ms: 0.0,
        pending: Vec::new(),
        ending: None,
        ended: None,
        unavailable: None,
        types: None,
    }
}

/// The search after a reply of `SCAN`: the keys to measure, and whether the run ends once they are.
#[must_use]
pub fn after_scan(search: &LargestKeysSearch, page: &PartRead<ScanPage>, now: f64) -> LargestKeysSearch {
    let run_ms = now - search.run_started_at;
    let page = match page {
        PartRead::Unavailable(unavailable) => {
            return LargestKeysSearch {
                run_ms,
                ended: Some(SearchEnd::Unavailable),
                unavailable: Some(unavailable.clone()),
                ..search.clone()
            };
        }
        PartRead::Read(page) => page,
    };
    let count = page.keys.len() as f64;
    let returned_this_run = search.returned_this_run + count;
    let ending = if page.cursor == "0" {
        Some(SearchEnd::All)
    } else if returned_this_run >= KEYS_PER_RUN || run_ms >= RUN_TIME_LIMIT_MS {
        Some(SearchEnd::Bound)
    } else {
        None
    };
    let next = LargestKeysSearch {
        cursor: page.cursor.clone(),
        returned: search.returned + count,
        returned_this_run,
        run_ms,
        pending: page.keys.clone(),
        ending: ending.or(search.ending),
        ..search.clone()
    };
    match ending {
        Some(ending) if page.keys.is_empty() => LargestKeysSearch { ended: Some(ending), ..next },
        _ => next,
    }
}

/// The search after the `MEMORY USAGE` of the keys of the last `SCAN`: the ranking grows.
#[must_use]
pub fn after_measure(search: &LargestKeysSearch, measured: &PartRead<Vec<MeasuredKey>>, now: f64) -> LargestKeysSearch {
    let run_ms = now - search.run_started_at;
    let measured = match measured {
        PartRead::Unavailable(unavailable) => {
            return LargestKeysSearch {
                run_ms,
                pending: Vec::new(),
                ended: Some(SearchEnd::Unavailable),
                unavailable: Some(unavailable.clone()),
                ..search.clone()
            };
        }
        PartRead::Read(measured) => measured,
    };
    let ranking = largest_keys(&search.ranking, measured, RANKED_KEYS_LIMIT);
    let base = LargestKeysSearch { ranking, run_ms, pending: Vec::new(), ..search.clone() };
    match search.ending {
        None => base,
        Some(ending) => LargestKeysSearch { ended: Some(ending), ..base },
    }
}

/// The search once `TYPE` answered for the keys found.
#[must_use]
pub fn after_types(search: &LargestKeysSearch, types: &[(String, String)]) -> LargestKeysSearch {
    LargestKeysSearch { types: Some(types.iter().cloned().collect()), ..search.clone() }
}

/// The search once **Cancel** was pressed: it stops after the reply in progress, with the ranking so far.
#[must_use]
pub fn cancel_search(search: &LargestKeysSearch) -> LargestKeysSearch {
    match search.ended {
        None => LargestKeysSearch { ended: Some(SearchEnd::Cancelled), pending: Vec::new(), ..search.clone() },
        Some(_) => search.clone(),
    }
}

/// **Examine 100,000 more**: a new run from the cursor, with the same bounds and the ranking so far.
#[must_use]
pub fn examine_more(search: &LargestKeysSearch, now: f64) -> LargestKeysSearch {
    if !matches!(search.ended, Some(SearchEnd::Bound | SearchEnd::Cancelled)) {
        return search.clone();
    }
    LargestKeysSearch {
        ended: None,
        ending: None,
        types: None,
        returned_this_run: 0.0,
        run_started_at: now,
        run_ms: 0.0,
        ..search.clone()
    }
}

/// The next call of a search, or `None` when it has nothing more to send.
#[must_use]
pub fn next_call(search: &LargestKeysSearch) -> Option<LargestKeysCall> {
    if !search.pending.is_empty() && search.ended.is_none() {
        return Some(LargestKeysCall::Measure {
            keys: search.pending.iter().map(|key| hex_of(key.as_slice())).collect(),
        });
    }
    if search.ended.is_none() {
        return Some(LargestKeysCall::Scan { cursor: search.cursor.clone() });
    }
    let typed = matches!(search.ended, Some(SearchEnd::All | SearchEnd::Bound));
    (typed && search.types.is_none() && !search.ranking.keys.is_empty()).then(|| LargestKeysCall::Type {
        keys: search.ranking.keys.iter().map(|key| hex_of(key.name.as_slice())).collect(),
    })
}

/// The arguments of a call, for `request`: `{ connection, database, step, … }`.
#[must_use]
pub fn call_args(call: &LargestKeysCall, connection: &str, database: f64) -> Json {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(connection));
    args.insert("database".to_owned(), js_number(database));
    if let Json::Object(fields) = to_json(call) {
        args.extend(fields);
    }
    Json::Object(args)
}

/// The line over the table: work in progress, how far the search went, or the sentence of a refused command.
#[must_use]
pub fn search_line(search: &LargestKeysSearch) -> String {
    let database = format!("db{}", js_number_text(search.database));
    let about = search.about_keys.map_or_else(|| text::MISSING.to_owned(), group_thousands);
    let seconds = to_fixed(search.run_ms / 1000.0, 1);
    let failed = if search.ranking.failed > 0 {
        format!(" {}", text::largest_keys::failed(search.ranking.failed as f64))
    } else {
        String::new()
    };
    match search.ended {
        None => text::largest_keys::progress(&database, search.returned, &about),
        Some(SearchEnd::All) if search.returned == 0.0 => text::largest_keys::no_keys(&database),
        Some(SearchEnd::All) => format!("{}{failed}", text::largest_keys::all(search.returned, &database, &seconds)),
        Some(SearchEnd::Bound) => {
            format!("{}{failed}", text::largest_keys::bound(search.returned, &about, &database, &seconds))
        }
        Some(SearchEnd::Cancelled) => {
            format!("{}{failed}", text::largest_keys::stopped(search.returned, &about, &database))
        }
        Some(SearchEnd::Unavailable) => {
            search.unavailable.as_ref().map(|unavailable| unavailable.sentence.clone()).unwrap_or_default()
        }
    }
}

/// A key's name as the table writes it: as text when it is UTF-8, as the console writes a string otherwise.
#[must_use]
pub fn key_name(name: &[u8]) -> String {
    match std::str::from_utf8(name) {
        // As `TextDecoder` reads it, without its byte order mark.
        Ok(text) => text.strip_prefix('\u{feff}').unwrap_or(text).to_owned(),
        // A name that is not valid UTF-8 is not an error: it is written with its bytes escaped.
        Err(_) => command_line(&[Bytes(name.to_vec())]),
    }
}

/// The database the **Database** menu starts on: the one with the most keys.
#[must_use]
pub fn database_with_most_keys(databases: &[KeyspaceDatabase]) -> Option<f64> {
    databases
        .iter()
        .fold(None, |most: Option<&KeyspaceDatabase>, each| match most {
            Some(most) if each.keys.unwrap_or(0.0) <= most.keys.unwrap_or(0.0) => Some(most),
            _ => Some(each),
        })
        .map(|most| most.database)
}

#[cfg(test)]
mod tests {
    mod server_largest_keys {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::server::read_info;
        use crate::server::testing::{bytes, cache_local, commands_of, context_on_local, failed, json_of, recorded};
        use crate::server::types::size_text;
        use datardo_shared::feature::Step;
        use serde_json::json;
        use std::collections::HashSet;

        fn context() -> Context {
            context_on_local("server.largest-keys")
        }

        fn local() -> String {
            cache_local().saved.id.to_string()
        }

        /// A database of `count` keys `k1` … whose size is their number, scanned 500 at a time; some keys vanish.
        struct Server {
            count: u64,
            vanished: HashSet<String>,
            sent: Vec<String>,
            /// The time, in ms, each reply of SCAN takes.
            scan_ms: f64,
        }

        impl Server {
            fn new(count: u64) -> Self {
                Self { count, vanished: HashSet::new(), sent: Vec::new(), scan_ms: 10.0 }
            }
        }

        fn text(value: &str) -> RedisReply {
            RedisReply::Bytes(value.into())
        }

        fn reply(server: &mut Server, context: &Context, args: &Json) -> Vec<Reply> {
            let commands = commands_of(&request(context, args));
            server.sent.extend(commands.iter().cloned());
            commands
                .iter()
                .map(|command| {
                    let words: Vec<&str> = command.split(' ').collect();
                    if words[0] == "SCAN" {
                        let from: u64 = words[1].parse().unwrap();
                        let count = 500.min(server.count.saturating_sub(from));
                        let keys = (0..count).map(|index| text(&format!("k{}", from + index + 1))).collect();
                        let next = if from + 500 >= server.count { "0".to_owned() } else { (from + 500).to_string() };
                        return Reply::Redis(RedisReply::Array(vec![text(&next), RedisReply::Array(keys)]));
                    }
                    let key = words.get(2).copied().unwrap_or_default();
                    if words[0] == "MEMORY" {
                        return Reply::Redis(if server.vanished.contains(key) {
                            RedisReply::Null
                        } else {
                            RedisReply::Number(key[1..].parse().unwrap())
                        });
                    }
                    Reply::Redis(text("string"))
                })
                .collect()
        }

        /// Runs a search until it has nothing more to send, or `stop_after` keys were returned and Cancel is pressed.
        fn drive(server: &mut Server, from: LargestKeysSearch, stop_after: Option<f64>) -> LargestKeysSearch {
            let context = context();
            let mut search = from;
            let mut clock = search.run_started_at;
            while let Some(call) = next_call(&search) {
                let args = call_args(&call, &local(), search.database);
                let read = parse_reply(&reply(server, &context, &args), &args);
                search = match &read {
                    LargestKeysReply::Scan { page } => {
                        clock += server.scan_ms;
                        after_scan(&search, page, clock)
                    }
                    LargestKeysReply::Measure { measured } => after_measure(&search, measured, clock),
                    LargestKeysReply::Type { types } => after_types(&search, types),
                };
                if stop_after.is_some_and(|stop| search.returned >= stop) && search.pending.is_empty() {
                    search = cancel_search(&search);
                }
            }
            search
        }

        fn measured_of_read(read: &LargestKeysReply) -> PartRead<Vec<MeasuredKey>> {
            match read {
                LargestKeysReply::Measure { measured } => measured.clone(),
                _ => PartRead::Read(Vec::new()),
            }
        }

        fn count_starting(sent: &[String], start: &str) -> usize {
            sent.iter().filter(|each| each.starts_with(start)).count()
        }

        #[test]
        fn on_12_500_keys_scan_0_count_500_and_its_followers_until_0_one_memory_usage_per_key_at_most_100_type_no_keys()
        {
            let mut server = Server::new(12_500);
            let search = drive(&mut server, start_search(0.0, Some(12_500.0), 0.0), None);
            let scans: Vec<&String> = server.sent.iter().filter(|each| each.starts_with("SCAN")).collect();
            assert_eq!(scans[0], "SCAN 0 COUNT 500");
            assert_eq!(scans.len(), 25);
            assert_eq!(scans.last().unwrap().as_str(), "SCAN 12000 COUNT 500");
            assert_eq!(count_starting(&server.sent, "MEMORY USAGE"), 12_500);
            assert!(server.sent.iter().any(|each| each == "MEMORY USAGE k1 SAMPLES 5"));
            assert_eq!(count_starting(&server.sent, "TYPE"), 100);
            assert_eq!(count_starting(&server.sent, "KEYS"), 0);
            assert_eq!(search.ended, Some(SearchEnd::All));
            assert_eq!(search_line(&search), "Examined all 12,500 keys of db0 in 0.3 s.");
        }

        #[test]
        fn each_call_is_sent_on_the_database_of_the_search() {
            let args = call_args(&LargestKeysCall::Scan { cursor: "0".to_owned() }, &local(), 3.0);
            let read = request(&context(), &args);
            let Ok(ReadStart::Request(ReadRequest::Engine { requests, .. })) = read else {
                panic!("Expected a read, got {read:?}");
            };
            assert_match(&requests[0].request, &json!({ "database": 3 }));
        }

        #[test]
        fn on_1_204_311_keys_it_stops_at_100_000_with_100_rows_and_the_line_of_a_bound_reached() {
            // The rows of the table and the control (`largestKeysView`, of `server/memory.ts`) stay in TypeScript.
            let mut server = Server::new(1_204_311);
            let search = drive(&mut server, start_search(0.0, Some(1_204_311.0), 0.0), None);
            assert_eq!(search.ended, Some(SearchEnd::Bound));
            assert_eq!(search.returned, 100_000.0);
            assert_eq!(search.ranking.keys.len(), 100);
            assert_eq!(
                search_line(&search),
                "Examined 100,000 of about 1,204,311 keys of db0 in 2.0 s. Larger keys may be among the others."
            );
            assert_eq!(search.ranking.keys[0].name, Bytes::from("k100000"));
            assert_eq!(
                search.types.as_ref().and_then(|types| types.get(&hex_of(b"k100000"))).map(String::as_str),
                Some("string")
            );
        }

        #[test]
        fn examine_100_000_more_sends_scan_with_the_last_cursor_and_a_larger_key_takes_its_place_in_the_table() {
            let mut server = Server::new(1_204_311);
            let first = drive(&mut server, start_search(0.0, Some(1_204_311.0), 0.0), None);
            server.sent.clear();
            let second = drive(&mut server, examine_more(&first, 50_000.0), None);
            assert_eq!(server.sent[0], "SCAN 100000 COUNT 500");
            assert_eq!(second.returned, 200_000.0);
            assert_eq!(second.ranking.keys[0].bytes, 200_000.0);
            assert_eq!(second.ended, Some(SearchEnd::Bound));
        }

        #[test]
        fn a_search_that_reaches_30_seconds_stops_after_the_reply_in_progress_with_the_same_line_and_its_own_count() {
            let mut server = Server { scan_ms: 1000.0, ..Server::new(1_204_311) };
            let search = drive(&mut server, start_search(0.0, Some(1_204_311.0), 0.0), None);
            assert_eq!(search.ended, Some(SearchEnd::Bound));
            assert_eq!(search.returned, 15_000.0);
            assert_eq!(count_starting(&server.sent, "MEMORY"), 15_000);
            assert_eq!(
                search_line(&search),
                "Examined 15,000 of about 1,204,311 keys of db0 in 30.0 s. Larger keys may be among the others."
            );
        }

        #[test]
        fn cancel_after_37_500_keys_leaves_the_table_with_the_ranking_of_those_37_500() {
            // Whether the view offers **Examine 100,000 more** (`largestKeysView`) stays in TypeScript.
            let mut server = Server::new(1_204_311);
            let search = drive(&mut server, start_search(0.0, Some(1_204_311.0), 0.0), Some(37_500.0));
            assert_eq!(search.ended, Some(SearchEnd::Cancelled));
            assert_eq!(search.ranking.examined, 37_500);
            assert_eq!(search.ranking.keys[0].bytes, 37_500.0);
            assert_eq!(search_line(&search), "Stopped after 37,500 of about 1,204,311 keys of db0.");
            assert!(next_call(&search).is_none());
        }

        #[test]
        fn a_key_deleted_between_scan_and_memory_usage_is_in_no_row_and_stops_nothing() {
            let mut server = Server { vanished: ["k1000", "k999"].map(str::to_owned).into(), ..Server::new(1000) };
            let search = drive(&mut server, start_search(0.0, Some(1000.0), 0.0), None);
            assert_eq!(search.ended, Some(SearchEnd::All));
            assert_eq!(search.ranking.skipped, 2);
            assert_eq!(search.ranking.keys[0].bytes, 998.0);
        }

        #[test]
        fn a_key_the_user_may_not_read_is_counted_and_the_line_says_so() {
            let keys = [hex_of(b"a"), hex_of(b"secret:b")];
            let args = json!({ "connection": local(), "database": 0, "step": "measure", "keys": keys });
            let read = parse_reply(
                &[Reply::Redis(RedisReply::Number(10.0)), failed("NOPERM No permissions to access a key")],
                &args,
            );
            assert!(matches!(&read, LargestKeysReply::Measure { measured: PartRead::Read(_) }));
            let search = after_measure(
                &LargestKeysSearch {
                    pending: Vec::new(),
                    ending: Some(SearchEnd::All),
                    returned: 2.0,
                    ..start_search(0.0, Some(2.0), 0.0)
                },
                &measured_of_read(&read),
                1000.0,
            );
            assert_eq!(
                search_line(&search),
                "Examined all 2 keys of db0 in 1.0 s. 1 key could not be measured: the user of this connection may not read them."
            );
        }

        #[test]
        fn memory_usage_refused_for_the_command_stops_the_search_with_its_sentence_scan_refused_gives_its_own() {
            let args = json!({ "connection": local(), "database": 0, "step": "measure", "keys": [hex_of(b"a")] });
            let read =
                parse_reply(&[failed("NOPERM User app has no permissions to run the 'memory|usage' command")], &args);
            let search = after_measure(&start_search(0.0, Some(1.0), 0.0), &measured_of_read(&read), 5.0);
            assert_eq!(search.ended, Some(SearchEnd::Unavailable));
            assert!(search_line(&search).starts_with("MEMORY USAGE needs a user that may run it: "));
            let scan = parse_reply(
                &[failed("NOPERM User app has no permissions to run the 'scan' command")],
                &json!({ "step": "scan" }),
            );
            let page = match scan {
                LargestKeysReply::Scan { page } => page,
                _ => PartRead::Read(ScanPage { cursor: "0".to_owned(), keys: Vec::new() }),
            };
            let stopped = after_scan(&start_search(0.0, Some(1.0), 0.0), &page, 5.0);
            assert!(search_line(&stopped).starts_with("SCAN needs a user that may run it: "));
        }

        #[test]
        fn an_empty_database_shows_db0_has_no_keys_and_sends_one_scan() {
            // That the view has no table (`largestKeysView`) stays in TypeScript.
            let mut server = Server::new(0);
            let search = drive(&mut server, start_search(0.0, None, 0.0), None);
            assert_eq!(server.sent, ["SCAN 0 COUNT 500"]);
            assert_eq!(search_line(&search), "db0 has no keys.");
            assert!(search.ranking.keys.is_empty());
        }

        #[test]
        fn the_database_menu_starts_on_the_database_of_info_with_the_most_keys() {
            // The menu itself (`largestKeysView`) stays in TypeScript.
            let info = read_info::parse_part(&[bytes(
                "# Keyspace\r\ndb0:keys=12,expires=0\r\ndb3:keys=1204311,expires=0\r\n",
            )]);
            let databases = info.value().map(|report| report.databases.clone()).unwrap_or_default();
            assert_eq!(database_with_most_keys(&databases), Some(3.0));
            assert_eq!(database_with_most_keys(&[]), None);
        }

        #[test]
        fn the_recorded_replies_of_redis_7_4_rank_server_large_first_with_its_type() {
            let scan = parse_reply(&[recorded("redis-7.4-server-scan.json")], &json!({ "step": "scan" }));
            let LargestKeysReply::Scan { page } = &scan else { panic!("Expected a scan, got {scan:?}") };
            let mut search = after_scan(&start_search(15.0, Some(4.0), 0.0), page, 10.0);
            let measure_args = json!({
                "connection": local(),
                "database": 15,
                "step": "measure",
                "keys": search.pending.iter().map(|key| hex_of(key.as_slice())).collect::<Vec<_>>(),
            });
            let each = |reply: Reply| match reply {
                Reply::Redis(RedisReply::Array(items)) => items.into_iter().map(Reply::Redis).collect::<Vec<_>>(),
                other => vec![other],
            };
            let measured = parse_reply(&each(recorded("redis-7.4-server-memory-usage.json")), &measure_args);
            search = after_measure(&search, &measured_of_read(&measured), 20.0);
            let mut type_args = measure_args.clone();
            type_args["step"] = json!("type");
            let typed = parse_reply(&each(recorded("redis-7.4-server-type.json")), &type_args);
            let LargestKeysReply::Type { types } = &typed else { panic!("Expected types, got {typed:?}") };
            search = after_types(&search, types);
            let rows: Vec<(String, String, String)> = search
                .ranking
                .keys
                .iter()
                .map(|key| {
                    let kind = search.types.as_ref().and_then(|types| types.get(&hex_of(key.name.as_slice())));
                    (key_name(key.name.as_slice()), kind.cloned().unwrap_or_default(), size_text(key.bytes))
                })
                .collect();
            assert_eq!(
                rows,
                [
                    ("server:large", "string", "5.1 KB"),
                    ("server:hash", "hash", "504 B"),
                    ("server:list", "list", "72 B"),
                    ("server:small", "string", "64 B"),
                ]
                .map(|(key, kind, memory)| (key.to_owned(), kind.to_owned(), memory.to_owned()))
            );
            assert_eq!(next_call(&search), None);
        }

        #[test]
        fn a_name_that_is_not_valid_utf_8_is_written_as_the_console_writes_a_string() {
            let name = [0x6b_u8, 0xff];
            let args = json!({ "connection": local(), "database": 0, "step": "measure", "keys": [hex_of(&name)] });
            let measured = parse_reply(&[Reply::Redis(RedisReply::Number(42.0))], &args);
            let search = after_measure(
                &LargestKeysSearch { ending: Some(SearchEnd::All), returned: 1.0, ..start_search(0.0, Some(1.0), 0.0) },
                &measured_of_read(&measured),
                1.0,
            );
            assert_eq!(key_name(search.ranking.keys[0].name.as_slice()), "\"k\\xff\"");
        }

        #[test]
        fn go_to_s_find_largest_keys_opens_the_page_on_its_memory_section_and_asks_it_to_search_sending_nothing() {
            let context = context();
            let outcome = request(&context, &Json::Null);
            assert!(commands_of(&outcome).is_empty());
            let Ok(ReadStart::Outcome(Outcome::Run { plan })) = &outcome else {
                panic!("Expected a plan, got {outcome:?}");
            };
            let steps: Vec<String> = plan
                .steps
                .iter()
                .map(|step| match step {
                    Step::App(step) => step.action.clone(),
                    other => json_of(other)["kind"].as_str().unwrap_or_default().to_owned(),
                })
                .collect();
            assert_eq!(steps, ["tab.open"]);
            assert_match(&plan.steps[0], &json!({ "args": { "section": "memory" } }));
            assert_eq!(
                json_of(plan.after.last().unwrap()),
                json!({ "kind": "remember", "key": LARGEST_KEYS_ASK, "value": { "connection": local(), "asked": 1_763_400_000_000_i64 } })
            );
        }

        #[test]
        fn a_reply_is_the_json_of_the_window() {
            let args = json!({ "step": "measure", "keys": [hex_of(b"a"), hex_of(b"b")] });
            let read = parse(&[Reply::Redis(RedisReply::Number(3.0)), Reply::Redis(RedisReply::Null)], &args).unwrap();
            assert_eq!(
                read,
                json!({
                    "step": "measure",
                    "measured": {
                        "kind": "read",
                        "value": [{ "name": json_of(&Bytes::from("a")), "size": 3 }, { "name": json_of(&Bytes::from("b")), "size": null }],
                    },
                })
            );
            assert_eq!(
                call_args(&LargestKeysCall::Scan { cursor: "17".to_owned() }, "c-1", 2.0),
                json!({ "connection": "c-1", "database": 2, "step": "scan", "cursor": "17" })
            );
        }
    }
}
