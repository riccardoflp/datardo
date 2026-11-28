//! Ported from `src/features/key/scan.ts`
//! Feature: key.scan
//!
//! Lists the keys of a database that match a pattern and a type, a page at a time, without ever blocking the server:
//! `SCAN <cursor> MATCH <pattern> TYPE <type> COUNT 500`, never `KEYS` (R9.3). The core calls it again with the cursor
//! each reply gives until the scan is complete or the run stops (500 keys found, or 200 calls), sending the page the
//! rows each call adds (D84), and **Scan more** starts another run from where it stopped. Without a type filter, the
//! type of each key found is read by the next call, in one pipeline of `TYPE`.

use super::pattern::EVERY_KEY;
use super::text;
use super::types::{
    KeyName, KeyType, TypeFilter, database_at, error_of, fields_of, hex_of, name_of_text, names_of_hex, number_of,
    redis_reply, text_at, type_filter_of, word_of, words,
};
use datardo_shared::connection::ServerInfo;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, redis_command_bytes};
use datardo_shared::feature::{
    Context, ContinuingRead, Decided, Failure, ReadFeature, ReadNext, ReadRequest, ReadStart, ReadStep, Reply, refuse,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_number_text, string_to_number};
use datardo_shared::json::{Bytes, Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

/// What `SCAN` asks the server to look at in one call (Datardo's choice).
pub const SCAN_COUNT: usize = 500;

/// A run stops once it has found this many keys (Datardo's choice).
pub const RUN_FINDS: usize = 500;

/// A run stops after this many calls, about 100,000 keys scanned (Datardo's choice).
pub const RUN_CALLS: usize = 200;

/// How long each call may take, in ms (R9.2).
pub const TIME_LIMIT_MS: u64 = 10_000;

/// What one call is made with.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanArgs {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: u32,
    /// The pattern as `key.pattern` gave it.
    pub pattern: String,
    /// The type asked.
    #[serde(rename = "type")]
    pub type_: TypeFilter,
    /// The cursor the last reply gave; `0` starts a new scan.
    pub cursor: String,
    /// The text typed, when it was plain: a key of exactly that name is read with `TYPE <text>` on cursor 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain: Option<String>,
}

/// The arguments of a call, from what the page sent.
#[must_use]
pub fn scan_args(args: &Json) -> ScanArgs {
    let fields = fields_of(Some(args));
    ScanArgs {
        connection: ConnectionId::from(text_at(fields, "connection").unwrap_or("")),
        database: database_at(fields, "database").unwrap_or(0),
        pattern: text_at(fields, "pattern").unwrap_or(EVERY_KEY).to_owned(),
        type_: type_filter_of(fields.get("type")),
        cursor: text_at(fields, "cursor").unwrap_or("0").to_owned(),
        plain: text_at(fields, "plain").map(str::to_owned),
    }
}

/// `SCAN <cursor> [MATCH <pattern>] [TYPE <type>] COUNT 500`, as the commands of the scan write it.
#[must_use]
pub fn scan_command(pattern: &str, type_: TypeFilter, cursor: &str) -> Vec<String> {
    let mut command = vec!["SCAN".to_owned(), cursor.to_owned()];
    if pattern != EVERY_KEY {
        command.extend(["MATCH".to_owned(), pattern.to_owned()]);
    }
    if let TypeFilter::Of(known) = type_ {
        command.extend(["TYPE".to_owned(), known.as_str().to_owned()]);
    }
    command.extend(["COUNT".to_owned(), SCAN_COUNT.to_string()]);
    command
}

/// One command of the scan, on the connection and in the database, with its time limit.
#[must_use]
pub fn scan_call(connection: &ConnectionId, database: u32, command: Vec<Bytes>) -> ConnectionRequest {
    let mut request = redis_command_bytes(database, command);
    request.time_limit_ms = Some(TIME_LIMIT_MS);
    ConnectionRequest { connection: connection.clone(), request: EngineRequest::Redis(request) }
}

/// Whether the server accepts `TYPE` in `SCAN`: Redis 6.0 and later, which every server Datardo speaks to is.
fn filters_by_type(context: &Context, connection: &ConnectionId) -> bool {
    let server = context.state.connections.live.get(connection.as_str()).and_then(|live| live.server.as_ref());
    let Some(ServerInfo::Redis(server)) = server else {
        return true;
    };
    let major = string_to_number(server.redis_version.split('.').next().unwrap_or(""));
    major >= 6.0
}

/// Feature: key.scan — one call: the `SCAN`, and on cursor 0 `DBSIZE` and, for a plain text, `TYPE <text>`. Refused
/// on a server that cannot filter by type (`/unsupported`).
///
/// # Errors
/// Never.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = scan_args(args);
    if asked.type_ != TypeFilter::All && !filters_by_type(context, &asked.connection) {
        return Ok(ReadStart::Outcome(refuse("key.scan/unsupported", text::scan::NO_TYPE_FILTER)));
    }
    let first = asked.cursor == "0";
    let scan: Vec<Bytes> =
        scan_command(&asked.pattern, asked.type_, &asked.cursor).iter().map(|word| Bytes::from_text(word)).collect();
    let mut requests = vec![scan_call(&asked.connection, asked.database, scan)];
    if first {
        requests.push(scan_call(&asked.connection, asked.database, words(&["DBSIZE"])));
        if let Some(plain) = &asked.plain {
            let mut type_command = words(&["TYPE"]);
            type_command.push(name_of_text(plain));
            requests.push(scan_call(&asked.connection, asked.database, type_command));
        }
    }
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

/// The key with exactly the name typed, when it exists (and is of the type asked).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ExactKey {
    /// Its name.
    pub name: KeyName,
    /// Its type.
    #[serde(rename = "type")]
    pub type_: KeyType,
}

/// What one call gives: the next cursor, the names found, and on cursor 0 the total and the key named as typed.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ScanPage {
    /// The next cursor; `0` once the scan is complete.
    pub cursor: String,
    /// The names found.
    pub keys: Vec<KeyName>,
    /// What `DBSIZE` answered, on cursor 0.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "datardo_shared::js::serialize_opt_js_number"
    )]
    pub total: Option<f64>,
    /// The key with exactly the name typed, when it exists (and is of the type asked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact: Option<ExactKey>,
}

fn exact_of(reply: Option<&RedisReply>, asked: &ScanArgs) -> Option<ExactKey> {
    let plain = asked.plain.as_ref()?;
    let type_ = word_of(reply).filter(|type_| type_ != "none")?;
    let wanted = match asked.type_ {
        TypeFilter::All => true,
        TypeFilter::Of(known) => known.as_str() == type_,
    };
    wanted.then(|| ExactKey { name: name_of_text(plain), type_ })
}

/// Feature: key.scan — the cursor and the names of the `SCAN` reply, the `DBSIZE` and the key named as typed.
///
/// # Errors
/// When the reply of `SCAN` is not a cursor and a list of keys: the server's error, when it gave one.
pub fn parse_page(replies: &[Reply], args: &Json) -> Decided<ScanPage> {
    let asked = scan_args(args);
    let scan = redis_reply(replies, 0);
    let Some(RedisReply::Array(scan)) = scan else {
        return Err(Failure::new(error_of(scan).unwrap_or("SCAN did not give a cursor and a list of keys.")));
    };
    let cursor = scan.first();
    let names = match scan.get(1) {
        Some(RedisReply::Array(keys)) => {
            keys.iter().filter_map(|each| each.bytes().map(Bytes::from)).collect::<Vec<KeyName>>()
        }
        _ => vec![],
    };
    Ok(ScanPage {
        cursor: word_of(cursor)
            .or_else(|| cursor.and_then(RedisReply::number).map(js_number_text))
            .unwrap_or_else(|| "0".to_owned()),
        keys: names,
        total: number_of(redis_reply(replies, 1)),
        exact: exact_of(redis_reply(replies, 2), &asked),
    })
}

/// Feature: key.scan — [`parse_page`] as the JSON the page receives.
///
/// # Errors
/// As [`parse_page`].
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    parse_page(replies, args).map(|page| to_json(&page))
}

/// What the `TYPE` of each key is read with: the names found, in hexadecimal.
#[must_use]
pub fn types_args(connection: &ConnectionId, database: u32, keys: &[KeyName]) -> Json {
    json!({
        "connection": connection.as_str(),
        "database": database,
        "keys": keys.iter().map(|key| hex_of(key.as_slice())).collect::<Vec<_>>(),
    })
}

/// The `TYPE <key>` of each key a reply returned, in one pipeline for each key a reply returned, when no type is asked.
///
/// # Errors
/// Never.
pub fn types_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = fields_of(Some(args));
    let connection = ConnectionId::from(text_at(fields, "connection").unwrap_or(""));
    let database = database_at(fields, "database").unwrap_or(0);
    let requests = names_of_hex(fields.get("keys"))
        .into_iter()
        .map(|name| {
            let mut command = words(&["TYPE"]);
            command.push(name);
            scan_call(&connection, database, command)
        })
        .collect();
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

/// The type of each key, in order; `none` for a key that is gone.
#[must_use]
pub fn parse_types(replies: &[Reply]) -> Vec<KeyType> {
    (0..replies.len()).map(|index| word_of(redis_reply(replies, index)).unwrap_or_else(|| "none".to_owned())).collect()
}

/// A row of the scan: a key, its type when known, and whether it is gone.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ScanRow {
    /// Its name.
    pub name: KeyName,
    /// Its type, when known.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<KeyType>,
    /// Whether it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gone: Option<bool>,
}

/// The calls and the keys found of the run in progress.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ScanRun {
    /// The calls of the run.
    pub calls: usize,
    /// The keys it found.
    pub found: usize,
}

/// How a run ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanEnded {
    /// The cursor came back 0.
    Complete,
    /// The run found 500 keys or made 200 calls.
    Stopped,
}

/// A scan of the keys tab: the rows found, where it is, and how it ended.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ScanState {
    /// The rows found.
    pub rows: Vec<ScanRow>,
    /// The cursor.
    pub cursor: String,
    /// What `DBSIZE` answered when the scan started.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "datardo_shared::js::serialize_opt_js_number"
    )]
    pub total: Option<f64>,
    /// The calls of the whole scan, which say how much was scanned.
    pub calls: usize,
    /// The calls and the keys found of the run in progress.
    pub run: ScanRun,
    /// How the run ended; none while it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<ScanEnded>,
}

/// The table holds at most this many keys (Datardo's choice): **Scan more** is disabled there.
pub const MOST_KEYS: usize = 100_000;

/// Where a scan is, as the arguments of its next call carry it (D84): what the window never needs again.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanCarried {
    /// The names found so far, in hexadecimal: a name a later reply gives again is left out.
    #[serde(default)]
    pub seen: Vec<String>,
    /// The calls of the whole scan.
    #[serde(default)]
    pub calls: usize,
    /// The calls and the keys found of the run in progress.
    #[serde(default)]
    pub run: ScanRun,
    /// What `DBSIZE` answered when the scan started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    /// The page whose types the next call reads, when no type is asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<ScanPage>,
    /// The first call of a run that **Scan more** started: the counters of the run start again.
    #[serde(default)]
    pub resume: bool,
}

fn carried_of(args: &Json) -> ScanCarried {
    serde_json::from_value(args.clone()).unwrap_or_default()
}

/// What a step of the scan sends to the window: the rows new since the step before, where the scan is, how the run
/// ended, and which run of the tab it is (`tabRun`, as the page gave it).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanDelta {
    /// The rows found by this step, after those before; the key typed comes first.
    pub rows: Vec<ScanRow>,
    /// The cursor.
    pub cursor: String,
    /// What `DBSIZE` answered when the scan started.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "datardo_shared::js::serialize_opt_js_number"
    )]
    pub total: Option<f64>,
    /// The calls of the whole scan, which say how much was scanned.
    pub calls: usize,
    /// The calls and the keys found of the run in progress.
    pub run: ScanRun,
    /// How the run ended; none while it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<ScanEnded>,
    /// Which run of the tab this is, as the page started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_run: Option<Json>,
}

/// Feature: key.scan — one call of the scan: the `SCAN` (with `DBSIZE` and the key typed on cursor 0), or the `TYPE` of
/// each key the `SCAN` before found, when no type is asked.
///
/// # Errors
/// Never.
pub fn continuing_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    match carried_of(args).page {
        Some(page) => {
            let asked = scan_args(args);
            types_request(context, &types_args(&asked.connection, asked.database, &page.keys))
        }
        None => request(context, args),
    }
}

/// Feature: key.scan — what one call read: the page of a `SCAN` ([`parse`]), or `{ types }`, the type of each key of
/// the page the arguments carry.
///
/// # Errors
/// As [`parse`].
pub fn continuing_parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    if carried_of(args).page.is_some() {
        return Ok(json!({ "types": parse_types(replies) }));
    }
    parse(replies, args)
}

/// The rows a page adds: names found before are left out, the key typed comes first, a key of type `none` is gone.
fn fresh_rows(seen: &mut HashSet<String>, page: &ScanPage, types: &[KeyType], room: usize) -> Vec<ScanRow> {
    let mut fresh: Vec<ScanRow> = Vec::new();
    let mut add = |row: ScanRow| {
        if fresh.len() < room && seen.insert(hex_of(row.name.as_slice())) {
            fresh.push(row);
        }
    };
    if let Some(exact) = &page.exact {
        add(ScanRow { name: exact.name.clone(), type_: Some(exact.type_.clone()), gone: None });
    }
    for (index, name) in page.keys.iter().enumerate() {
        let row = match types.get(index) {
            None => ScanRow { name: name.clone(), type_: None, gone: None },
            Some(type_) if type_ == "none" => ScanRow { name: name.clone(), type_: None, gone: Some(true) },
            Some(type_) => ScanRow { name: name.clone(), type_: Some(type_.clone()), gone: None },
        };
        add(row);
    }
    fresh
}

/// The arguments of the next call: those given, with the cursor and what the scan carries.
fn next_args(args: &Json, cursor: &str, carried: &ScanCarried) -> Json {
    let mut next = args.as_object().cloned().unwrap_or_default();
    for name in ["plain", "page", "resume"] {
        next.remove(name);
    }
    next.insert("cursor".to_owned(), Json::String(cursor.to_owned()));
    if let Json::Object(carried) = to_json(carried) {
        next.extend(carried);
    }
    Json::Object(next)
}

/// Feature: key.scan — what a call sends and what follows it. A page whose keys need their types sends nothing and
/// reads them next; then the rows new since the page before go to the window, and the scan goes on until its cursor
/// comes back 0 (the end) or its run found 500 keys, made 200 calls or filled the table (a pause **Scan more** goes on
/// from).
#[must_use]
pub fn next(result: &Json, args: &Json) -> ReadStep {
    let asked = scan_args(args);
    let carried = carried_of(args);
    let (page, types) = match &carried.page {
        Some(page) => {
            let types: Vec<KeyType> =
                result.get("types").and_then(|types| serde_json::from_value(types.clone()).ok()).unwrap_or_default();
            (page.clone(), types)
        }
        None => {
            let Ok(page) = serde_json::from_value::<ScanPage>(result.clone()) else {
                return ReadStep { delta: Json::Null, next: ReadNext::End };
            };
            match asked.type_ {
                TypeFilter::All if !page.keys.is_empty() => {
                    let waiting = ScanCarried { page: Some(page), ..carried };
                    let next = next_args(args, &asked.cursor, &waiting);
                    return ReadStep { delta: Json::Null, next: ReadNext::Continue(next) };
                }
                TypeFilter::All => (page, vec![]),
                TypeFilter::Of(known) => {
                    let types = vec![known.as_str().to_owned(); page.keys.len()];
                    (page, types)
                }
            }
        }
    };
    let mut seen: HashSet<String> = carried.seen.iter().cloned().collect();
    let room = MOST_KEYS.saturating_sub(seen.len());
    let rows = fresh_rows(&mut seen, &page, &types, room);
    let before = if carried.resume { ScanRun::default() } else { carried.run };
    let run = ScanRun { calls: before.calls + 1, found: before.found + rows.len() };
    let ended = if page.cursor == "0" {
        Some(ScanEnded::Complete)
    } else if run.found >= RUN_FINDS || run.calls >= RUN_CALLS || seen.len() >= MOST_KEYS {
        Some(ScanEnded::Stopped)
    } else {
        None
    };
    let mut carried = ScanCarried {
        seen: carried.seen,
        calls: carried.calls + 1,
        run,
        total: page.total.or(carried.total),
        page: None,
        resume: false,
    };
    carried.seen.extend(rows.iter().map(|row| hex_of(row.name.as_slice())));
    let delta = ScanDelta {
        rows,
        cursor: page.cursor.clone(),
        total: carried.total,
        calls: carried.calls,
        run,
        ended,
        tab_run: args.get("tabRun").cloned(),
    };
    let next = match ended {
        Some(ScanEnded::Complete) => ReadNext::End,
        Some(ScanEnded::Stopped) => ReadNext::Pause(next_args(args, &page.cursor, &carried)),
        None => ReadNext::Continue(next_args(args, &page.cursor, &carried)),
    };
    ReadStep { delta: to_json(&delta), next }
}

/// `key.scan`: the scan of a keys tab, call after call in the core (D84).
pub const SCAN_READ: ContinuingRead = ContinuingRead {
    read: ReadFeature { id: "key.scan", request: continuing_request, parse: continuing_parse, after: None },
    next,
};

/// The keys scanned, about: the calls made times 500, never more than `DBSIZE`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn scanned_about(state: &ScanState) -> f64 {
    let scanned = (state.calls * SCAN_COUNT) as f64;
    state.total.map_or(scanned, |total| scanned.min(total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, from_json};
    use crate::key::testing::{
        cache, connected, key_context, key_context_in, name, on_database, recorded_replies, sent,
    };
    use datardo_shared::js::text_decode;

    fn context() -> Context {
        key_context("key.scan", on_database(0))
    }

    fn args(more: &Json) -> Json {
        let mut args = json!({ "connection": "c-cache", "database": 0, "type": "all", "cursor": "0" });
        if let (Some(fields), Some(more)) = (args.as_object_mut(), more.as_object()) {
            for (key, value) in more {
                fields.insert(key.clone(), value.clone());
            }
        }
        args
    }

    fn redis(replies: Vec<RedisReply>) -> Vec<Reply> {
        replies.into_iter().map(Reply::Redis).collect()
    }

    fn page(cursor: &str, keys: &[String], total: Option<f64>) -> ScanPage {
        ScanPage { cursor: cursor.to_owned(), keys: keys.iter().map(|key| name(key)).collect(), total, exact: None }
    }

    fn many(from: usize, count: usize) -> Vec<String> {
        (0..count).map(|index| format!("orders:{}", from + index)).collect()
    }

    fn texts(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    fn row_names(rows: &[ScanRow]) -> Vec<String> {
        rows.iter().map(|row| text_decode(row.name.as_slice())).collect()
    }

    /// One step of the scan from `args`: the page, then the types of its keys when no type is asked and it has keys.
    fn step(args: &Json, page: &ScanPage, types: &[&str]) -> (ScanDelta, ReadNext) {
        let mut step = next(&to_json(page), args);
        if step.delta.is_null() {
            let ReadNext::Continue(typed) = &step.next else { panic!("no types read") };
            step = next(&json!({ "types": types }), typed);
        }
        (from_json(step.delta), step.next)
    }

    fn args_of(next: &ReadNext) -> Json {
        match next {
            ReadNext::Continue(args) | ReadNext::Pause(args) => args.clone(),
            ReadNext::End => panic!("ended"),
        }
    }

    /// The arguments of a resume, as the runner makes them from those kept.
    fn resumed(kept: &Json) -> Json {
        let mut more = kept.clone();
        more["resume"] = json!(true);
        more
    }

    /// Every Rust file under a folder, with its path.
    fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }

    mod key_scan {
        use super::*;

        #[test]
        fn sends_scan_0_match_orders_count_500_and_dbsize_first_and_the_next_call_uses_the_cursor_the_reply_gave() {
            assert_eq!(
                sent(&request(&context(), &args(&json!({ "pattern": "orders:*" }))).unwrap()),
                ["SCAN 0 MATCH orders:* COUNT 500", "DBSIZE"]
            );
            let first = parse_page(&redis(recorded_replies("scan-all")), &args(&json!({ "pattern": "*" }))).unwrap();
            assert_eq!(first.total, Some(10.0));
            assert_eq!(
                sent(&request(&context(), &args(&json!({ "pattern": "orders:*", "cursor": "1792" }))).unwrap()),
                ["SCAN 1792 MATCH orders:* COUNT 500"]
            );
        }

        #[test]
        fn sends_scan_0_match_orders_type_hash_count_500_with_hash_and_no_type_of_a_key() {
            assert_eq!(
                sent(&request(&context(), &args(&json!({ "pattern": "orders:*", "type": "hash" }))).unwrap()),
                ["SCAN 0 MATCH orders:* TYPE hash COUNT 500", "DBSIZE"]
            );
        }

        #[test]
        fn sends_scan_0_count_500_with_an_empty_pattern_field() {
            assert_eq!(
                sent(&request(&context(), &args(&json!({ "pattern": "*" }))).unwrap()),
                ["SCAN 0 COUNT 500", "DBSIZE"]
            );
        }

        // The sources of the features are read here, as the TypeScript test reads `src/features`; the part of the
        // test that reads the main process's scans waits for `core/app`.
        #[test]
        fn is_never_keys_no_feature_of_datardo_sends_it() {
            let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
            let mut found = Vec::new();
            sources(&folder, &mut found);
            // The console sends what the user types, and names KEYS only to classify it (console.classify).
            let console = folder.join("console");
            let needle = ["\"", "KE", "YS", "\""].concat();
            let sending: Vec<_> = found
                .iter()
                .filter(|file| !file.starts_with(&console))
                .filter(|file| {
                    // What the module sends, not its tests, which the TypeScript keeps apart in `test/`.
                    let source = std::fs::read_to_string(file).unwrap_or_default();
                    source.split("#[cfg(test)]").next().unwrap_or("").contains(&needle)
                })
                .collect();
            assert!(sending.is_empty(), "{sending:?}");
        }

        #[test]
        fn stops_a_run_at_the_first_reply_that_brings_the_keys_found_to_500_or_more_and_scan_more_goes_on_from_its_cursor()
         {
            let (one, after_one) =
                step(&args(&json!({ "pattern": "*" })), &page("40", &many(0, 300), Some(1_204_331.0)), &[]);
            assert_eq!(one.ended, None);
            assert!(matches!(after_one, ReadNext::Continue(_)));
            let (two, after_two) = step(&args_of(&after_one), &page("80", &many(300, 300), None), &[]);
            assert_eq!(two.ended, Some(ScanEnded::Stopped));
            assert_eq!(two.rows.len(), 300);
            let ReadNext::Pause(kept) = after_two else { panic!("not paused") };
            let more = resumed(&kept);
            assert_eq!(sent(&continuing_request(&context(), &more).unwrap()), ["SCAN 80 COUNT 500"]);
            let (three, _) = step(&more, &page("120", &many(600, 1), None), &[]);
            assert_eq!(three.run, ScanRun { calls: 1, found: 1 });
            assert_eq!(three.calls, 3);
        }

        #[test]
        fn stops_after_200_calls_that_find_nothing_among_1_204_331_keys_about_100_000_scanned() {
            let (mut last, mut after) =
                step(&args(&json!({ "pattern": "*" })), &page("1", &[], Some(1_204_331.0)), &[]);
            let mut call = 2;
            while let ReadNext::Continue(next) = &after {
                (last, after) = step(next, &page(&call.to_string(), &[], None), &[]);
                call += 1;
            }
            assert_eq!(last.calls, 200);
            assert_eq!(last.ended, Some(ScanEnded::Stopped));
            assert_eq!(last.calls * SCAN_COUNT, 100_000);
            assert_eq!(last.total, Some(1_204_331.0));
        }

        #[test]
        fn lists_a_key_returned_by_two_replies_as_one_row() {
            let (one, after) = step(&args(&json!({ "pattern": "*" })), &page("5", &texts(&["a", "b"]), None), &[]);
            let (two, end) = step(&args_of(&after), &page("0", &texts(&["b", "c"]), None), &[]);
            assert_eq!(row_names(&one.rows), ["a", "b"]);
            assert_eq!(row_names(&two.rows), ["c"]);
            assert_eq!(two.ended, Some(ScanEnded::Complete));
            assert_eq!(end, ReadNext::End);
        }

        #[test]
        fn shows_the_hash_typed_user_7_first_read_with_type_user_7() {
            let typed = args(&json!({ "pattern": "*user:7*", "plain": "user:7" }));
            assert_eq!(
                sent(&request(&context(), &typed).unwrap()),
                ["SCAN 0 MATCH *user:7* COUNT 500", "DBSIZE", "TYPE user:7"]
            );
            let first = parse_page(&redis(recorded_replies("scan-plain")), &typed).unwrap();
            assert_eq!(first.exact, Some(ExactKey { name: name("user:7"), type_: "hash".to_owned() }));
            let with_others = ScanPage { keys: vec![name("a:user:7:b"), name("user:7")], ..first };
            let types = next(&to_json(&with_others), &typed);
            assert_eq!(types.delta, Json::Null);
            assert_eq!(
                sent(&continuing_request(&context(), &args_of(&types.next)).unwrap()),
                ["TYPE a:user:7:b", "TYPE user:7"]
            );
            let (delta, _) = step(&typed, &with_others, &["string", "hash"]);
            assert_eq!(row_names(&delta.rows), ["user:7", "a:user:7:b"]);
            assert_eq!(delta.rows[0].type_.as_deref(), Some("hash"));
            assert_eq!(delta.rows[1].type_.as_deref(), Some("string"));
        }

        #[test]
        fn leaves_out_the_key_typed_when_it_is_not_of_the_type_asked() {
            let typed = args(&json!({ "pattern": "*user:7*", "plain": "user:7", "type": "string" }));
            assert_eq!(parse_page(&redis(recorded_replies("scan-plain")), &typed).unwrap().exact, None);
        }

        #[test]
        fn keeps_the_rows_found_when_cancelled_and_scan_more_goes_on_from_the_cursor() {
            // Cancelled during the next call, the runner keeps that call's arguments: a resume sends it again.
            let (found, after) =
                step(&args(&json!({ "pattern": "*" })), &page("77", &texts(&["a", "b"]), Some(10_000.0)), &[]);
            assert_eq!(found.rows.len(), 2);
            let more = resumed(&args_of(&after));
            assert_eq!(sent(&continuing_request(&context(), &more).unwrap()), ["SCAN 77 COUNT 500"]);
            let (again, _) = step(&more, &page("0", &texts(&["a", "c"]), None), &[]);
            assert_eq!(row_names(&again.rows), ["c"]);
        }

        #[test]
        fn keeps_as_the_total_what_dbsize_answered_when_the_scan_started() {
            let (_, after) =
                step(&args(&json!({ "pattern": "*" })), &page("9", &texts(&["a"]), Some(1_204_331.0)), &[]);
            let (second, _) = step(&args_of(&after), &page("12", &texts(&["b"]), None), &[]);
            assert_eq!(second.total, Some(1_204_331.0));
        }

        #[test]
        fn reads_the_recorded_reply_of_a_scan_of_db15_the_cursor_ten_names_one_not_text_and_dbsize() {
            let read = parse_page(&redis(recorded_replies("scan-all")), &args(&json!({ "pattern": "*" }))).unwrap();
            assert_eq!(read.cursor, "0");
            assert_eq!(read.keys.len(), 10);
            assert!(read.keys.contains(&Bytes(vec![0x75, 0x73, 0x65, 0x72, 0x3a, 0xff])));
            let hashes = parse_page(
                &redis(recorded_replies("scan-hash")),
                &args(&json!({ "pattern": "user:*", "type": "hash" })),
            )
            .unwrap();
            assert_eq!(hashes.keys, [name("user:7")]);
        }

        #[test]
        fn reads_the_types_of_the_keys_a_reply_returned_in_one_pipeline_none_for_a_key_gone() {
            let types_of = types_args(&cache().saved.id, 0, &[name("user:7"), name("board"), name("nothing:here")]);
            assert_eq!(
                sent(&types_request(&context(), &types_of).unwrap()),
                ["TYPE user:7", "TYPE board", "TYPE nothing:here"]
            );
            let types = parse_types(&redis(recorded_replies("scan-types")));
            assert_eq!(types, ["hash", "zset", "none"]);
            let types: Vec<&str> = types.iter().map(String::as_str).collect();
            let (delta, _) = step(
                &args(&json!({ "pattern": "*" })),
                &page("0", &texts(&["user:7", "board", "nothing:here"]), None),
                &types,
            );
            assert_eq!(
                delta.rows.iter().map(|row| row.type_.clone().unwrap_or_else(|| "gone".to_owned())).collect::<Vec<_>>(),
                ["hash", "zset", "gone"]
            );
        }

        #[test]
        fn refuses_a_type_filter_on_a_server_that_cannot_filter_keys_by_type() {
            let old = key_context_in("key.scan", on_database(0), connected(&cache(), "5.0.7", vec![]));
            let ReadStart::Outcome(refused) = request(&old, &args(&json!({ "pattern": "*", "type": "hash" }))).unwrap()
            else {
                panic!("not refused");
            };
            assert_json(
                &refused,
                &json!({
                    "kind": "refuse",
                    "code": "key.scan/unsupported",
                    "message": "This server cannot filter keys by type.",
                }),
            );
            assert_eq!(
                sent(&request(&old, &args(&json!({ "pattern": "*" }))).unwrap()),
                ["SCAN 0 COUNT 500", "DBSIZE"]
            );
        }
    }

    #[test]
    fn a_page_crosses_the_bridge_with_its_names_as_bytes() {
        let one = ScanPage { cursor: "0".to_owned(), keys: vec![name("a")], total: Some(3.0), exact: None };
        assert_json(&one, &json!({ "cursor": "0", "keys": [name("a")], "total": 3 }));
        let (delta, _) =
            step(&args(&json!({ "pattern": "*", "type": "hash", "tabRun": 3 })), &page("0", &texts(&["a"]), None), &[]);
        assert_json(
            &delta,
            &json!({
                "rows": [{ "name": name("a"), "type": "hash" }],
                "cursor": "0",
                "calls": 1,
                "run": { "calls": 1, "found": 1 },
                "ended": "complete",
                "tabRun": 3,
            }),
        );
        let read: ScanArgs = from_json(args(&json!({ "pattern": "*" })));
        assert_eq!(read, scan_args(&args(&json!({ "pattern": "*" }))));
    }
}
