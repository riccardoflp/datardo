//! Ported from `src/features/server/largest-keys.ts`
//! Feature: server.largest-keys
//!
//! Examines the keys of one database, a bounded number at a time, and lists the ones that take the most memory: `SCAN
//! <cursor> COUNT 500` until the cursor is 0, after each reply `MEMORY USAGE <key> SAMPLES 5` for each key it returned,
//! and at the end `TYPE <key>` for each key of the result. `KEYS` is never sent. A run stops at the first of: every key
//! examined, 100,000 keys examined, 30 seconds (checked after each reply of `SCAN`); **Examine 100,000 more** goes on
//! from the cursor with the ranking so far. The core makes the calls one after the other ([`next`], D84) and sends the
//! page, after each, the counters of its line and the ranking when it changed. It changes nothing, so it is allowed on
//! a read-only connection.

use super::rank_keys::{MeasuredKey, MeasuredSize, RANKED_KEYS_LIMIT, Ranking, largest_keys};
use super::show::open_plan;
use super::types::{
    PartRead, ServerSection, Unavailable, UnavailableKind, bytes_of_hex, failure_of, hex_of, holds_without_case,
    read_part, redis_of, server_command_bytes, text_arg, text_of, whole_arg,
};
use super::unavailable::{part_of, unavailable_sentence};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply};
use datardo_shared::feature::{
    After, Context, ContinuingRead, Decided, FailedRequests, Outcome, ReadFeature, ReadNext, ReadRequest, ReadStart,
    ReadStep, Reply, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, serialize_js_number, to_json};
use serde::de::DeserializeOwned;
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

/// Which call of a search comes next.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchCall {
    /// `SCAN <cursor> COUNT 500`.
    #[default]
    Scan,
    /// `MEMORY USAGE` of each key the last `SCAN` returned.
    Measure,
    /// `TYPE` of each key of the ranking, at the end of a run.
    Type,
}

/// How a run ended: every key examined, a bound reached, cancelled, or a command the server refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchEnd {
    /// `all`.
    All,
    /// `bound`.
    Bound,
    /// `cancelled`: the page says it, once it stopped the read.
    Cancelled,
    /// `unavailable`.
    Unavailable,
}

/// Where a search is, as the arguments of its next call carry it (D84), beside the `connection`, the `database` and the
/// `tabRun` the page started it with: what the page never needs.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LargestKeysCarried {
    /// The call to make.
    #[serde(default)]
    pub call: SearchCall,
    /// The cursor of the next `SCAN`.
    #[serde(default)]
    pub cursor: String,
    /// The ranking so far.
    #[serde(default)]
    pub ranking: Ranking,
    /// The keys of the last `SCAN`, still to be measured, in hexadecimal.
    #[serde(default)]
    pub pending: Vec<String>,
    /// The keys `SCAN` returned, in every run.
    #[serde(default)]
    pub returned: f64,
    /// The keys `SCAN` returned in this run.
    #[serde(default)]
    pub returned_this_run: f64,
    /// When this run started, in ms (`context.now` of its first call).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_started_at: Option<f64>,
    /// How the run ends once `pending` is measured and the types are read (`all` or `bound`); set by the reply of
    /// `SCAN` that reached it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ending: Option<SearchEnd>,
    /// The calls of the whole search.
    #[serde(default)]
    pub calls: u64,
    /// The first call of a run that **Examine 100,000 more** started: the run's counters and its time start again.
    #[serde(default)]
    pub resume: bool,
}

/// The fields of [`LargestKeysCarried`], which the arguments of the next call replace.
const CARRIED: [&str; 10] = [
    "call",
    "cursor",
    "ranking",
    "pending",
    "returned",
    "returnedThisRun",
    "runStartedAt",
    "ending",
    "calls",
    "resume",
];

fn carried_of(args: &Json) -> LargestKeysCarried {
    serde_json::from_value(args.clone()).unwrap_or_default()
}

/// The end a run goes to: that of a run before is not this run's, but every key examined stays so.
fn ending_of(carried: &LargestKeysCarried) -> Option<SearchEnd> {
    match carried.ending {
        Some(SearchEnd::Bound) if carried.resume => None,
        ending => ending,
    }
}

/// The call the arguments make: a resume after the types of a run that reached its bound scans on from the cursor.
fn call_of(carried: &LargestKeysCarried) -> SearchCall {
    match carried.call {
        SearchCall::Type if ending_of(carried).is_none() => SearchCall::Scan,
        SearchCall::Measure if carried.pending.is_empty() => SearchCall::Scan,
        call => call,
    }
}

/// Feature: server.largest-keys — one call of the search, as the arguments carry it (`SCAN`, the `MEMORY USAGE` of
/// the keys pending, or the `TYPE` of the ranking), all in one round trip, on the `database` of the search. Started
/// with no `connection`, it is Go to's **Find largest keys**.
///
/// # Errors
/// Those of the plan that opens the page, when it is started with no connection.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = text_arg(Some(args), "connection");
    if connection.is_empty() {
        return asked_from_go_to(context).map(ReadStart::Outcome);
    }
    let connection = ConnectionId::from(connection);
    // A database past what a request can name is the last one it can: no server has that many.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let database = whole_arg(Some(args), "database", 0.0) as u32;
    let carried = carried_of(args);
    let word = |text: &str| Bytes::from_text(text);
    let commands: Vec<Vec<Bytes>> = match call_of(&carried) {
        SearchCall::Measure => carried
            .pending
            .iter()
            .map(|key| {
                let key = Bytes(bytes_of_hex(key));
                vec![word("MEMORY"), word("USAGE"), key, word("SAMPLES"), word(&MEMORY_SAMPLES.to_string())]
            })
            .collect(),
        SearchCall::Type => carried.ranking.keys.iter().map(|key| vec![word("TYPE"), key.name.clone()]).collect(),
        SearchCall::Scan => {
            let cursor = if carried.cursor.is_empty() { "0" } else { carried.cursor.as_str() };
            vec![vec![word("SCAN"), word(cursor), word("COUNT"), word(&SCAN_COUNT.to_string())]]
        }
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

/// Feature: server.largest-keys — what one call gave, by the call the arguments make.
#[must_use]
pub fn parse_reply(replies: &[Reply], args: &Json) -> LargestKeysReply {
    let carried = carried_of(args);
    match call_of(&carried) {
        SearchCall::Measure => LargestKeysReply::Measure {
            measured: measured_of(replies, carried.pending.iter().map(|key| bytes_of_hex(key)).collect()),
        },
        SearchCall::Type => LargestKeysReply::Type {
            types: carried
                .ranking
                .keys
                .iter()
                .enumerate()
                .filter_map(|(index, key)| {
                    let reply = replies.get(index);
                    (failure_of(reply).is_none() && reply.is_some())
                        .then(|| (hex_of(key.name.as_slice()), text_of(redis_of(reply))))
                })
                .collect(),
        },
        SearchCall::Scan => LargestKeysReply::Scan { page: part_of("SCAN", replies.first(), scan_page) },
    }
}

/// Feature: server.largest-keys — what one call gave, as the JSON [`next`] reads.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&parse_reply(replies, args)))
}

/// What a step of the search sends to the page: the counters of its line, the ranking when it changed, the types at
/// the end, how the run ended, and which run of the tab it is (`tabRun`, as the page gave it). The ranking is at most
/// 100 keys: it comes whole, so the page ranks nothing.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LargestKeysDelta {
    /// The ranking so far, when this step measured keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranking: Option<Ranking>,
    /// The keys `SCAN` returned, in every run.
    #[serde(serialize_with = "serialize_js_number")]
    pub returned: f64,
    /// How long this run has gone on, in ms, when this step's call was made.
    #[serde(serialize_with = "serialize_js_number")]
    pub run_ms: f64,
    /// The type of each key of the ranking, by the hexadecimal of its name, once `TYPE` answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<BTreeMap<String, String>>,
    /// How the run ends once the types are read: what the page shows if `TYPE` cannot be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ending: Option<SearchEnd>,
    /// How the run ended; none while it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<SearchEnd>,
    /// The command the server refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<Unavailable>,
    /// The calls of the whole search: a step the page already has is left.
    pub calls: u64,
    /// Which run of the tab this is, as the page started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_run: Option<Json>,
}

/// A part read back from its JSON (`{ kind: 'read', value }` or `{ kind: 'unavailable', unavailable }`).
fn part_read_of<T: DeserializeOwned>(json: Option<&Json>) -> Option<PartRead<T>> {
    let json = json?;
    match json.get("kind")?.as_str()? {
        "read" => serde_json::from_value(json.get("value").cloned().unwrap_or(Json::Null)).ok().map(PartRead::Read),
        "unavailable" => serde_json::from_value(json.get("unavailable")?.clone()).ok().map(PartRead::Unavailable),
        _ => None,
    }
}

/// The arguments of the next call: those given (the connection, the database, the run of the tab), with where the
/// search is.
fn next_args(args: &Json, carried: &LargestKeysCarried) -> Json {
    let mut next = args.as_object().cloned().unwrap_or_default();
    for name in CARRIED {
        next.remove(name);
    }
    if let Json::Object(carried) = to_json(carried) {
        next.extend(carried);
    }
    Json::Object(next)
}

/// A step that sends `delta` and makes the next call at once.
fn going_on(delta: &LargestKeysDelta, args: &Json, carried: &LargestKeysCarried) -> ReadStep {
    ReadStep { delta: to_json(delta), next: ReadNext::Continue(next_args(args, carried)) }
}

/// The end of a run, reached at `end`: the `TYPE` of the ranking first, when it has keys; then the end of the search,
/// or a pause **Examine 100,000 more** goes on from.
fn ended(mut delta: LargestKeysDelta, args: &Json, mut carried: LargestKeysCarried, end: SearchEnd) -> ReadStep {
    carried.pending = Vec::new();
    if carried.call != SearchCall::Type && !carried.ranking.keys.is_empty() {
        delta.ending = Some(end);
        carried.call = SearchCall::Type;
        carried.ending = Some(end);
        return going_on(&delta, args, &carried);
    }
    delta.ended = Some(end);
    carried.call = SearchCall::Scan;
    carried.ending = Some(end);
    let next = match end {
        SearchEnd::Bound => ReadNext::Pause(next_args(args, &carried)),
        SearchEnd::All | SearchEnd::Cancelled | SearchEnd::Unavailable => ReadNext::End,
    };
    ReadStep { delta: to_json(&delta), next }
}

/// The end of a search whose command the server refused: the ranking so far stays on the page.
fn refused(mut delta: LargestKeysDelta, unavailable: Unavailable) -> ReadStep {
    delta.ended = Some(SearchEnd::Unavailable);
    delta.unavailable = Some(unavailable);
    ReadStep { delta: to_json(&delta), next: ReadNext::End }
}

/// Feature: server.largest-keys — what a call sends and what follows it. A `SCAN` sends the keys returned so far and
/// measures those it returned next; their `MEMORY USAGE` sends the ranking after them; once the cursor is 0, 100,000
/// keys were returned in this run, or this run has gone on 30 seconds (`context.now`), the `TYPE` of the ranking ends
/// the run: the search ends, or pauses for **Examine 100,000 more**. A command the server refuses ends it.
#[must_use]
pub fn next(context: &Context, result: &Json, args: &Json) -> ReadStep {
    let given = carried_of(args);
    let call = call_of(&given);
    let started = match given.run_started_at {
        Some(started) if !given.resume => started,
        _ => context.now,
    };
    let mut carried = LargestKeysCarried {
        call,
        returned_this_run: if given.resume { 0.0 } else { given.returned_this_run },
        run_started_at: Some(started),
        ending: ending_of(&given),
        calls: given.calls + 1,
        resume: false,
        ..given
    };
    let run_ms = context.now - started;
    let mut delta = LargestKeysDelta {
        ranking: None,
        returned: carried.returned,
        run_ms,
        types: None,
        ending: None,
        ended: None,
        unavailable: None,
        calls: carried.calls,
        tab_run: args.get("tabRun").cloned(),
    };
    match call {
        SearchCall::Scan => {
            let page = match part_read_of::<ScanPage>(result.get("page")) {
                Some(PartRead::Read(page)) => page,
                Some(PartRead::Unavailable(unavailable)) => return refused(delta, unavailable),
                None => return ReadStep { delta: Json::Null, next: ReadNext::End },
            };
            let count = page.keys.len() as f64;
            carried.returned += count;
            carried.returned_this_run += count;
            delta.returned = carried.returned;
            let reached = if page.cursor == "0" {
                Some(SearchEnd::All)
            } else if carried.returned_this_run >= KEYS_PER_RUN || run_ms >= RUN_TIME_LIMIT_MS {
                Some(SearchEnd::Bound)
            } else {
                None
            };
            carried.cursor = page.cursor;
            carried.ending = reached;
            carried.pending = page.keys.iter().map(|key| hex_of(key.as_slice())).collect();
            match reached {
                Some(end) if carried.pending.is_empty() => ended(delta, args, carried, end),
                _ => {
                    if !carried.pending.is_empty() {
                        carried.call = SearchCall::Measure;
                    }
                    going_on(&delta, args, &carried)
                }
            }
        }
        SearchCall::Measure => {
            let measured = match part_read_of::<Vec<MeasuredKey>>(result.get("measured")) {
                Some(PartRead::Read(measured)) => measured,
                Some(PartRead::Unavailable(unavailable)) => return refused(delta, unavailable),
                None => return ReadStep { delta: Json::Null, next: ReadNext::End },
            };
            carried.ranking = largest_keys(&carried.ranking, &measured, RANKED_KEYS_LIMIT);
            carried.pending = Vec::new();
            delta.ranking = Some(carried.ranking.clone());
            match carried.ending {
                Some(end) => ended(delta, args, carried, end),
                None => {
                    carried.call = SearchCall::Scan;
                    going_on(&delta, args, &carried)
                }
            }
        }
        SearchCall::Type => {
            let types: Vec<(String, String)> =
                result.get("types").and_then(|types| serde_json::from_value(types.clone()).ok()).unwrap_or_default();
            delta.types = Some(types.into_iter().collect());
            let end = carried.ending.unwrap_or(SearchEnd::All);
            ended(delta, args, carried, end)
        }
    }
}

/// `server.largest-keys`: the search of the largest keys of a Server page, call after call in the core (D84).
pub const LARGEST_KEYS_READ: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "server.largest-keys", request, parse, after: None }, next };

#[cfg(test)]
mod tests {
    mod server_largest_keys {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match, from_json};
        use crate::server::testing::{
            cache_local, cache_production, commands_of, context_on, context_on_local, failed, json_of, recorded,
            server_state,
        };
        use crate::server::types::size_text;
        use datardo_shared::feature::Step;
        use serde_json::json;
        use std::collections::HashSet;

        fn context_at(now: f64) -> Context {
            Context { now, ..context_on_local("server.largest-keys") }
        }

        fn local() -> String {
            cache_local().saved.id.to_string()
        }

        /// The arguments the page starts a search with.
        fn started(database: u32) -> Json {
            json!({ "connection": local(), "database": database, "tabRun": 1 })
        }

        /// The arguments of a resume, as the runner makes them from those kept and those the page gives.
        fn resumed(kept: &Json, tab_run: u64) -> Json {
            let mut more = kept.clone();
            more["resume"] = json!(true);
            more["tabRun"] = json!(tab_run);
            more
        }

        /// A database of `count` keys `k1` … whose size is their number, scanned 500 at a time; some keys vanish.
        struct Server {
            count: u64,
            vanished: HashSet<String>,
            sent: Vec<String>,
            /// The time, in ms, each call of SCAN takes.
            scan_ms: f64,
            /// The time, in ms, of the next call.
            clock: f64,
        }

        impl Server {
            fn new(count: u64) -> Self {
                Self { count, vanished: HashSet::new(), sent: Vec::new(), scan_ms: 10.0, clock: 0.0 }
            }
        }

        fn text(value: &str) -> RedisReply {
            RedisReply::Bytes(value.into())
        }

        fn reply(server: &mut Server, commands: &[String]) -> Vec<Reply> {
            server.sent.extend(commands.iter().cloned());
            commands
                .iter()
                .map(|command| {
                    let words: Vec<&str> = command.split(' ').collect();
                    if words[0] == "SCAN" {
                        server.clock += server.scan_ms;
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

        /// What a run sent to the page: each delta, and how it ended.
        struct Run {
            deltas: Vec<LargestKeysDelta>,
            next: ReadNext,
        }

        impl Run {
            fn last(&self) -> &LargestKeysDelta {
                self.deltas.last().unwrap()
            }

            /// The ranking as the page has it: the last one sent.
            fn ranking(&self) -> Ranking {
                self.deltas.iter().rev().find_map(|delta| delta.ranking.clone()).unwrap_or_default()
            }

            /// The arguments the runner keeps: those of a pause, or of the call **Cancel** stopped.
            fn kept(&self) -> Json {
                match &self.next {
                    ReadNext::Pause(args) | ReadNext::Continue(args) => args.clone(),
                    ReadNext::End => panic!("ended"),
                }
            }
        }

        /// Makes the calls of a run as the runner does, each with the time it is made, until it pauses or ends, or
        /// until `stop_after` keys were measured: then **Cancel** stops the call that would follow, whose arguments
        /// the runner keeps.
        fn drive(server: &mut Server, from: Json, stop_after: Option<u64>) -> Run {
            let mut args = from;
            let mut deltas = Vec::new();
            loop {
                let context = context_at(server.clock);
                let read = request(&context, &args);
                let replies = reply(server, &commands_of(&read));
                let result = parse(&replies, &args).unwrap();
                let step = next(&context, &result, &args);
                if !step.delta.is_null() {
                    deltas.push(from_json::<LargestKeysDelta>(step.delta));
                }
                match step.next {
                    ReadNext::Continue(more) => {
                        let measured = deltas.iter().rev().find_map(|delta| delta.ranking.as_ref());
                        if stop_after.is_some_and(|stop| measured.is_some_and(|ranking| ranking.examined >= stop)) {
                            return Run { deltas, next: ReadNext::Continue(more) };
                        }
                        args = more;
                    }
                    other => return Run { deltas, next: other },
                }
            }
        }

        fn count_starting(sent: &[String], start: &str) -> usize {
            sent.iter().filter(|each| each.starts_with(start)).count()
        }

        fn names(ranking: &Ranking) -> Vec<String> {
            ranking.keys.iter().map(|key| String::from_utf8_lossy(key.name.as_slice()).into_owned()).collect()
        }

        #[test]
        fn on_12_500_keys_scan_0_count_500_and_its_followers_until_0_one_memory_usage_per_key_at_most_100_type_no_keys()
        {
            let mut server = Server::new(12_500);
            let run = drive(&mut server, started(0), None);
            let scans: Vec<&String> = server.sent.iter().filter(|each| each.starts_with("SCAN")).collect();
            assert_eq!(scans[0], "SCAN 0 COUNT 500");
            assert_eq!(scans.len(), 25);
            assert_eq!(scans.last().unwrap().as_str(), "SCAN 12000 COUNT 500");
            assert_eq!(count_starting(&server.sent, "MEMORY USAGE"), 12_500);
            assert!(server.sent.iter().any(|each| each == "MEMORY USAGE k1 SAMPLES 5"));
            assert_eq!(count_starting(&server.sent, "TYPE"), 100);
            assert_eq!(count_starting(&server.sent, "KEYS"), 0);
            assert_eq!(run.next, ReadNext::End);
            let last = run.last();
            assert_eq!(last.ended, Some(SearchEnd::All));
            assert_eq!((last.returned, last.run_ms), (12_500.0, 250.0));
            assert_eq!(last.types.as_ref().map(BTreeMap::len), Some(100));
            // The line goes on while it runs: each call sends what SCAN returned so far, none ended.
            assert!(run.deltas[..run.deltas.len() - 1].iter().all(|delta| delta.ended.is_none()));
            assert_eq!(run.deltas[0].returned, 500.0);
        }

        #[test]
        fn each_call_is_sent_on_the_database_of_the_search() {
            let read = request(&context_at(0.0), &started(3));
            let Ok(ReadStart::Request(ReadRequest::Engine { requests, .. })) = read else {
                panic!("Expected a read, got {read:?}");
            };
            assert_match(&requests[0].request, &json!({ "database": 3 }));
        }

        #[test]
        fn on_1_204_311_keys_it_stops_at_100_000_with_100_rows_and_the_line_of_a_bound_reached() {
            // The rows of the table, the line and the control (`largestKeysView`, of `server/memory.ts`) are drawn in
            // TypeScript from what the deltas give.
            let mut server = Server::new(1_204_311);
            let run = drive(&mut server, started(0), None);
            let last = run.last();
            assert_eq!(last.ended, Some(SearchEnd::Bound));
            assert_eq!((last.returned, last.run_ms), (100_000.0, 2000.0));
            assert!(matches!(run.next, ReadNext::Pause(_)));
            let ranking = run.ranking();
            assert_eq!(ranking.keys.len(), 100);
            assert_eq!(ranking.keys[0].name, Bytes::from("k100000"));
            assert_eq!(
                last.types.as_ref().and_then(|types| types.get(&hex_of(b"k100000"))).map(String::as_str),
                Some("string")
            );
        }

        #[test]
        fn examine_100_000_more_sends_scan_with_the_last_cursor_and_a_larger_key_takes_its_place_in_the_table() {
            let mut server = Server::new(1_204_311);
            let first = drive(&mut server, started(0), None);
            server.sent.clear();
            server.clock = 50_000.0;
            let second = drive(&mut server, resumed(&first.kept(), 2), None);
            assert_eq!(server.sent[0], "SCAN 100000 COUNT 500");
            let last = second.last();
            assert_eq!(last.returned, 200_000.0);
            assert_eq!(second.ranking().keys[0].bytes, 200_000.0);
            assert_eq!(second.ranking().examined, 200_000);
            assert_eq!(last.ended, Some(SearchEnd::Bound));
            // A run of its own: 100,000 more keys, its own time, the run of the tab that started it.
            assert_eq!(last.run_ms, 2000.0);
            assert_eq!(last.tab_run, Some(json!(2)));
            assert!(second.deltas[0].calls > first.last().calls);
        }

        #[test]
        fn a_search_that_reaches_30_seconds_stops_after_the_reply_in_progress_with_the_same_line_and_its_own_count() {
            let mut server = Server { scan_ms: 1000.0, ..Server::new(1_204_311) };
            let run = drive(&mut server, started(0), None);
            let last = run.last();
            assert_eq!(last.ended, Some(SearchEnd::Bound));
            // The 31st SCAN is made at 30 s: its keys are measured, then the run stops.
            assert_eq!(last.returned, 15_500.0);
            assert_eq!(count_starting(&server.sent, "MEMORY"), 15_500);
            assert_eq!(count_starting(&server.sent, "SCAN"), 31);
            assert_eq!(last.run_ms, 31_000.0);
            assert!(matches!(run.next, ReadNext::Pause(_)));
        }

        #[test]
        fn cancel_after_37_500_keys_leaves_the_table_with_the_ranking_of_those_37_500() {
            // The page marks the search cancelled itself once it stopped the read (`stopRead`): the runner then keeps
            // the arguments of the call it stopped, and **Examine 100,000 more** makes that call again.
            let mut server = Server::new(1_204_311);
            let run = drive(&mut server, started(0), Some(37_500));
            let ranking = run.ranking();
            assert_eq!(ranking.examined, 37_500);
            assert_eq!(ranking.keys[0].bytes, 37_500.0);
            assert_eq!(run.last().returned, 37_500.0);
            assert!(run.deltas.iter().all(|delta| delta.ended.is_none()));
            server.sent.clear();
            let more = drive(&mut server, resumed(&run.kept(), 2), Some(37_600));
            assert_eq!(server.sent[0], "SCAN 37500 COUNT 500");
            assert_eq!(more.ranking().keys[0].bytes, 38_000.0);
        }

        #[test]
        fn a_key_deleted_between_scan_and_memory_usage_is_in_no_row_and_stops_nothing() {
            let mut server = Server { vanished: ["k1000", "k999"].map(str::to_owned).into(), ..Server::new(1000) };
            let run = drive(&mut server, started(0), None);
            assert_eq!(run.last().ended, Some(SearchEnd::All));
            let ranking = run.ranking();
            assert_eq!(ranking.skipped, 2);
            assert_eq!(ranking.keys[0].bytes, 998.0);
            assert!(!names(&ranking).contains(&"k1000".to_owned()));
        }

        #[test]
        fn a_key_the_user_may_not_read_is_counted_and_stops_nothing() {
            let args = json!({
                "connection": local(), "database": 0, "call": "measure", "cursor": "0", "ending": "all", "returned": 2,
                "runStartedAt": 0, "pending": [hex_of(b"a"), hex_of(b"secret:b")],
            });
            assert_eq!(
                commands_of(&request(&context_at(0.0), &args)),
                ["MEMORY USAGE a SAMPLES 5", "MEMORY USAGE secret:b SAMPLES 5"]
            );
            let replies = [Reply::Redis(RedisReply::Number(10.0)), failed("NOPERM No permissions to access a key")];
            let step = next(&context_at(1000.0), &parse(&replies, &args).unwrap(), &args);
            let delta: LargestKeysDelta = from_json(step.delta);
            assert_match(&delta.ranking, &json!({ "examined": 1, "failed": 1 }));
            assert_eq!(delta.ending, Some(SearchEnd::All));
            let ReadNext::Continue(typed) = step.next else { panic!("no types read") };
            assert_eq!(commands_of(&request(&context_at(1000.0), &typed)), ["TYPE a"]);
        }

        #[test]
        fn memory_usage_refused_for_the_command_stops_the_search_with_its_sentence_scan_refused_gives_its_own() {
            let args = json!({ "connection": local(), "database": 0, "call": "measure", "pending": [hex_of(b"a")] });
            let replies = [failed("NOPERM User app has no permissions to run the 'memory|usage' command")];
            let step = next(&context_at(5.0), &parse(&replies, &args).unwrap(), &args);
            assert_eq!(step.next, ReadNext::End);
            let delta: LargestKeysDelta = from_json(step.delta);
            assert_eq!(delta.ended, Some(SearchEnd::Unavailable));
            assert!(delta.unavailable.unwrap().sentence.starts_with("MEMORY USAGE needs a user that may run it: "));
            let scan = [failed("NOPERM User app has no permissions to run the 'scan' command")];
            let step = next(&context_at(5.0), &parse(&scan, &started(0)).unwrap(), &started(0));
            assert_eq!(step.next, ReadNext::End);
            let delta: LargestKeysDelta = from_json(step.delta);
            assert!(delta.unavailable.unwrap().sentence.starts_with("SCAN needs a user that may run it: "));
        }

        #[test]
        fn on_cache_production_the_search_runs() {
            // **Delete key…** of a row is `key.delete`'s, which refuses it on a read-only connection.
            let production = context_on("server.largest-keys", &cache_production(), server_state());
            let args = json!({ "connection": cache_production().saved.id.as_str(), "database": 0 });
            assert_eq!(commands_of(&request(&production, &args)), ["SCAN 0 COUNT 500"]);
        }

        #[test]
        fn an_empty_database_shows_db0_has_no_keys_and_sends_one_scan() {
            let mut server = Server::new(0);
            let run = drive(&mut server, started(0), None);
            assert_eq!(server.sent, ["SCAN 0 COUNT 500"]);
            assert_eq!(run.next, ReadNext::End);
            assert_eq!(run.deltas.len(), 1);
            assert_eq!((run.last().ended, run.last().returned), (Some(SearchEnd::All), 0.0));
            assert!(run.ranking().keys.is_empty());
        }

        #[test]
        fn the_recorded_replies_of_redis_7_4_rank_server_large_first_with_its_type() {
            let each = |reply: Reply| match reply {
                Reply::Redis(RedisReply::Array(items)) => items.into_iter().map(Reply::Redis).collect::<Vec<_>>(),
                other => vec![other],
            };
            let first = started(15);
            let scan = parse(&[recorded("redis-7.4-server-scan.json")], &first).unwrap();
            let ReadNext::Continue(measure) = next(&context_at(0.0), &scan, &first).next else {
                panic!("nothing to measure")
            };
            let replies = each(recorded("redis-7.4-server-memory-usage.json"));
            let measured = next(&context_at(10.0), &parse(&replies, &measure).unwrap(), &measure);
            let ReadNext::Continue(typed) = measured.next else { panic!("no types read") };
            let ranking = from_json::<LargestKeysDelta>(measured.delta).ranking.unwrap();
            // The types were recorded in the order SCAN returned the keys; TYPE asks them in the order of the ranking.
            let scanned = commands_of(&request(&context_at(10.0), &measure));
            let recorded_types = each(recorded("redis-7.4-server-type.json"));
            let replies: Vec<Reply> = commands_of(&request(&context_at(20.0), &typed))
                .iter()
                .map(|asked| {
                    let key = asked.trim_start_matches("TYPE ");
                    let at = scanned.iter().position(|each| each.split(' ').nth(2) == Some(key)).unwrap();
                    recorded_types[at].clone()
                })
                .collect();
            let types = next(&context_at(20.0), &parse(&replies, &typed).unwrap(), &typed);
            assert_eq!(types.next, ReadNext::End);
            let types = from_json::<LargestKeysDelta>(types.delta).types.unwrap();
            let rows: Vec<(String, String, String)> = ranking
                .keys
                .iter()
                .map(|key| {
                    let kind = types.get(&hex_of(key.name.as_slice())).cloned().unwrap_or_default();
                    (String::from_utf8_lossy(key.name.as_slice()).into_owned(), kind, size_text(key.bytes))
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
        }

        #[test]
        fn a_type_that_fails_gives_no_type_and_the_run_ends_as_it_would_have() {
            let args = json!({
                "connection": local(), "database": 0, "call": "type", "cursor": "0", "ending": "all", "runStartedAt": 0,
                "ranking": {
                    "keys": [{ "name": json_of(&Bytes::from("a")), "bytes": 3 }],
                    "examined": 1, "skipped": 0, "failed": 0,
                },
            });
            let step = next(&context_at(5.0), &parse(&[failed("NOPERM")], &args).unwrap(), &args);
            assert_eq!(step.next, ReadNext::End);
            let delta: LargestKeysDelta = from_json(step.delta);
            assert_eq!(delta.types, Some(BTreeMap::new()));
            assert_eq!(delta.ended, Some(SearchEnd::All));
        }

        #[test]
        fn go_to_s_find_largest_keys_opens_the_page_on_its_memory_section_and_asks_it_to_search_sending_nothing() {
            let context = context_on_local("server.largest-keys");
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
        fn a_delta_is_the_json_of_the_page() {
            let mut server = Server::new(2);
            let run = drive(&mut server, started(0), None);
            let name = |text: &str| json_of(&Bytes::from(text));
            assert_json(
                &run.deltas,
                &json!([
                    { "returned": 2, "runMs": 0, "calls": 1, "tabRun": 1 },
                    {
                        "ranking": {
                            "keys": [{ "name": name("k2"), "bytes": 2 }, { "name": name("k1"), "bytes": 1 }],
                            "examined": 2, "skipped": 0, "failed": 0,
                        },
                        "returned": 2, "runMs": 10, "ending": "all", "calls": 2, "tabRun": 1,
                    },
                    {
                        "returned": 2, "runMs": 10, "types": { hex_of(b"k1"): "string", hex_of(b"k2"): "string" },
                        "ended": "all", "calls": 3, "tabRun": 1,
                    },
                ]),
            );
        }
    }
}
