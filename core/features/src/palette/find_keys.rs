//! Ported from `src/features/palette/find-keys.ts`
//! Feature: palette.find-keys
//!
//! Looks for keys of the current Redis connection by a part of their name, with a scan that is stopped early so that it
//! never weighs on the server: `SCAN <cursor> MATCH *<text>* COUNT 1000`, never `KEYS`, until the cursor comes back
//! `0`, 20 keys were found or 5 calls were made. Each call is one read; the window makes the next one with the cursor
//! the last gave, and abandons the scan when the text changes.

use super::sources::read_text;
use super::types::SourceName;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, RedisRequest, redis_command};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_number_text, math_round, string_of, text_decode, utf16_length};
use datardo_shared::json::{Bytes, Json, json_bytes, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use serde::{Deserialize, Serialize};

/// What each `SCAN` asks the server to look at (Datardo's choice).
pub const SCAN_COUNT: u32 = 1000;

/// How many `SCAN` calls one text makes at most (Datardo's choice).
pub const MOST_CALLS: u32 = 5;

/// How many keys are listed at most (Datardo's choice).
pub const MOST_KEYS: usize = 20;

/// How long after the last character typed the scan starts, in ms (Datardo's choice).
pub const SCAN_DELAY_MS: u64 = 200;

/// How long each call may take, in ms (R9.2).
pub const TIME_LIMIT_MS: u64 = 5000;

/// What the scan looks for: the pattern sent, and the other terms checked on the names that come back.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeysWanted {
    /// The pattern sent with `MATCH`.
    pub pattern: String,
    /// The other terms, checked on the names that come back.
    pub others: Vec<String>,
    /// The text looked for, as the messages quote it.
    pub typed: String,
}

/// A character that means something to `MATCH`, written with a `\` before it so that it means itself.
fn escaped(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '*' | '?' | '[' | ']' | '\\') {
            written.push('\\');
        }
        written.push(character);
    }
    written
}

/// The pattern for the text typed, or `None` when no scan is made: at least 2 characters, or 1 after `:`. After `:`, a
/// text that holds `*`, `?` or `[` is the pattern as typed.
#[must_use]
pub fn wanted_keys(typed: &str) -> Option<KeysWanted> {
    let (prefix, terms) = read_text(typed);
    if prefix.is_some_and(|prefix| prefix != SourceName::Keys) {
        return None;
    }
    let after_keys = prefix == Some(SourceName::Keys);
    let looked = terms.join(" ");
    let (first, others) = terms.split_first()?;
    if utf16_length(&looked) < if after_keys { 1 } else { 2 } {
        return None;
    }
    if after_keys && looked.contains(['*', '?', '[']) {
        return Some(KeysWanted { pattern: looked.clone(), others: Vec::new(), typed: looked });
    }
    Some(KeysWanted { pattern: format!("*{}*", escaped(first)), others: others.to_vec(), typed: looked })
}

/// Where the scan runs: the current connection when it is a connected Redis connection, in the database of its tab.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeysPlace {
    /// The connection.
    pub connection: ConnectionId,
    /// Its name.
    pub name: String,
    /// The database.
    pub database: u32,
}

/// The current connection when it is a connected Redis connection, and the database: the active tab's when it is a
/// keys tab or a key tab of that connection, otherwise `db0`.
#[must_use]
pub fn keys_place(state: &AppState) -> Option<KeysPlace> {
    let current = state.nav.current.as_ref()?;
    let saved = &saved_connection(&state.connections, current)?.saved;
    if saved.engine != EngineName::Redis
        || connection_state(&state.connections, &saved.id) != ConnectionStateName::Connected
    {
        return None;
    }
    let database = match active_tab_of(&state.tabs).map(|tab| &tab.shows) {
        Some(TabShows::Keys { connection, database, .. } | TabShows::Key { connection, database, .. })
            if connection == &saved.id =>
        {
            *database
        }
        _ => 0,
    };
    Some(KeysPlace { connection: saved.id.clone(), name: saved.name.clone(), database })
}

/// What one call is started with.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ScanArgs {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: u32,
    /// The pattern.
    pub pattern: String,
    /// The cursor the last reply gave; `0` for the first call.
    pub cursor: String,
}

fn read_args(args: &Json) -> ScanArgs {
    let object = args.as_object();
    let field = |name: &str| object.and_then(|object| object.get(name));
    let text = |name: &str, otherwise: &str| field(name).and_then(Json::as_str).unwrap_or(otherwise).to_owned();
    // A number of a database beyond the numbers of Redis is sent as the largest one.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let database = field("database").and_then(Json::as_f64).map_or(0, |database| database as u32);
    ScanArgs {
        connection: text("connection", ""),
        database,
        pattern: text("pattern", "*"),
        cursor: text("cursor", "0"),
    }
}

/// `SCAN <cursor> MATCH <pattern> COUNT 1000`, in the database of the scan.
#[must_use]
pub fn scan_request(asked: &ScanArgs) -> RedisRequest {
    let count = SCAN_COUNT.to_string();
    RedisRequest {
        time_limit_ms: Some(TIME_LIMIT_MS),
        ..redis_command(asked.database, &["SCAN", &asked.cursor, "MATCH", &asked.pattern, "COUNT", &count])
    }
}

/// `SCAN <cursor> MATCH <pattern> COUNT 1000`, in the database of the scan.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    let asked = read_args(args);
    ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(asked.connection.as_str()),
            request: EngineRequest::Redis(scan_request(&asked)),
        }],
        failed_requests: None,
    }
}

/// What one call gives: the next cursor, and the names found, as bytes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ScanPage {
    /// The next cursor.
    pub cursor: String,
    /// The names found.
    pub keys: Vec<Bytes>,
}

/// The cursor and the names of a `SCAN` reply.
///
/// # Errors
///
/// When the reply is not a list: *SCAN did not give a cursor and a list of keys.*
pub fn parse(replies: &[Reply]) -> Decided<ScanPage> {
    let Some(Json::Array(items)) = replies.first().map(Reply::to_json) else {
        return Err(Failure::new("SCAN did not give a cursor and a list of keys."));
    };
    let cursor = items.first();
    let keys = items
        .get(1)
        .and_then(Json::as_array)
        .map(|keys| keys.iter().filter_map(json_bytes).map(Bytes).collect())
        .unwrap_or_default();
    let cursor = match cursor.and_then(json_bytes) {
        Some(bytes) => text_decode(&bytes),
        None => string_of(cursor),
    };
    Ok(ScanPage { cursor, keys })
}

/// How a scan ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanEnded {
    /// The cursor came back `0`.
    Whole,
    /// 20 keys or 5 calls.
    Stopped,
}

/// A scan in progress for one text.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ScanProgress {
    /// The calls made.
    pub calls: u32,
    /// The cursor the last call gave.
    pub cursor: String,
    /// The names found.
    pub keys: Vec<Bytes>,
    /// `whole`: the cursor came back `0`; `stopped`: 20 keys or 5 calls; absent while the scan goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<ScanEnded>,
}

/// No call made yet.
#[must_use]
pub fn scan_start() -> ScanProgress {
    ScanProgress { calls: 0, cursor: "0".to_owned(), keys: Vec::new(), ended: None }
}

/// A name as text: UTF-8 when it is, otherwise each byte that is not printable as `\xNN`.
#[must_use]
pub fn key_text(name: &[u8]) -> String {
    // `new TextDecoder('utf-8', { fatal: true })`: strict UTF-8, its byte order mark left out.
    if let Ok(text) = std::str::from_utf8(name.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(name)) {
        return text.to_owned();
    }
    // Not UTF-8: written byte by byte, as value.format writes bytes that are not text.
    name.iter()
        .map(|&byte| {
            if (0x20..0x7f).contains(&byte) && byte != 0x5c {
                char::from(byte).to_string()
            } else {
                format!("\\x{byte:02x}")
            }
        })
        .collect()
}

/// The scan after one more page: the names that hold every other term (with regard to case) are added.
#[must_use]
pub fn after_page(progress: &ScanProgress, page: &ScanPage, wanted: &KeysWanted) -> ScanProgress {
    let fitting = page.keys.iter().filter(|name| {
        let text = key_text(name.as_slice());
        wanted.others.iter().all(|term| text.contains(term.as_str()))
    });
    let keys: Vec<Bytes> = progress.keys.iter().chain(fitting).take(MOST_KEYS).cloned().collect();
    let calls = progress.calls + 1;
    let ended = if page.cursor == "0" {
        Some(ScanEnded::Whole)
    } else if keys.len() >= MOST_KEYS || calls >= MOST_CALLS {
        Some(ScanEnded::Stopped)
    } else {
        None
    };
    ScanProgress { calls, cursor: page.cursor.clone(), keys, ended }
}

/// Whether a character is one of `\w`: a letter or a digit of ASCII, or `_`.
fn is_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

/// A whole number with a comma every three digits: `5,000`.
#[must_use]
pub fn count_text(count: f64) -> String {
    let text: Vec<char> = js_number_text(math_round(count)).chars().collect();
    let mut written = String::with_capacity(text.len() + text.len() / 3);
    for (at, character) in text.iter().enumerate() {
        // `/\B(?=(\d{3})+(?!\d))/`: inside a word, before a run of digits whose length is a multiple of three.
        let inside = at > 0 && is_word(text[at - 1]) == is_word(*character);
        let run = text[at..].iter().take_while(|each| each.is_ascii_digit()).count();
        if inside && run > 0 && run % 3 == 0 {
            written.push(',');
        }
        written.push(*character);
    }
    written
}

/// How many keys a stopped scan looked at, about: `5,000` after 5 calls.
#[must_use]
pub fn looked_at(progress: &ScanProgress) -> String {
    count_text(f64::from(progress.calls) * f64::from(SCAN_COUNT))
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

fn parse_replies(replies: &[Reply], _args: &Json) -> Decided<Json> {
    parse(replies).map(|page| to_json(&page))
}

/// `palette.find-keys`: one call of the scan, by [`request`] and [`parse`], as the area's index registers it.
pub const FIND_KEYS: ReadFeature =
    ReadFeature { id: "palette.find-keys", request: start, parse: parse_replies, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::open::{GoToInput, KeysPart, KeysScan, view};
    use crate::palette::testing::{
        PaletteHarness, assert_same_text, assert_written, cache_local, keys, knowledge_of, local, typescript,
    };
    use datardo_shared::engine_request::RedisReply;
    use datardo_shared::js::base64_decode;
    use serde_json::json;

    fn context() -> Context {
        PaletteHarness::new().tabs.context("palette.find-keys")
    }

    /// The `SCAN` reply recorded from Redis 7.4, as the engine gives it: the cursor and the names, as bytes.
    fn recorded_scan() -> Vec<Reply> {
        let recorded: Json =
            serde_json::from_str(include_str!("../../../../test/fixtures/replies/redis-7.4-scan.json")).unwrap();
        let bytes = |text: &Json| RedisReply::Bytes(Bytes(base64_decode(text.as_str().unwrap()).unwrap()));
        let names = recorded["keys"].as_array().unwrap().iter().map(bytes).collect();
        vec![Reply::Redis(RedisReply::Array(vec![bytes(&recorded["cursor"]), RedisReply::Array(names)]))]
    }

    #[track_caller]
    fn wanted(typed: &str) -> KeysWanted {
        wanted_keys(typed).unwrap_or_else(|| panic!("{typed} is not scanned."))
    }

    /// The command a scan of the text sends first.
    fn first_call(typed: &str) -> Vec<String> {
        let read = request(
            &context(),
            &json!({ "connection": "cache-local", "database": 0, "pattern": wanted(typed).pattern, "cursor": "0" }),
        );
        let ReadRequest::Engine { requests, .. } = read else { panic!("A scan asks the engine.") };
        match &requests[0].request {
            EngineRequest::Redis(request) => request.command.iter().map(|word| text_decode(word.as_slice())).collect(),
            EngineRequest::Mongodb(_) => Vec::new(),
        }
    }

    /// A scan of pages that find nothing, the cursor never back to 0.
    fn empty_scan(typed: &str, pages: u32, ends: bool) -> ScanProgress {
        let mut progress = scan_start();
        let mut call = 1;
        while call <= pages && progress.ended.is_none() {
            let cursor = if ends && call == pages { "0".to_owned() } else { (call * 1000).to_string() };
            progress = after_page(&progress, &ScanPage { cursor, keys: Vec::new() }, &wanted(typed));
            call += 1;
        }
        progress
    }

    fn keys_of(typed: &str, progress: ScanProgress) -> Option<KeysPart> {
        let h = PaletteHarness::new();
        let state = &h.tabs.state;
        let scan = KeysScan {
            place: KeysPlace { connection: cache_local().saved.id, name: "Cache local".to_owned(), database: 0 },
            wanted: wanted(typed),
            progress,
            error: None,
        };
        view(GoToInput { state, knowledge: &knowledge_of(state, &[]), typed, keys: Some(&scan) }).keys
    }

    fn texts(names: &[&str]) -> Vec<Bytes> {
        names.iter().map(|name| Bytes::from_text(name)).collect()
    }

    mod palette_find_keys {
        use super::*;

        #[test]
        fn typing_sess_sends_scan_0_match_sess_count_1000_and_no_keys() {
            assert_eq!(first_call("sess"), ["SCAN", "0", "MATCH", "*sess*", "COUNT", "1000"]);
        }

        #[test]
        fn typing_s_alone_sends_nothing_typing_s_sends_scan_0_match_s_count_1000() {
            assert_eq!(wanted_keys("s"), None);
            assert_eq!(first_call(":s"), ["SCAN", "0", "MATCH", "*s*", "COUNT", "1000"]);
        }

        #[test]
        fn typing_orders_4_sends_match_orders_4() {
            assert_eq!(first_call(":orders:4*"), ["SCAN", "0", "MATCH", "orders:4*", "COUNT", "1000"]);
        }

        #[test]
        fn typing_a_b_without_the_prefix_sends_match_a_b() {
            assert_eq!(first_call("a*b"), ["SCAN", "0", "MATCH", "*a\\*b*", "COUNT", "1000"]);
        }

        #[test]
        fn reads_the_cursor_and_the_names_of_the_reply_recorded_from_redis_7_4_a_name_that_is_not_text_included() {
            let page = parse(&recorded_scan()).unwrap();
            assert_eq!(page.cursor, "0");
            // Each byte as a character, as `Buffer.toString('latin1')` reads it.
            let mut names: Vec<String> =
                page.keys.iter().map(|key| key.as_slice().iter().map(|&byte| char::from(byte)).collect()).collect();
            names.sort_by(|one, other| datardo_shared::js::utf16_cmp(one, other));
            assert_eq!(names, ["orders:41", "orders:42", "ord\u{ff}"]);
        }

        #[test]
        fn on_a_database_where_nothing_matches_exactly_5_calls_are_sent_and_go_to_says_how_many_keys_it_looked_at() {
            let progress = empty_scan("sess", 10, false);
            assert_eq!((progress.calls, progress.ended), (5, Some(ScanEnded::Stopped)));
            let shown = keys_of("sess", progress).unwrap();
            assert_eq!(shown.status.as_deref(), Some("Looked at about 5,000 keys of db0."));
            assert_eq!(shown.scan_all.map(|scan_all| scan_all.label).as_deref(), Some("Scan all in Keys"));
        }

        #[test]
        fn on_a_database_of_300_keys_of_which_none_matches_go_to_says_that_no_key_holds_the_text() {
            let progress = empty_scan("sess", 1, true);
            let status = keys_of("sess", progress).and_then(|keys| keys.status);
            assert_eq!(status.as_deref(), Some("No key of db0 holds \"sess\"."));
        }

        #[test]
        fn no_more_than_20_keys_are_listed_whatever_the_scan_finds() {
            let names: Vec<Bytes> = (0..50).map(|index| Bytes::from_text(&format!("session:{index}"))).collect();
            let progress =
                after_page(&scan_start(), &ScanPage { cursor: "99".to_owned(), keys: names }, &wanted("sess"));
            assert_eq!(progress.ended, Some(ScanEnded::Stopped));
            assert_eq!(progress.keys.len(), 20);
        }

        #[test]
        fn the_other_words_typed_are_checked_on_the_names_that_come_back() {
            let names = texts(&["session:a1", "session:b2"]);
            let progress =
                after_page(&scan_start(), &ScanPage { cursor: "0".to_owned(), keys: names }, &wanted("sess b2"));
            assert_eq!(progress.keys, texts(&["session:b2"]));
        }

        #[test]
        fn with_a_mongodb_connection_current_no_key_of_any_redis_connection_is_looked_for() {
            let mut h = PaletteHarness::new();
            h.connect(&local().saved.id);
            h.connect(&cache_local().saved.id);
            h.make_current(&local().saved.id);
            assert_eq!(keys_place(&h.tabs.state), None);
        }

        #[test]
        fn with_the_active_tab_on_the_keys_of_db3_the_scan_runs_in_db3_and_the_heading_names_it() {
            let mut h = PaletteHarness::new();
            h.connect(&cache_local().saved.id);
            h.open(&keys(3, None));
            let place = KeysPlace {
                connection: ConnectionId::from("cache-local"),
                name: "Cache local".to_owned(),
                database: 3,
            };
            assert_eq!(keys_place(&h.tabs.state), Some(place.clone()));
            let state = &h.tabs.state;
            let scan = KeysScan { place, wanted: wanted("sess"), progress: scan_start(), error: None };
            let shown =
                view(GoToInput { state, knowledge: &knowledge_of(state, &[]), typed: "sess", keys: Some(&scan) });
            assert_eq!(shown.keys.map(|keys| keys.heading).as_deref(), Some("Keys of Cache local · db3"));
        }

        /// Datardo's own check: the scan, the patterns and the counts are what the TypeScript gives
        /// (`scripts/fixtures/palette.ts`).
        #[test]
        fn scans_as_the_typescript_does() {
            let asked = json!({ "connection": "cache-local", "database": 3, "pattern": "*sess*", "cursor": "17" });
            assert_written(&request(&context(), &asked), "scanRequest");
            let Json::Array(cases) = typescript("wanted") else { panic!("wanted") };
            for case in cases {
                let typed = case[0].as_str().unwrap();
                assert_same_text(&to_json(&wanted_keys(typed)), &case[1], typed);
            }
            let Json::Array(cases) = typescript("countText") else { panic!("countText") };
            for case in cases {
                assert_eq!(json!(count_text(case[0].as_f64().unwrap())), case[1], "{}", case[0]);
            }
            let read = (FIND_KEYS.parse)(&recorded_scan(), &Json::Null).unwrap();
            assert_eq!(read["cursor"], json!("0"));
            assert!((FIND_KEYS.parse)(&[Reply::Redis(RedisReply::Null)], &Json::Null).is_err());
        }
    }
}
