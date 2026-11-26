//! Ported from `src/features/key/export.ts`
//! Feature: key.export
//!
//! Writes keys to a file of Redis commands that creates them again (D37). The plan is one file step whose writer,
//! `key.export`, reads each key a page at a time with the commands this module builds ([`head_commands`],
//! [`next_value_command`], [`after_value_reply`]) and writes the lines of `key.export-text`, beside the file as
//! `.part`, renamed when complete.

use super::delete_by_pattern::{count_of, first_reply};
use super::export_text::{BytePair, ExportedValue, STRING_PART, StreamEntry, score_text};
use super::text;
use super::types::{
    KeyName, KeyType, KeysPlace, TypeFilter, args_of, database_name, file_name_of, hex_of, names_of_hex, needs,
    number_of, place_of, redis_version_of, text_at, type_filter_of, type_label, word_of,
};
use crate::connection::server_info::is_version_at_least;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{
    Answers, Context, Decided, FileAction, FileContent, FileStep, NO_DANGER, Outcome, Plan, ReadFeature, ReadRequest,
    ReadStart, Reply, Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::js::{js_number_text, string_to_number, text_decode};
use datardo_shared::json::{Bytes, Json};
use datardo_shared::question::{Choice, Field, PickOne, Question};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The identifier of the read of the file's place, with the system's file dialog.
pub const FILE_READ_ID: &str = "key.export:file";

/// The identifier of the scan of the keys matching the pattern, to the end.
pub const SCAN_READ_ID: &str = "key.export:scan";

/// Items read a page at a time (Datardo's choice).
pub const PAGE_ITEMS: usize = 500;

/// The version of Redis the writer assumes when the server's is not known.
pub const DEFAULT_REDIS_VERSION: &str = "6.2";

/// The file the dialog offers: `cache-local-db0.redis`, after the connection and the database.
#[must_use]
pub fn export_file_name(place: &KeysPlace) -> String {
    format!("{}-{}.redis", file_name_of(&place.connection.saved.name), database_name(place.database))
}

fn choice(value: &str, label: String) -> Choice {
    Choice { value: value.to_owned(), label, description: None, color: None, element: None }
}

#[allow(clippy::cast_precision_loss)]
fn what_question(selected: usize, pattern: &str, type_: TypeFilter) -> Outcome {
    let matching = match type_ {
        TypeFilter::All => text::export::matching(pattern),
        TypeFilter::Of(known) => text::export::matching_of_type(pattern, &type_label(known.as_str())),
    };
    ask(Question {
        title: text::export::TITLE.to_owned(),
        text: None,
        button: text::export::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "what".to_owned(),
            label: text::export::WHAT.to_owned(),
            choices: vec![choice("selected", text::export::selected(selected as f64)), choice("matching", matching)],
            default: Some("selected".to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// The file step: `write C:\exports\cache-local-db0.redis`, its writer reading the keys named, in this order, with the
/// commands of the server's version (`PEXPIRETIME` from Redis 7.0). The writer `key.export` is given
/// `{ connection, database, keys, redisVersion }`, the names in hexadecimal.
#[must_use]
pub fn export_step(place: &KeysPlace, path: &str, names: &[KeyName], redis_version: Option<&str>) -> FileStep {
    let text = step_text(StepToWrite::File { action: FileAction::Write, path }, None);
    FileStep {
        text,
        on_failure: None,
        group: None,
        action: FileAction::Write,
        path: path.to_owned(),
        content: Some(FileContent {
            writer: "key.export".to_owned(),
            args: json!({
                "connection": place.connection_id().as_str(),
                "database": place.database,
                "keys": names.iter().map(|name| hex_of(name.as_slice())).collect::<Vec<_>>(),
                "redisVersion": redis_version.unwrap_or(DEFAULT_REDIS_VERSION),
            }),
        }),
    }
}

/// The names to export: those selected, or those the scan found, or none yet.
enum ToExport {
    Names(Vec<KeyName>),
    Scan,
    Instead(Outcome),
}

fn names_to_export(place: &KeysPlace, answers: &Answers, pattern: &str) -> ToExport {
    let args = args_of(answers);
    let selected = names_of_hex(args.get("keys"));
    let chosen = if selected.is_empty() { place.key.iter().cloned().collect() } else { selected };
    let what = answers.get("what");
    if !chosen.is_empty() && text_at(args, "pattern").is_some() && what.is_none() {
        return ToExport::Instead(what_question(chosen.len(), pattern, type_filter_of(args.get("type"))));
    }
    if !chosen.is_empty() && what.and_then(Json::as_str) != Some("matching") {
        return ToExport::Names(chosen);
    }
    let Some(found) = count_of(answers.get("found")) else {
        return ToExport::Scan;
    };
    if found.found == 0.0 {
        ToExport::Instead(refuse("key.export/nothing", text::export::nothing(pattern)))
    } else {
        ToExport::Names(found.names.unwrap_or_default())
    }
}

/// Feature: key.export — what to export when keys are selected, the file with the system's dialog, the scan of a
/// pattern to the end, then `write <file>`. Allowed on a read-only connection: it writes nothing to a deployment.
///
/// # Errors
/// When it was not started on a database of a Redis connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place =
        place_of(context, answers).ok_or_else(|| needs("key.export needs a database of a Redis connection."))?;
    let args = args_of(answers);
    let pattern = text_at(args, "pattern").unwrap_or("*").to_owned();
    let names = match names_to_export(&place, answers, &pattern) {
        ToExport::Names(names) => names,
        ToExport::Instead(outcome) => return Ok(outcome),
        ToExport::Scan => {
            let scan = json!({
                "connection": place.connection_id().as_str(),
                "database": place.database,
                "pattern": pattern,
                "type": type_filter_of(args.get("type")),
                "keepAtMost": null,
            });
            return Ok(need_read("found", SCAN_READ_ID, scan));
        }
    };
    let Some(file) = answers.get("file") else {
        return Ok(need_read("file", FILE_READ_ID, json!({ "mode": "save", "name": export_file_name(&place) })));
    };
    let version = redis_version_of(context, place.connection_id());
    let steps = match file.as_str() {
        Some(path) => vec![Step::File(export_step(&place, path, &names, version.as_deref()))],
        None => vec![],
    };
    Ok(run(Plan {
        title: text::export::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::export::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// What the writer says once the file is complete.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn exported_text(exported: usize, asked: usize, path: &str) -> String {
    if exported < asked {
        text::export::some_gone(exported as f64, asked as f64, path)
    } else {
        text::export::done(exported as f64, path)
    }
}

/// Whether the server has `PEXPIRETIME` (Redis 7.0): the expiry is read as a date, not as the time left.
#[must_use]
pub fn reads_expiry_as_date(redis_version: &str) -> bool {
    is_version_at_least(redis_version, &[7.0, 0.0])
}

/// The first commands of a key: `TYPE <key>`, then `PEXPIRETIME <key>`, or `PTTL <key>` on an older server.
#[must_use]
pub fn head_commands(name: &[u8], redis_version: &str) -> Vec<Vec<Bytes>> {
    let expiry = if reads_expiry_as_date(redis_version) { "PEXPIRETIME" } else { "PTTL" };
    vec![vec![Bytes::from("TYPE"), Bytes::from(name)], vec![Bytes::from(expiry), Bytes::from(name)]]
}

/// The expiry the second head command answered.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ReadExpiry {
    /// No expiry (the TypeScript's `undefined`).
    Persistent,
    /// The key is gone.
    Gone,
    /// The date of expiry, in milliseconds since 1970.
    At(f64),
}

/// The date of expiry from the reply of the second head command: persistent for none, gone for a key gone.
#[must_use]
pub fn expires_at_of_reply(reply: &RedisReply, redis_version: &str, read_at: f64) -> ReadExpiry {
    match number_of(Some(reply)) {
        None => ReadExpiry::Persistent,
        Some(-1.0) => ReadExpiry::Persistent,
        Some(-2.0) => ReadExpiry::Gone,
        Some(number) if reads_expiry_as_date(redis_version) => ReadExpiry::At(number),
        Some(number) => ReadExpiry::At(read_at + number),
    }
}

/// A value being read a page at a time.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ValueReading {
    /// The key's name.
    pub name: KeyName,
    /// Its type, as `TYPE` answered it.
    #[serde(rename = "type")]
    pub type_: KeyType,
    /// A cursor of `HSCAN` and `SSCAN`, a start of `LRANGE`, `ZRANGE` and `GETRANGE`, the last ID of `XRANGE`.
    pub position: String,
    /// The length of a string, once `STRLEN` answered.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "datardo_shared::js::serialize_opt_js_number"
    )]
    pub length: Option<f64>,
    /// What was read so far.
    pub value: ExportedValue,
    /// Whether it is read.
    pub done: bool,
}

fn empty_value(type_: &str) -> ExportedValue {
    match type_ {
        "string" => ExportedValue::String { bytes: Bytes::default() },
        "hash" => ExportedValue::Hash { pairs: vec![] },
        "list" => ExportedValue::List { elements: vec![] },
        "set" => ExportedValue::Set { members: vec![] },
        "zset" => ExportedValue::Zset { members: vec![] },
        "stream" => ExportedValue::Stream { entries: vec![] },
        _ => ExportedValue::Dump { payload: Bytes::default() },
    }
}

/// A value not read yet.
#[must_use]
pub fn start_reading(name: &[u8], type_: &str) -> ValueReading {
    ValueReading {
        name: Bytes::from(name),
        type_: type_.to_owned(),
        position: "0".to_owned(),
        length: None,
        value: empty_value(type_),
        done: false,
    }
}

/// `Number(position) + more`, written as `String` writes it.
#[allow(clippy::cast_precision_loss)]
fn position_plus(position: &str, more: usize) -> String {
    js_number_text(string_to_number(position) + more as f64)
}

/// The next command that reads the value, or none once it is read.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn next_value_command(reading: &ValueReading) -> Option<Vec<Bytes>> {
    if reading.done {
        return None;
    }
    let name = reading.name.clone();
    let position = reading.position.as_str();
    let last = js_number_text(string_to_number(position) + PAGE_ITEMS as f64 - 1.0);
    let text = |words: &[&str]| words.iter().map(|word| Bytes::from_text(word)).collect::<Vec<_>>();
    let with_name = |head: &str, rest: &[&str]| {
        let mut command = vec![Bytes::from(head), name.clone()];
        command.extend(text(rest));
        command
    };
    let page = PAGE_ITEMS.to_string();
    Some(match &reading.value {
        ExportedValue::String { .. } => match reading.length {
            None => with_name("STRLEN", &[]),
            Some(length) if length <= STRING_PART as f64 => with_name("GET", &[]),
            Some(_) => {
                let end = js_number_text(string_to_number(position) + STRING_PART as f64 - 1.0);
                with_name("GETRANGE", &[position, &end])
            }
        },
        ExportedValue::Hash { .. } => with_name("HSCAN", &[position, "COUNT", &page]),
        ExportedValue::Set { .. } => with_name("SSCAN", &[position, "COUNT", &page]),
        ExportedValue::List { .. } => with_name("LRANGE", &[position, &last]),
        ExportedValue::Zset { .. } => with_name("ZRANGE", &[position, &last, "WITHSCORES"]),
        ExportedValue::Stream { .. } => {
            let from = if position == "0" { "-".to_owned() } else { format!("({position}") };
            with_name("XRANGE", &[&from, "+", "COUNT", &page])
        }
        ExportedValue::Dump { .. } => with_name("DUMP", &[]),
    })
}

fn bytes_of(reply: Option<&RedisReply>) -> Bytes {
    reply.and_then(RedisReply::bytes).map(Bytes::from).unwrap_or_default()
}

fn list_of(reply: Option<&RedisReply>) -> &[RedisReply] {
    reply.and_then(RedisReply::items).unwrap_or_default()
}

fn pairs_of(flat: &[RedisReply]) -> Vec<BytePair> {
    flat.as_chunks::<2>().0.iter().map(|[name, value]| (bytes_of(Some(name)), bytes_of(Some(value)))).collect()
}

/// Members and scores of `ZRANGE … WITHSCORES`: pairs in RESP3, a flat list in RESP2.
fn scored_of(reply: &RedisReply) -> Vec<(Bytes, String)> {
    let items = list_of(Some(reply));
    if items.iter().all(|item| matches!(item, RedisReply::Array(_))) {
        return items
            .iter()
            .map(|item| {
                let pair = list_of(Some(item));
                let score = match pair.get(1) {
                    Some(RedisReply::Number(score)) => score_text(*score),
                    other => word_of(other).unwrap_or_else(|| "0".to_owned()),
                };
                (bytes_of(pair.first()), score)
            })
            .collect();
    }
    pairs_of(items).into_iter().map(|(member, score)| (member, text_decode(score.as_slice()))).collect()
}

fn entries_of(reply: &RedisReply) -> Vec<StreamEntry> {
    list_of(Some(reply))
        .iter()
        .map(|entry| {
            let parts = list_of(Some(entry));
            StreamEntry { id: word_of(parts.first()).unwrap_or_default(), fields: pairs_of(list_of(parts.get(1))) }
        })
        .collect()
}

/// The reading after the reply of [`next_value_command`].
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn after_value_reply(reading: &ValueReading, reply: &RedisReply) -> ValueReading {
    let mut next = reading.clone();
    match &mut next.value {
        ExportedValue::String { bytes } => {
            let Some(length) = reading.length else {
                next.length = Some(number_of(Some(reply)).unwrap_or(0.0));
                return next;
            };
            bytes.0.extend_from_slice(bytes_of(Some(reply)).as_slice());
            next.position = bytes.0.len().to_string();
            next.done = bytes.0.len() as f64 >= length;
        }
        ExportedValue::Hash { pairs } => {
            let parts = list_of(Some(reply));
            let cursor = word_of(parts.first()).unwrap_or_else(|| "0".to_owned());
            pairs.extend(pairs_of(list_of(parts.get(1))));
            next.done = cursor == "0";
            next.position = cursor;
        }
        ExportedValue::Set { members } => {
            let parts = list_of(Some(reply));
            let cursor = word_of(parts.first()).unwrap_or_else(|| "0".to_owned());
            members.extend(list_of(parts.get(1)).iter().map(|member| bytes_of(Some(member))));
            next.done = cursor == "0";
            next.position = cursor;
        }
        ExportedValue::List { elements } => {
            let page: Vec<Bytes> = list_of(Some(reply)).iter().map(|element| bytes_of(Some(element))).collect();
            next.position = position_plus(&reading.position, page.len());
            next.done = page.len() < PAGE_ITEMS;
            elements.extend(page);
        }
        ExportedValue::Zset { members } => {
            let page = scored_of(reply);
            next.position = position_plus(&reading.position, page.len());
            next.done = page.len() < PAGE_ITEMS;
            members.extend(page);
        }
        ExportedValue::Stream { entries } => {
            let page = entries_of(reply);
            next.position = page.last().map_or_else(|| reading.position.clone(), |last| last.id.clone());
            next.done = page.len() < PAGE_ITEMS;
            entries.extend(page);
        }
        ExportedValue::Dump { payload } => {
            *payload = bytes_of(Some(reply));
            next.done = true;
        }
    }
    next
}

/// A stream read with no entry is written as `RESTORE`: its reading starts again as a dump; none otherwise.
#[must_use]
pub fn dump_instead(reading: &ValueReading) -> Option<ValueReading> {
    let empty_stream = matches!(&reading.value, ExportedValue::Stream { entries } if entries.is_empty());
    (reading.done && empty_stream).then(|| ValueReading {
        position: "0".to_owned(),
        value: empty_value("dump"),
        done: false,
        ..reading.clone()
    })
}

fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "key.choose-file".to_owned(), args: args.clone() }))
}

fn file_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let first = replies.first().map(Reply::to_json);
    Ok(first.filter(Json::is_string).unwrap_or(Json::Null))
}

/// `key.export:file`: the system's save dialog, an app read `key.choose-file` that answers the path, or null when it
/// was closed.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: FILE_READ_ID, request: file_request, parse: file_parse, after: None };

fn scan_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "key.scan-all".to_owned(), args: args.clone() }))
}

/// `key.export:scan`: the names matching the pattern, to the end, by the app read `key.scan-all`.
pub const SCAN_READ: ReadFeature =
    ReadFeature { id: SCAN_READ_ID, request: scan_request, parse: first_reply, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::export_text::{ExportedKey, export_file_text, export_text};
    use crate::key::import_parse::{ImportedFile, imported_keys};
    use crate::key::testing::{
        EXAMPLE_FILE, answers, cache_read_only, connected, key_context, key_context_in, name, on_database,
        on_database_of, plan_of, recorded_replies, texts_of,
    };

    fn context() -> Context {
        key_context("key.export", on_database(0))
    }

    fn words(command: Option<&[Bytes]>) -> String {
        texts_of(command.unwrap_or_default()).join(" ")
    }

    /// Reads a key from the replies recorded for it, as the writer of the app does; the commands it sent.
    fn replayed(key: &str, type_: &str) -> (ValueReading, Vec<String>) {
        let mut reading = start_reading(name(key).as_slice(), type_);
        let mut commands = Vec::new();
        for reply in recorded_replies(&format!("export-{key}")) {
            commands.push(words(next_value_command(&reading).as_deref()));
            reading = after_value_reply(&reading, &reply);
            reading = dump_instead(&reading).unwrap_or(reading);
        }
        assert_eq!(next_value_command(&reading), None);
        (reading, commands)
    }

    mod key_export {
        use super::*;

        #[test]
        fn writes_the_selected_keys_session_1_and_user_7_in_the_order_of_the_table_from_the_replies_of_redis_7_4() {
            let keys = [hex_of(b"session:1"), hex_of(b"user:7")];
            assert_json(
                &plan(&context(), &answers(json!({ "args": { "keys": keys } }))).unwrap(),
                &json!({
                    "kind": "read",
                    "need": { "key": "file", "read": "key.export:file", "args": { "mode": "save", "name": "cache-local-db0.redis" } },
                }),
            );
            let written = plan_of(
                &plan(&context(), &answers(json!({ "args": { "keys": keys }, "file": "C:\\exports\\a.redis" })))
                    .unwrap(),
            );
            assert_match(
                &written.steps,
                &json!([{
                    "kind": "file",
                    "action": "write",
                    "path": "C:\\exports\\a.redis",
                    "content": {
                        "writer": "key.export",
                        "args": { "connection": "c-cache", "database": 0, "keys": keys, "redisVersion": "7.4.1" },
                    },
                }]),
            );
            assert!(written.steps[0].text().contains("C:\\exports\\a.redis"));
            let expiry = recorded_replies("pexpiretime").into_iter().next().unwrap_or(RedisReply::Null);
            let ReadExpiry::At(expires_at) = expires_at_of_reply(&expiry, "7.4.1", 0.0) else { panic!("no expiry") };
            let session = ExportedKey {
                name: name("session:1"),
                value: replayed("session:1", "string").0.value,
                expires_at: Some(expires_at),
            };
            let user =
                ExportedKey { name: name("user:7"), value: replayed("user:7", "hash").0.value, expires_at: None };
            let first_three: Vec<&str> = EXAMPLE_FILE.split('\n').take(3).collect();
            assert_eq!(export_file_text(&[session, user]), format!("{}\n", first_three.join("\n")));
        }

        #[test]
        fn reads_the_list_the_sorted_set_and_the_stream_of_the_example_as_redis_7_4_gave_them() {
            let lines: Vec<String> = [("queue:mail", "list"), ("board", "zset"), ("events", "stream")]
                .iter()
                .flat_map(|(key, type_)| {
                    export_text(&ExportedKey { name: name(key), value: replayed(key, type_).0.value, expires_at: None })
                })
                .collect();
            assert_eq!(
                lines,
                [
                    "RPUSH queue:mail a \"c d\" \"\\x00\\xff\"",
                    "ZADD board 1.5 ada 3 bob inf zed",
                    "XADD events 1700000000000-0 type signup user 7",
                ]
            );
            assert_eq!(replayed("board", "zset").1, ["ZRANGE board 0 499 WITHSCORES"]);
            assert_eq!(replayed("user:7", "hash").1, ["HSCAN user:7 0 COUNT 500"]);
        }

        #[test]
        fn scans_to_the_end_a_pattern_before_the_first_key_is_read() {
            assert_json(
                &plan(&context(), &answers(json!({ "args": { "pattern": "orders:*", "type": "all" } }))).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "found",
                        "read": "key.export:scan",
                        "args": { "connection": "c-cache", "database": 0, "pattern": "orders:*", "type": "all", "keepAtMost": null },
                    },
                }),
            );
            assert_json(
                &plan(
                    &context(),
                    &answers(json!({ "args": { "pattern": "orders:*" }, "found": { "found": 0, "total": 9 } })),
                )
                .unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "key.export/nothing",
                    "message": "No keys match `orders:*`: nothing to export.",
                }),
            );
        }

        #[test]
        fn asks_what_to_export_when_keys_are_selected_and_the_tab_has_a_pattern() {
            let outcome = plan(
                &context(),
                &answers(json!({ "args": { "keys": [hex_of(b"a")], "pattern": "orders:*", "type": "hash" } })),
            )
            .unwrap();
            assert_match(
                &outcome,
                &json!({
                    "kind": "ask",
                    "question": {
                        "fields": [{
                            "key": "what",
                            "default": "selected",
                            "choices": [
                                { "label": "The 1 selected key" },
                                { "label": "Every key of type Hash matching `orders:*`" },
                            ],
                        }],
                    },
                }),
            );
        }

        #[test]
        fn reads_the_expiry_with_pexpiretime_on_redis_7_2_and_with_pttl_on_6_2() {
            let heads = |version: &str| {
                head_commands(b"a", version).iter().map(|command| words(Some(command))).collect::<Vec<_>>()
            };
            assert_eq!(heads("7.2.4"), ["TYPE a", "PEXPIRETIME a"]);
            assert_eq!(heads("6.2.14"), ["TYPE a", "PTTL a"]);
            assert_eq!(
                expires_at_of_reply(&RedisReply::Number(7_500_000.0), "6.2.14", 1000.0),
                ReadExpiry::At(7_501_000.0)
            );
            assert_eq!(expires_at_of_reply(&RedisReply::Number(-1.0), "7.2.4", 1000.0), ReadExpiry::Persistent);
            assert_eq!(expires_at_of_reply(&RedisReply::Number(-2.0), "7.2.4", 1000.0), ReadExpiry::Gone);
        }

        #[test]
        fn reads_a_string_of_3_mb_with_three_getrange_of_1_048_576_bytes() {
            let mut reading = start_reading(b"big", "string");
            let mut sent = vec![words(next_value_command(&reading).as_deref())];
            reading = after_value_reply(&reading, &RedisReply::Number(3.0 * 1_048_576.0));
            while let Some(next) = next_value_command(&reading) {
                sent.push(words(Some(&next)));
                reading = after_value_reply(&reading, &RedisReply::Bytes(Bytes(vec![0; 1_048_576])));
            }
            assert_eq!(
                sent,
                [
                    "STRLEN big",
                    "GETRANGE big 0 1048575",
                    "GETRANGE big 1048576 2097151",
                    "GETRANGE big 2097152 3145727"
                ]
            );
        }

        #[test]
        fn writes_a_key_of_the_type_rejson_rl_and_a_stream_without_entries_as_a_restore_line() {
            let module = start_reading(b"doc", "ReJSON-RL");
            assert_eq!(words(next_value_command(&module).as_deref()), "DUMP doc");
            let (empty, commands) = replayed("empty-stream", "stream");
            assert_eq!(commands, ["XRANGE empty-stream - + COUNT 500", "DUMP empty-stream"]);
            let lines = export_text(&ExportedKey { name: name("empty-stream"), value: empty.value, expires_at: None });
            assert!(lines[0].starts_with("RESTORE empty-stream 0 \""), "{}", lines[0]);
        }

        #[test]
        fn says_what_it_exported_and_how_many_were_gone() {
            assert_eq!(
                exported_text(1832, 1832, "C:\\exports\\cache-local-db0.redis"),
                "Exported 1,832 keys to C:\\exports\\cache-local-db0.redis."
            );
            assert_eq!(
                exported_text(1830, 1832, "C:\\exports\\cache-local-db0.redis"),
                "Exported 1,830 of 1,832 keys to C:\\exports\\cache-local-db0.redis: the others were already gone."
            );
        }

        #[test]
        fn runs_on_a_read_only_connection_it_writes_nothing_to_a_deployment() {
            let read_only = cache_read_only();
            let context =
                key_context_in("key.export", on_database_of(0, &read_only), connected(&read_only, "7.4.1", vec![]));
            let written = plan_of(
                &plan(&context, &answers(json!({ "args": { "keys": [hex_of(b"a")] }, "file": "C:\\a.redis" })))
                    .unwrap(),
            );
            assert!(matches!(written.steps.as_slice(), [Step::File(_)]));
            assert_json(
                &written.undo,
                &json!({ "cannot": "Cannot be undone: it writes a file, which the user can delete." }),
            );
        }

        #[test]
        fn writes_a_file_that_key_import_reads_back_with_the_same_types_bytes_and_dates_of_expiry() {
            let value = replayed("queue:mail", "list").0.value;
            let file = export_file_text(&[ExportedKey {
                name: name("queue:mail"),
                value,
                expires_at: Some(1_798_761_600_000.0),
            }]);
            let ImportedFile::Keys { keys } = imported_keys(&file) else { panic!("not read back") };
            assert_match(&keys, &json!([{ "name": name("queue:mail"), "type": "list" }]));
            let commands: Vec<Vec<Bytes>> =
                keys[0].commands.iter().map(|command| command.words.get(2..).unwrap_or_default().to_vec()).collect();
            assert_eq!(commands, [vec![name("a"), name("c d"), Bytes(vec![0, 0xff])], vec![name("1798761600000")]]);
        }
    }
}
