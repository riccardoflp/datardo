//! Ported from `src/features/console/run.ts`
//! Feature: console.run
//!
//! Sends the command typed in the console to the server, on the console's own connection, after refusing what a
//! read-only connection must not send and what would hold the console's connection, and after confirming what loses
//! data or changes the server (`console.classify`). The command is one step, sent as an array of arguments, never as
//! a line of text; its secret arguments are `***` in the step's text, which the confirmation and the Log show. Nothing
//! is recorded in the undo history.

use super::classify::{
    Classification, ClassifiedConnection, ConfirmDanger, CountNeeded, classification, count_needed, title_of,
};
use super::command_docs::server_version;
use super::connect::saved_database;
use super::parse_line::{ReadLine, command_arguments};
use super::secret_arguments::masked_arguments;
use super::session::opened_session;
use super::text;
use super::types::{
    CONTAINERS, CommandArguments, CommandFlags, ConsoleConnection, ConsoleSession, ConsoleState, KeyCounts, Protocol,
    ServerKeys, argument_text, console_client, console_connection, console_of, json_field, start_args, upper_words,
};
use crate::runner::step_text::command_line;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, RedisRequest, redis_command};
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Danger, Decided, EngineStep, Failure, NO_DANGER, OperationFeature, Outcome, Plan,
    ReadFeature, ReadRequest, ReadStart, Reply, Step, Undo, need_read, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::json_to_number;
use datardo_shared::js::text_decode;
use datardo_shared::json::{Bytes, Json, JsonObject, js_number};
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::state::consoles::ConsoleStatus;
use serde_json::json;

/// The console runs up to 500 lines at a time (Datardo's choice).
pub const MOST_LINES: f64 = 500.0;

/// The key of `state.runner.remembered` under which the flags read on each console's connection are kept.
pub const FLAGS_KEY: &str = "console.command-flags";

/// The Read that counts the keys a confirmation names (`DBSIZE`, `INFO keyspace`).
pub const KEY_COUNT_READ: &str = "console.key-count";

/// How long the server has to count the keys (`timeLimitMs` of the request).
const KEY_COUNT_TIME_LIMIT_MS: u64 = 5000;

/// What is kept under [`FLAGS_KEY`]: for each connection, the opening of its console and the flags read by name.
fn flags_memory(context: &Context) -> JsonObject {
    context.state.runner.remembered.get(FLAGS_KEY).and_then(Json::as_object).cloned().unwrap_or_default()
}

/// The flags kept for a console, when they were read on its current opening.
fn kept_flags<'a>(memory: &'a JsonObject, console: &ConsoleState) -> Option<&'a JsonObject> {
    let kept = memory.get(console.connection.as_str())?;
    let opened = json_field(kept, "opened").and_then(Json::as_f64);
    // `console.opened` is a whole count, which a JSON number holds exactly.
    #[allow(clippy::cast_precision_loss)]
    let current = console.opened as f64;
    if opened != Some(current) {
        return None;
    }
    json_field(kept, "flags").and_then(Json::as_object)
}

fn flags_from_json(value: Option<&Json>) -> Option<CommandFlags> {
    match value? {
        Json::Array(flags) => {
            Some(CommandFlags::Told { flags: flags.iter().filter_map(Json::as_str).map(str::to_owned).collect() })
        }
        Json::String(kind) if kind == "unknown" => Some(CommandFlags::Unknown),
        Json::String(kind) if kind == "not-told" => Some(CommandFlags::NotTold),
        _ => None,
    }
}

fn flags_as_json(flags: &CommandFlags) -> Json {
    match flags {
        CommandFlags::Told { flags } => json!(flags),
        CommandFlags::Unknown => json!("unknown"),
        CommandFlags::NotTold => json!("not-told"),
    }
}

/// The name the flags are kept under: `set`, `function|flush`.
fn flags_name(command: &[Bytes]) -> String {
    let name = argument_text(command.first()).to_lowercase();
    match command.get(1) {
        Some(second) if CONTAINERS.contains(&name.to_uppercase().as_str()) => {
            format!("{name}|{}", argument_text(Some(second)).to_lowercase())
        }
        _ => name,
    }
}

/// The flags of a command read on this opening of the console's connection, when they were.
#[must_use]
pub fn known_flags(context: &Context, console: &ConsoleState, command: &[Bytes]) -> Option<CommandFlags> {
    let memory = flags_memory(context);
    flags_from_json(kept_flags(&memory, console)?.get(&flags_name(command)))
}

/// What follows that keeps the flags just read, for as long as the console's connection stays open.
#[must_use]
pub fn remember_flags(context: &Context, console: &ConsoleState, command: &[Bytes], flags: &CommandFlags) -> After {
    let mut memory = flags_memory(context);
    let mut kept = kept_flags(&memory, console).cloned().unwrap_or_default();
    kept.insert(flags_name(command), flags_as_json(flags));
    memory.insert(console.connection.0.clone(), json!({ "opened": console.opened, "flags": kept }));
    After::Remember { key: FLAGS_KEY.to_owned(), value: Json::Object(memory) }
}

/// The console of the connection, or the one about to be opened on the saved connection's database.
fn console_for(context: &Context, connection: &ConnectionId) -> ConsoleState {
    if let Some(console) = console_of(&context.state, connection) {
        return console.clone();
    }
    let saved = saved_connection(&context.state.connections, connection);
    ConsoleState {
        connection: connection.clone(),
        status: ConsoleStatus::Ready,
        running: None,
        session: opened_session(saved.map_or(0, saved_database), Protocol::Resp3),
        opened: 0,
        entries: vec![],
        history: vec![],
        last_reply_ms: None,
    }
}

fn lines_of(args: &JsonObject) -> f64 {
    args.get("lines").and_then(Json::as_f64).unwrap_or(1.0)
}

/// The step that sends the command on the console's connection, its secret arguments `***` in its text.
#[must_use]
pub fn command_step(connection: &ConnectionId, session: &ConsoleSession, command: &[Bytes], writes: bool) -> Step {
    Step::Engine(EngineStep {
        text: command_line(&masked_arguments(command)),
        on_failure: None,
        group: None,
        connection: console_client(connection),
        request: EngineRequest::Redis(RedisRequest {
            database: session.database,
            command: command.to_vec(),
            time_limit_ms: None,
        }),
        writes,
        fed: None,
    })
}

/// A command queued before an `EXEC`, shown in its confirmation and not sent again.
fn queued_step(command: &[Bytes]) -> Step {
    Step::App(AppStep {
        text: command_line(&masked_arguments(command)),
        on_failure: None,
        group: None,
        action: "console.queued".to_owned(),
        args: Json::Null,
    })
}

/// Whether a classification that is not a refusal writes.
fn writes_of(decided: &Classification) -> bool {
    match decided {
        Classification::Run { writes } | Classification::Confirm { writes, .. } => *writes,
        Classification::Refuse { .. } => false,
    }
}

fn plan_of(console: &ConsoleState, command: &[Bytes], decided: &Classification) -> Plan {
    let writes = writes_of(decided);
    let step = command_step(&console.connection, &console.session, command, writes);
    let confirmation = match decided {
        Classification::Confirm { confirmation, .. } => Some(confirmation),
        _ => None,
    };
    let steps = match confirmation.and_then(|confirmation| confirmation.steps.as_ref()) {
        Some(queued) => {
            let shown = queued.get(..queued.len().saturating_sub(1)).unwrap_or_default();
            shown.iter().map(|each| queued_step(each)).chain([step]).collect()
        }
        None => vec![step],
    };
    Plan {
        title: confirmation.map_or_else(|| title_of(&upper_words(command)), |confirmation| confirmation.title.clone()),
        steps,
        danger: danger_of(decided),
        touches: confirmation.and_then(|confirmation| confirmation.touches.clone()),
        undo: Undo::Cannot { cannot: text::confirm::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: if writes { vec![After::Refresh { connection: Some(console.connection.clone()) }] } else { vec![] },
    }
}

fn danger_of(decided: &Classification) -> Danger {
    let Classification::Confirm { confirmation, .. } = decided else {
        return NO_DANGER;
    };
    let paragraphs = confirmation.texts.join("\n");
    match confirmation.danger {
        ConfirmDanger::Destructive => Danger::Destructive {
            text: paragraphs,
            button: confirmation.button.clone(),
            name: confirmation.name.clone().unwrap_or_default(),
        },
        ConfirmDanger::Confirm => Danger::Confirm { text: paragraphs, button: confirmation.button.clone() },
    }
}

/// Why a command cannot be sent before it is read: the connection, a command still running, too many lines.
fn refusal_before(context: &Context, console: &ConsoleState, args: &JsonObject) -> Option<Outcome> {
    let saved = saved_connection(&context.state.connections, &console.connection);
    let connected = saved.is_some_and(|saved| {
        connection_state(&context.state.connections, &saved.saved.id) == ConnectionStateName::Connected
    });
    if !connected {
        let name = saved.map_or("", |saved| saved.saved.name.as_str());
        return Some(refuse("console.run/not-connected", text::run::not_connected(name)));
    }
    if lines_of(args) > MOST_LINES {
        return Some(refuse("console.run/too-many-lines", text::run::TOO_MANY_LINES));
    }
    (console.status == ConsoleStatus::Running)
        .then(|| refuse("console.run/busy", text::run::busy(console.running.as_deref().unwrap_or(""))))
}

fn connection_for(context: &Context, console: &ConsoleState, keys: Option<KeyCounts>) -> ClassifiedConnection {
    let saved = saved_connection(&context.state.connections, &console.connection);
    ClassifiedConnection {
        connection: ConsoleConnection {
            name: saved.map_or_else(String::new, |saved| saved.saved.name.clone()),
            read_only: saved.is_some_and(|saved| saved.saved.read_only),
            version: server_version(context, &console.connection),
        },
        keys,
    }
}

/// Whether a count must be read before deciding: a confirmation that names it, or a `KEYS` that may need one.
fn needs_count(command: &[Bytes], decided: &Classification) -> bool {
    let is_keys = upper_words(command).first().is_some_and(|name| name == "KEYS");
    count_needed(command).is_some()
        && (matches!(decided, Classification::Confirm { .. })
            || (is_keys && matches!(decided, Classification::Run { .. })))
}

/// The counts read before, from their answer: any object (a failed read gives an empty one).
fn keys_of(answers: &Answers) -> Option<KeyCounts> {
    let keys = answers.get("keys")?;
    if !keys.is_object() && !keys.is_array() {
        return None;
    }
    let server = json_field(keys, "server").and_then(|server| {
        let keys = json_field(server, "keys").and_then(Json::as_f64)?;
        let databases = json_field(server, "databases").and_then(Json::as_f64)?;
        Some(ServerKeys { keys, databases })
    });
    Some(KeyCounts { database: json_field(keys, "database").and_then(Json::as_f64), server })
}

/// Feature: console.run — `{ line, lines }`: the line typed, and how many lines the run has.
///
/// # Errors
/// When the flags given back by `console.command-flags` say *told* without a list.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let Some(connection) = console_connection(context) else {
        return Ok(refuse("console.run/not-connected", text::run::not_connected("")));
    };
    let console = console_for(context, &connection);
    if let Some(before) = refusal_before(context, &console, &args) {
        return Ok(before);
    }
    let line = args.get("line").and_then(Json::as_str).unwrap_or("");
    let command = match command_arguments(line) {
        ReadLine::Invalid { message, .. } => return Ok(refuse("console.run/invalid-line", message)),
        ReadLine::Arguments { arguments, .. } => arguments,
    };
    if command.is_empty() {
        return Ok(run(Plan {
            title: String::new(),
            steps: vec![],
            danger: NO_DANGER,
            touches: None,
            undo: Undo::Cannot { cannot: text::confirm::CANNOT_UNDO.to_owned() },
            publishes: false,
            after: vec![],
        }));
    }
    let known = known_flags(context, &console, &command);
    let remember = known.is_none();
    let flags = match known {
        Some(known) => known,
        None => match flags_from_answer(answers.get("flags"))? {
            Some(read) => read,
            None => return Ok(need_read("flags", "console.command-flags", flags_args(&connection, &command))),
        },
    };
    Ok(decide(context, &console, &command, &flags, answers, remember))
}

/// The flags `console.command-flags` gave back: an object with a `kind`.
fn flags_from_answer(value: Option<&Json>) -> Decided<Option<CommandFlags>> {
    let Some(kind) = value.and_then(|value| json_field(value, "kind")) else {
        return Ok(None);
    };
    Ok(Some(match kind.as_str() {
        Some("told") => match value.and_then(|value| json_field(value, "flags")).and_then(Json::as_array) {
            Some(flags) => {
                CommandFlags::Told { flags: flags.iter().filter_map(Json::as_str).map(str::to_owned).collect() }
            }
            None => return Err(Failure::new("The flags of the command were read without their list.")),
        },
        Some("not-told") => CommandFlags::NotTold,
        // `unknown`, and any other kind, which the classification takes as not known.
        _ => CommandFlags::Unknown,
    }))
}

fn flags_args(connection: &ConnectionId, command: &[Bytes]) -> Json {
    let name = argument_text(command.first());
    match command.get(1) {
        Some(second) if CONTAINERS.contains(&name.to_uppercase().as_str()) => {
            json!({ "connection": connection, "name": name, "subcommand": argument_text(Some(second)) })
        }
        _ => json!({ "connection": connection, "name": name }),
    }
}

fn decide(
    context: &Context,
    console: &ConsoleState,
    command: &CommandArguments,
    flags: &CommandFlags,
    answers: &Answers,
    remember: bool,
) -> Outcome {
    let keys = keys_of(answers);
    let decided = classification(command, flags, &console.session, &connection_for(context, console, keys));
    if let Classification::Refuse { code, message, .. } = &decided {
        return refuse(code, message.clone());
    }
    if keys.is_none() && needs_count(command, &decided) {
        let count = count_needed(command).unwrap_or(CountNeeded::Database);
        return need_read(
            "keys",
            KEY_COUNT_READ,
            json!({ "connection": console.connection, "database": console.session.database, "count": count }),
        );
    }
    let mut planned = plan_of(console, command, &decided);
    if remember {
        planned.after.insert(0, remember_flags(context, console, command, flags));
    }
    run(planned)
}

/// Feature: console.run.
pub const RUN: OperationFeature = OperationFeature { id: "console.run", plan };

/// Feature: console.run — the count a confirmation names: `DBSIZE` of the database, or `INFO keyspace`.
///
/// # Errors
/// When the database asked for is not a number of a database.
pub fn key_count_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = ConnectionId::from(json_field(args, "connection").and_then(Json::as_str).unwrap_or(""));
    let named = json_field(args, "database").filter(|database| !database.is_null());
    let number = named.map_or(0.0, |database| json_to_number(Some(database)));
    let mut request = if json_field(args, "count").and_then(Json::as_str) == Some("server") {
        redis_command(0, &["INFO", "keyspace"])
    } else {
        redis_command(database_number(number)?, &["DBSIZE"])
    };
    request.time_limit_ms = Some(KEY_COUNT_TIME_LIMIT_MS);
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest { connection, request: EngineRequest::Redis(request) }],
        failed_requests: None,
    }))
}

/// A number as the number of a database, which TypeScript sent as it was and the engine refused when it was not one.
fn database_number(number: f64) -> Decided<u32> {
    if number.is_finite() && number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&number) {
        // Whole and within the range of u32, as just checked.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        return Ok(number as u32);
    }
    Err(Failure::new(format!("{} is not the number of a database.", js_number(number))))
}

/// Whether a text starts a line at `at`: at its start, or after a line terminator (`^` of a multiline regex).
fn starts_line(text: &str, at: usize) -> bool {
    text.get(..at)
        .and_then(|before| before.chars().next_back())
        .is_none_or(|last| matches!(last, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
}

/// The ASCII digits at the start of a text (`\d+` with the flag `u`), when there is one.
fn digits_at(text: &str) -> Option<&str> {
    let end = text.find(|each: char| !each.is_ascii_digit()).unwrap_or(text.len());
    (end > 0).then(|| text.get(..end)).flatten()
}

/// The numbers of keys of `INFO keyspace`: each `^db\d+:keys=(\d+)` of the text, a line at a time.
fn keyspace_counts(text: &str) -> Vec<f64> {
    let mut counts = Vec::new();
    for (at, _) in text.match_indices("db") {
        if !starts_line(text, at) {
            continue;
        }
        let rest = text.get(at + 2..).unwrap_or("");
        let Some(database) = digits_at(rest) else {
            continue;
        };
        let Some(after) = rest.get(database.len()..).and_then(|after| after.strip_prefix(":keys=")) else {
            continue;
        };
        if let Some(keys) = digits_at(after) {
            counts.push(keys.parse::<f64>().unwrap_or(f64::NAN));
        }
    }
    counts
}

/// The counts from the reply of [`key_count_request`]; none when the read failed.
#[must_use]
pub fn key_counts(replies: &[Reply]) -> KeyCounts {
    match replies.first() {
        Some(Reply::Redis(RedisReply::Number(count))) => KeyCounts { database: Some(*count), server: None },
        Some(Reply::Redis(RedisReply::Bytes(bytes))) => {
            let counts = keyspace_counts(&text_decode(bytes.as_slice()));
            #[allow(clippy::cast_precision_loss)]
            let databases = counts.len() as f64;
            KeyCounts { database: None, server: Some(ServerKeys { keys: counts.iter().sum(), databases }) }
        }
        _ => KeyCounts::default(),
    }
}

/// Feature: console.run — [`key_counts`] as the JSON the window receives, whole numbers written as integers.
///
/// # Errors
/// Never.
pub fn parse_key_count(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let counts = key_counts(replies);
    let mut json = JsonObject::new();
    if let Some(database) = counts.database {
        json.insert("database".to_owned(), js_number(database));
    }
    if let Some(server) = counts.server {
        json.insert(
            "server".to_owned(),
            json!({ "keys": js_number(server.keys), "databases": js_number(server.databases) }),
        );
    }
    Ok(Json::Object(json))
}

/// Feature: console.run — the Read of the counts a confirmation names (`console.key-count`).
pub const KEY_COUNT: ReadFeature =
    ReadFeature { id: "console.key-count", request: key_count_request, parse: parse_key_count, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::console::testing::{
        cache_local, cache_production, console_context, console_on, console_state, plan_of, session, words,
    };
    use crate::console::types::Transaction;
    use datardo_shared::connection::ConnectionView;
    use datardo_shared::json::to_json;
    use datardo_shared::state::AppState;
    use datardo_shared::state::record::Record;

    fn not_told() -> Json {
        json!({ "kind": "not-told" })
    }

    fn answers_of(line: &str, extra: &Json) -> Answers {
        let mut answers = Answers::new();
        answers.insert("args".to_owned(), json!({ "line": line }));
        for (key, value) in extra.as_object().into_iter().flatten() {
            answers.insert(key.clone(), value.clone());
        }
        answers
    }

    fn default_state() -> AppState {
        console_state(vec![console_on(&cache_local())], "7.2.4")
    }

    fn run_with(line: &str, state: AppState, connection: &ConnectionView, extra: &Json) -> Decided<Outcome> {
        plan(&console_context("console.run", state, connection), &answers_of(line, extra))
    }

    fn run_on(line: &str) -> Decided<Outcome> {
        run_with(line, default_state(), &cache_local(), &json!({ "flags": not_told() }))
    }

    fn run_in(line: &str, state: AppState) -> Decided<Outcome> {
        run_with(line, state, &cache_local(), &json!({ "flags": not_told() }))
    }

    fn sent(outcome: Decided<Outcome>) -> Vec<String> {
        match plan_of(outcome).steps.first() {
            Some(Step::Engine(EngineStep { request: EngineRequest::Redis(request), .. })) => {
                request.command.iter().map(|word| text_decode(word.as_slice())).collect()
            }
            _ => vec![],
        }
    }

    fn with_remembered(mut state: AppState, kept: &Json) -> AppState {
        state.runner.remembered = Record::new().with(FLAGS_KEY, kept.clone());
        state
    }

    fn redis_bytes(text: &str) -> Reply {
        Reply::Redis(RedisReply::Bytes(Bytes::from_text(text)))
    }

    mod console_run {
        use super::*;

        #[test]
        fn sends_set_greeting_hello_world_as_three_arguments_on_the_console_s_connection_and_its_step_text() {
            let outcome = run_on("SET greeting \"hello world\"");
            assert_eq!(sent(outcome.clone()), ["SET", "greeting", "hello world"]);
            assert_match(
                &plan_of(outcome),
                &json!({
                    "title": "SET",
                    "danger": { "kind": "none" },
                    "steps": [{
                        "kind": "engine",
                        "connection": "c-cache#console",
                        "writes": true,
                        "text": "SET greeting \"hello world\"",
                    }],
                }),
            );
        }

        #[test]
        fn runs_set_greeting_hi_in_lower_case_the_same_as_set_greeting_hi() {
            assert_match(
                &plan_of(run_on("set greeting hi")).steps[0],
                &json!({ "writes": true, "text": "set greeting hi" }),
            );
            assert_match(&plan_of(run_on("SET greeting hi")).steps[0], &json!({ "writes": true }));
        }

        #[test]
        fn sends_nothing_of_set_greeting_hi_on_cache_production_and_runs_get_greeting_there() {
            let state = console_state(vec![console_on(&cache_production())], "7.2.4");
            let flags = json!({ "flags": not_told() });
            assert_json(
                &run_with("SET greeting hi", state.clone(), &cache_production(), &flags).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "console.run/read-only",
                    "message": "The connection Cache production is read-only. SET writes, so the console did not send it.",
                }),
            );
            assert_eq!(sent(run_with("GET greeting", state, &cache_production(), &flags)), ["GET", "greeting"]);
        }

        #[test]
        fn refuses_eval_on_cache_production_and_sends_eval_ro() {
            let state = console_state(vec![console_on(&cache_production())], "7.2.4");
            let flags = json!({ "flags": not_told() });
            assert_match(
                &run_with("EVAL \"return 1\" 0", state.clone(), &cache_production(), &flags).unwrap(),
                &json!({ "code": "console.run/read-only" }),
            );
            assert_eq!(
                sent(run_with("EVAL_RO \"return 1\" 0", state, &cache_production(), &flags)),
                ["EVAL_RO", "return 1", "0"]
            );
        }

        #[test]
        fn confirms_flushdb_on_db0_of_cache_local_with_1_204_keys_the_step_flushdb_and_db0_to_type() {
            assert_json(
                &run_on("FLUSHDB").unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "keys",
                        "read": "console.key-count",
                        "args": { "connection": "c-cache", "database": 0, "count": "database" },
                    },
                }),
            );
            let keys = parse_key_count(&[Reply::Redis(RedisReply::Number(1204.0))], &Json::Null).unwrap();
            let outcome =
                run_with("FLUSHDB", default_state(), &cache_local(), &json!({ "flags": not_told(), "keys": keys }));
            assert_match(
                &plan_of(outcome),
                &json!({
                    "title": "Run FLUSHDB on Cache local?",
                    "touches": "1,204 keys",
                    "steps": [{ "text": "FLUSHDB" }],
                    "danger": {
                        "kind": "destructive",
                        "name": "db0",
                        "button": "Run FLUSHDB",
                        "text": "FLUSHDB deletes every key of db0, for every client.",
                    },
                    "undo": {
                        "cannot": "This cannot be undone: commands run in the console are not recorded in the undo history.",
                    },
                }),
            );
        }

        #[test]
        fn leaves_the_count_out_of_the_confirmation_when_the_read_failed() {
            let keys = parse_key_count(&[], &Json::Null).unwrap();
            let outcome =
                run_with("FLUSHDB", default_state(), &cache_local(), &json!({ "flags": not_told(), "keys": keys }));
            assert_eq!(plan_of(outcome).touches, None);
        }

        #[test]
        fn counts_the_keys_of_every_database_of_info_keyspace_for_flushall() {
            let info = redis_bytes("# Keyspace\r\ndb0:keys=1204,expires=0\r\ndb2:keys=7,expires=1\r\n");
            assert_eq!(
                parse_key_count(&[info], &Json::Null).unwrap(),
                json!({ "server": { "keys": 1211, "databases": 2 } })
            );
        }

        #[test]
        fn sends_nothing_of_subscribe_orders_with_the_code_that_offers_open_pub_sub() {
            assert_match(
                &run_on("SUBSCRIBE orders").unwrap(),
                &json!({ "kind": "refuse", "code": "console.run/subscribe" }),
            );
        }

        #[test]
        fn refuses_blpop_queue_0_and_sends_blpop_queue_5() {
            assert_match(&run_on("BLPOP queue 0").unwrap(), &json!({ "code": "console.run/blocks-forever" }));
            assert_eq!(sent(run_on("BLPOP queue 5")), ["BLPOP", "queue", "5"]);
        }

        #[test]
        fn writes_auth_app_s3cret_as_auth_app_in_its_step_and_sends_the_password() {
            let outcome = run_on("AUTH app s3cret");
            assert_eq!(plan_of(outcome.clone()).steps[0].text(), "AUTH app ***");
            assert_eq!(sent(outcome), ["AUTH", "app", "s3cret"]);
        }

        #[test]
        fn refuses_a_second_command_while_blpop_queue_30_waits() {
            let running = ConsoleState {
                status: ConsoleStatus::Running,
                running: Some("BLPOP".into()),
                ..console_on(&cache_local())
            };
            assert_json(
                &run_in("GET greeting", console_state(vec![running], "7.2.4")).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "console.run/busy",
                    "message": "Wait for BLPOP to answer, or stop it.",
                }),
            );
        }

        #[test]
        fn records_nothing_in_the_undo_history_del_greeting_cannot_be_undone() {
            let deleted = plan_of(run_on("DEL greeting"));
            assert_json(
                &deleted.undo,
                &json!({
                    "cannot": "This cannot be undone: commands run in the console are not recorded in the undo history.",
                }),
            );
            assert_json(&deleted.danger, &json!({ "kind": "none" }));
        }

        #[test]
        fn reads_the_pages_of_the_connection_again_after_a_command_that_writes() {
            let refresh = json!({ "kind": "refresh", "connection": "c-cache" });
            let after = |line: &str| -> Vec<Json> { plan_of(run_on(line)).after.iter().map(to_json).collect() };
            assert!(after("SET orders:99 x").contains(&refresh));
            assert!(!after("GET orders:99").contains(&refresh));
        }

        #[test]
        fn sends_foo_on_cache_local_which_the_server_answers_with_an_error() {
            let unknown = json!({ "flags": { "kind": "unknown" } });
            assert_eq!(sent(run_with("FOO", default_state(), &cache_local(), &unknown)), ["FOO"]);
        }

        #[test]
        fn refuses_a_line_that_cannot_be_read_with_the_message_of_console_parse_line() {
            assert_json(
                &run_on("SET b \"2").unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "console.run/invalid-line",
                    "message": "The quote opened at column 7 is never closed.",
                }),
            );
        }

        #[test]
        fn runs_nothing_of_a_run_of_501_lines() {
            let mut answers = Answers::new();
            answers.insert("args".to_owned(), json!({ "line": "GET a", "lines": 501 }));
            let outcome = plan(&console_context("console.run", default_state(), &cache_local()), &answers);
            assert_json(
                &outcome.unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "console.run/too-many-lines",
                    "message": "The console runs up to 500 lines at a time. To load many keys, use Import in the keys tab.",
                }),
            );
        }

        #[test]
        fn refuses_a_connection_that_is_not_connected() {
            let mut disconnected = default_state();
            disconnected.connections.live = Record::new();
            assert_json(
                &run_in("GET a", disconnected).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "console.run/not-connected",
                    "message": "Cache local is not connected.",
                }),
            );
        }

        #[test]
        fn reads_command_info_set_the_first_time_set_runs_on_a_console_s_connection_and_keeps_it_for_the_next() {
            let first = run_with("SET a 1", default_state(), &cache_local(), &json!({}));
            assert_json(
                &first.unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "flags",
                        "read": "console.command-flags",
                        "args": { "connection": "c-cache", "name": "SET" },
                    },
                }),
            );
            let told = json!({ "flags": { "kind": "told", "flags": ["write"] } });
            let answered = plan_of(run_with("SET a 1", default_state(), &cache_local(), &told));
            let remembered = answered.after.iter().find(|after| matches!(after, After::Remember { .. }));
            assert_json(
                &remembered,
                &json!({
                    "kind": "remember",
                    "key": FLAGS_KEY,
                    "value": { "c-cache": { "opened": 1, "flags": { "set": ["write"] } } },
                }),
            );
            let kept = match remembered {
                Some(After::Remember { value, .. }) => value.clone(),
                _ => Json::Null,
            };
            for line in ["SET b 2", "set c 3"] {
                let again = run_with(line, with_remembered(default_state(), &kept), &cache_local(), &json!({}));
                assert!(matches!(again, Ok(Outcome::Run { .. })), "{line}: {again:?}");
            }
            assert_match(
                &run_with("FUNCTION FLUSH", default_state(), &cache_local(), &json!({})).unwrap(),
                &json!({ "need": { "args": { "connection": "c-cache", "name": "FUNCTION", "subcommand": "FLUSH" } } }),
            );
            let reopened = ConsoleState { opened: 2, ..console_on(&cache_local()) };
            let stale = run_with(
                "SET a 1",
                with_remembered(console_state(vec![reopened], "7.2.4"), &kept),
                &cache_local(),
                &json!({}),
            );
            assert!(matches!(stale, Ok(Outcome::Read { .. })), "{stale:?}");
        }

        #[test]
        fn sends_the_command_in_the_database_of_the_console_and_the_exec_after_a_flushdb_queued_with_the_steps_shown() {
            let on_db3 =
                ConsoleState { session: ConsoleSession { database: 3, ..session() }, ..console_on(&cache_local()) };
            assert_match(
                &plan_of(run_in("GET a", console_state(vec![on_db3], "7.2.4"))).steps[0],
                &json!({ "request": { "database": 3 } }),
            );
            let queued = ConsoleState {
                session: ConsoleSession {
                    transaction: Some(Transaction {
                        queued: vec![words(&["SET", "a", "1"]), words(&["FLUSHDB"])],
                        rejected: false,
                    }),
                    ..session()
                },
                ..console_on(&cache_local())
            };
            let exec = plan_of(run_with(
                "EXEC",
                console_state(vec![queued], "7.2.4"),
                &cache_local(),
                &json!({ "flags": not_told(), "keys": { "database": 3 } }),
            ));
            let texts: Vec<&str> = exec.steps.iter().map(Step::text).collect();
            assert_eq!(texts, ["MULTI", "SET a 1", "FLUSHDB", "EXEC"]);
            let kinds: Vec<&str> = exec
                .steps
                .iter()
                .map(|step| match step {
                    Step::Engine(_) => "engine",
                    Step::File(_) => "file",
                    Step::App(_) => "app",
                })
                .collect();
            assert_eq!(kinds, ["app", "app", "app", "engine"]);
            assert_match(&exec.danger, &json!({ "kind": "destructive", "name": "db0" }));
        }
    }
}
