//! Ported from `src/features/console/classify.ts`
//! Feature: console.classify
//!
//! Decides, for a command about to be sent from the console, whether it runs at once, is refused, or is confirmed
//! first, and with which words; and whether it writes, which the runner's read-only guard uses. The rules are applied
//! in the card's order, and the first that applies decides: what would break the console's connection, what a
//! read-only connection must not send, what would wait forever, what loses data or changes the server. Names,
//! subcommands and option words are compared without case. A script is not read, and a renamed command is classified
//! by the name typed.

use super::command_docs::builtin_flags;
use super::text;
use super::types::{
    CONTAINERS, CommandArguments, CommandFlags, ConsoleConnection, ConsoleSession, KeyCounts, Protocol, argument_text,
    is_at_least, upper_words,
};
use crate::runner::step_text::command_line;
use datardo_shared::js::string_to_number;
use datardo_shared::json::Bytes;
use datardo_shared::text_units::js_trim;
use serde::Serialize;

/// What `console.classify` decides.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Classification {
    /// It runs at once.
    Run {
        /// Whether it writes.
        writes: bool,
    },
    /// It is refused.
    Refuse {
        /// The code, written whole where it is raised.
        code: String,
        /// What the user is shown.
        message: String,
        /// Whether the refusal offers the Pub/Sub page.
        offers_pub_sub: bool,
    },
    /// It is confirmed first.
    Confirm {
        /// Whether it writes.
        writes: bool,
        /// The confirmation.
        #[serde(flatten)]
        confirmation: Confirmation,
    },
}

/// How a confirmation asks: a button, or a name to type as well.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfirmDanger {
    /// A button.
    Confirm,
    /// A name to type.
    Destructive,
}

/// A confirmation of rule 4, or of an `EXEC` whose queued commands need one (rule 5).
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Confirmation {
    /// How it asks.
    pub danger: ConfirmDanger,
    /// **Run FLUSHALL on Cache local?**
    pub title: String,
    /// The texts of the table, one for each command confirmed.
    pub texts: Vec<String>,
    /// **Run FLUSHALL**.
    pub button: String,
    /// How many keys are touched: *1,204 keys*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches: Option<String>,
    /// What the user types, for a destructive one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// For an `EXEC`: `MULTI`, the queued commands in order, and `EXEC`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<CommandArguments>>,
}

/// The connection as `console.classify` reads it, with the numbers of keys read before (`console.run`).
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ClassifiedConnection {
    /// The connection.
    #[serde(flatten)]
    pub connection: ConsoleConnection,
    /// The numbers of keys read before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<KeyCounts>,
}

/// `KEYS` is confirmed above this number of keys in the console's database (Datardo's choice).
pub const KEYS_CONFIRMED_ABOVE: f64 = 10_000.0;

/// The commands whose title names their second word: the containers, and `DEBUG`.
fn has_subcommand(name: &str) -> bool {
    CONTAINERS.contains(&name) || name == "DEBUG"
}

fn word(words: &[String], index: usize) -> Option<&str> {
    words.get(index).map(String::as_str)
}

/// The name in upper case, with its subcommand: `SET`, `CONFIG SET`, `ACL LOG RESET`.
#[must_use]
pub fn title_of(words: &[String]) -> String {
    let name = word(words, 0).unwrap_or("");
    let second = word(words, 1);
    let third = word(words, 2);
    if name == "ACL" && second == Some("LOG") && third == Some("RESET") {
        return "ACL LOG RESET".to_owned();
    }
    match second {
        Some(second) if has_subcommand(name) => format!("{name} {second}"),
        _ => name.to_owned(),
    }
}

fn refusal(code: &str, message: String, offers_pub_sub: bool) -> Classification {
    Classification::Refuse { code: code.to_owned(), message, offers_pub_sub }
}

fn protocol_number(protocol: Protocol) -> f64 {
    match protocol {
        Protocol::Resp2 => 2.0,
        Protocol::Resp3 => 3.0,
    }
}

/// Rule 1: what would break the console's connection, refused on every connection.
fn breaks_connection(words: &[String], session: &ConsoleSession) -> Option<Classification> {
    let name = word(words, 0).unwrap_or("");
    let second = word(words, 1);
    let third = word(words, 2);
    if name == "SUBSCRIBE" || name == "PSUBSCRIBE" || name == "SSUBSCRIBE" {
        return Some(refusal("console.run/subscribe", text::classify::subscribe(name), true));
    }
    if name == "MONITOR" {
        return Some(refusal("console.run/monitor", text::classify::MONITOR.to_owned(), false));
    }
    if name == "SYNC" || name == "PSYNC" {
        return Some(refusal("console.run/replication-stream", text::classify::replication_stream(name), false));
    }
    let version = second.map(string_to_number);
    let changes_state = (name == "HELLO"
        && version.is_some_and(|version| !version.is_nan() && version != protocol_number(session.protocol)))
        || name == "RESET"
        || (name == "CLIENT" && second == Some("REPLY") && (third == Some("OFF") || third == Some("SKIP")))
        || (name == "CLIENT" && second == Some("TRACKING") && third == Some("ON"));
    changes_state
        .then(|| refusal("console.run/connection-state", text::classify::connection_state(&title_of(words)), false))
}

/// What a command does that a read-only connection refuses, in the words of the message.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Writing {
    Writes,
    MayWrite,
    Sends,
    ChangesServer,
    Unknown,
    Reads,
}

const SCRIPTS: &[&str] = &["EVAL", "EVALSHA", "FCALL"];

const CHANGES_SERVER: &[&str] = &[
    "SHUTDOWN",
    "CONFIG SET",
    "CONFIG REWRITE",
    "CONFIG RESETSTAT",
    "SCRIPT FLUSH",
    "SCRIPT KILL",
    "FUNCTION KILL",
    "REPLICAOF",
    "SLAVEOF",
    "FAILOVER",
    "ACL SETUSER",
    "ACL DELUSER",
    "ACL LOAD",
    "ACL SAVE",
    "ACL LOG RESET",
    "MODULE LOAD",
    "MODULE LOADEX",
    "MODULE UNLOAD",
    "CLIENT KILL",
    "CLIENT PAUSE",
    "CLIENT UNPAUSE",
    "CLIENT UNBLOCK",
    "SAVE",
    "BGSAVE",
    "BGREWRITEAOF",
    "SLOWLOG RESET",
    "LATENCY RESET",
    "MEMORY PURGE",
];

/// Allowed on a read-only connection: none of them changes a key or a setting of the server.
const ALLOWED_READ_ONLY: &[&str] = &["MULTI", "EXEC", "DISCARD", "WATCH", "UNWATCH", "SELECT", "AUTH", "SCRIPT LOAD"];

/// The flags to decide with: the server's, or the built-in list's when the server did not tell.
fn flags_to_use(command: &[Bytes], flags: &CommandFlags) -> CommandFlags {
    if *flags != CommandFlags::NotTold {
        return flags.clone();
    }
    let name = argument_text(command.first()).to_lowercase();
    let second = command.get(1).map(|argument| argument_text(Some(argument)).to_lowercase());
    builtin_flags(&name, second.as_deref()).map_or(CommandFlags::Unknown, |flags| CommandFlags::Told { flags })
}

fn writing_of(command: &[Bytes], flags: &CommandFlags) -> Writing {
    let words = upper_words(command);
    let name = word(&words, 0).unwrap_or("");
    let title = title_of(&words);
    if SCRIPTS.contains(&name) {
        return Writing::MayWrite;
    }
    if name == "PUBLISH" || name == "SPUBLISH" {
        return Writing::Sends;
    }
    if CHANGES_SERVER.contains(&title.as_str()) || (name == "DEBUG" && title != "DEBUG HELP") {
        return Writing::ChangesServer;
    }
    if ALLOWED_READ_ONLY.contains(&title.as_str()) || ALLOWED_READ_ONLY.contains(&name) {
        return Writing::Reads;
    }
    match flags_to_use(command, flags) {
        CommandFlags::Told { flags } if flags.iter().any(|flag| flag == "write") => Writing::Writes,
        CommandFlags::Told { .. } => Writing::Reads,
        CommandFlags::Unknown | CommandFlags::NotTold => Writing::Unknown,
    }
}

/// The form of a command that only reads, and the version it needs.
fn reading_form(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "SORT" => Some(("SORT_RO", "7.0.0")),
        "GEORADIUS" => Some(("GEORADIUS_RO", "0.0.0")),
        "GEORADIUSBYMEMBER" => Some(("GEORADIUSBYMEMBER_RO", "0.0.0")),
        "BITFIELD" => Some(("BITFIELD_RO", "0.0.0")),
        "EVAL" => Some(("EVAL_RO", "7.0.0")),
        "EVALSHA" => Some(("EVALSHA_RO", "7.0.0")),
        "FCALL" => Some(("FCALL_RO", "7.0.0")),
        _ => None,
    }
}

fn doing_text(writing: Writing, title: &str) -> String {
    match writing {
        Writing::MayWrite => text::classify::may_write(title),
        Writing::Sends => text::classify::sends_message(title),
        Writing::ChangesServer => text::classify::changes_server(title),
        Writing::Writes | Writing::Unknown | Writing::Reads => text::classify::writes(title),
    }
}

/// Rule 2: what a read-only connection refuses.
fn refused_read_only(command: &[Bytes], writing: Writing, connection: &ConsoleConnection) -> Option<Classification> {
    let words = upper_words(command);
    let title = title_of(&words);
    if writing == Writing::Reads {
        return None;
    }
    if writing == Writing::Unknown {
        return Some(refusal(
            "console.run/unknown-command",
            text::classify::unknown_command(&connection.name, &title),
            false,
        ));
    }
    let ending = match reading_form(word(&words, 0).unwrap_or("")) {
        Some((form, since)) if is_at_least(&connection.version, since) => text::classify::use_to_read(form),
        _ => String::new(),
    };
    Some(refusal(
        "console.run/read-only",
        text::classify::read_only(&connection.name, &doing_text(writing, &title)) + &ending,
        false,
    ))
}

/// The unit of the timeout of a command that waits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TimeoutUnit {
    Seconds,
    Milliseconds,
}

/// Where the timeout of a command that waits is, in seconds or in milliseconds.
fn timeout_place(words: &[String]) -> Option<(usize, TimeoutUnit)> {
    let name = word(words, 0).unwrap_or("");
    // `words.length - 1`, which is never below 0 here: a command has its name.
    let last = words.len().saturating_sub(1);
    if ["BLPOP", "BRPOP", "BZPOPMIN", "BZPOPMAX", "BRPOPLPUSH", "BLMOVE"].contains(&name) {
        return Some((last, TimeoutUnit::Seconds));
    }
    if name == "BLMPOP" || name == "BZMPOP" {
        return Some((1, TimeoutUnit::Seconds));
    }
    if name == "XREAD" || name == "XREADGROUP" {
        let block = words.iter().position(|each| each == "BLOCK");
        return block.filter(|block| *block > 0).map(|block| (block + 1, TimeoutUnit::Milliseconds));
    }
    (name == "WAIT" || name == "WAITAOF").then_some((last, TimeoutUnit::Milliseconds))
}

/// Rule 3: a command that would wait forever, refused when no transaction is open.
fn blocks_forever(command: &[Bytes]) -> Option<Classification> {
    let words = upper_words(command);
    let (index, unit) = timeout_place(&words)?;
    let timeout = argument_text(command.get(index));
    let timeout = js_trim(&timeout);
    if timeout.is_empty() || string_to_number(timeout) != 0.0 {
        return None;
    }
    let example: CommandArguments = command
        .iter()
        .enumerate()
        .map(|(at, argument)| {
            if at == index {
                Bytes::from_text(if unit == TimeoutUnit::Seconds { "5" } else { "5000" })
            } else {
                argument.clone()
            }
        })
        .collect();
    Some(refusal(
        "console.run/blocks-forever",
        text::classify::blocks_forever(word(&words, 0).unwrap_or(""), &command_line(&example)),
        false,
    ))
}

/// What rule 4 says of one command, before its title and button: its danger, its text, what it touches.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct CommandDanger {
    /// How it is confirmed.
    pub danger: ConfirmDanger,
    /// Its text.
    pub text: String,
    /// How many keys it touches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches: Option<String>,
    /// What the user types, for a destructive one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

const STOPS_SERVER: &[&str] = &["SEGFAULT", "PANIC", "OOM", "ASSERT", "RESTART", "CRASH-AND-RECOVER"];

fn confirm_text(title: &str) -> Option<&'static str> {
    match title {
        "FAILOVER" => Some(text::confirm::FAILOVER),
        "CONFIG SET" => Some(text::confirm::CONFIG_SET),
        "CONFIG REWRITE" => Some(text::confirm::CONFIG_REWRITE),
        "CONFIG RESETSTAT" => Some(text::confirm::CONFIG_RESET_STAT),
        "SCRIPT FLUSH" => Some(text::confirm::SCRIPT_FLUSH),
        "FUNCTION DELETE" => Some(text::confirm::FUNCTION_DELETE),
        "ACL SETUSER" | "ACL DELUSER" | "ACL LOAD" | "ACL SAVE" => Some(text::confirm::ACL),
        "MODULE LOAD" | "MODULE LOADEX" | "MODULE UNLOAD" => Some(text::confirm::MODULE),
        "CLIENT KILL" => Some(text::confirm::CLIENT_KILL),
        "CLIENT PAUSE" => Some(text::confirm::CLIENT_PAUSE),
        "SAVE" => Some(text::confirm::SAVE),
        _ => None,
    }
}

fn server_touches(keys: Option<&KeyCounts>) -> Option<String> {
    let server = keys?.server?;
    Some(text::confirm::server_keys(server.keys, server.databases))
}

fn database_touches(keys: Option<&KeyCounts>) -> Option<String> {
    keys?.database.map(text::confirm::database_keys)
}

/// A destructive danger, its name to type the connection's.
fn by_name(connection: &ClassifiedConnection, said: String, touches: Option<String>) -> CommandDanger {
    CommandDanger {
        danger: ConfirmDanger::Destructive,
        text: said,
        touches,
        name: Some(connection.connection.name.clone()),
    }
}

/// The destructive commands of rule 4.
fn destructive_danger(
    command: &[Bytes],
    session: &ConsoleSession,
    connection: &ClassifiedConnection,
) -> Option<CommandDanger> {
    let words = upper_words(command);
    let name = word(&words, 0).unwrap_or("");
    let second = word(&words, 1);
    let third = word(&words, 2);
    let rest = words.get(1..).unwrap_or_default();
    if name == "FLUSHALL" {
        return Some(by_name(
            connection,
            text::confirm::FLUSH_ALL.to_owned(),
            server_touches(connection.keys.as_ref()),
        ));
    }
    if name == "FLUSHDB" {
        let database = session.database;
        return Some(CommandDanger {
            danger: ConfirmDanger::Destructive,
            text: text::confirm::flush_db(database),
            name: Some(format!("db{database}")),
            touches: database_touches(connection.keys.as_ref()),
        });
    }
    if name == "SHUTDOWN" && !rest.iter().any(|each| each == "ABORT") {
        let no_save = if rest.iter().any(|each| each == "NOSAVE") {
            format!(" {}", text::confirm::NO_SAVE)
        } else {
            String::new()
        };
        return Some(by_name(connection, format!("{}{no_save}", text::confirm::SHUTDOWN), None));
    }
    if (name == "REPLICAOF" || name == "SLAVEOF") && !(second == Some("NO") && third == Some("ONE")) && words.len() >= 3
    {
        let address = format!("{}:{}", argument_text(command.get(1)), argument_text(command.get(2)));
        return Some(by_name(
            connection,
            text::confirm::replica_of(&address),
            server_touches(connection.keys.as_ref()),
        ));
    }
    if (name == "FUNCTION" && second == Some("FLUSH"))
        || (name == "DEBUG" && STOPS_SERVER.contains(&second.unwrap_or("")))
    {
        let said = if name == "DEBUG" { text::confirm::DEBUG_STOPS } else { text::confirm::FUNCTION_FLUSH };
        return Some(by_name(connection, said.to_owned(), None));
    }
    None
}

fn confirm(said: String) -> CommandDanger {
    CommandDanger { danger: ConfirmDanger::Confirm, text: said, touches: None, name: None }
}

/// The commands of rule 4 that are confirmed without typing.
fn confirm_danger(
    command: &[Bytes],
    session: &ConsoleSession,
    connection: &ClassifiedConnection,
) -> Option<CommandDanger> {
    let words = upper_words(command);
    let name = word(&words, 0).unwrap_or("");
    let second = word(&words, 1);
    let third = word(&words, 2);
    let title = title_of(&words);
    if let Some(fixed) = confirm_text(&title) {
        return Some(confirm(fixed.to_owned()));
    }
    if name == "DEBUG" && second.is_some_and(|second| second != "HELP") {
        return Some(confirm(text::confirm::DEBUG.to_owned()));
    }
    if name == "SWAPDB" && words.len() >= 3 {
        return Some(confirm(text::confirm::swap_db(&argument_text(command.get(1)), &argument_text(command.get(2)))));
    }
    if (name == "REPLICAOF" || name == "SLAVEOF") && second == Some("NO") && third == Some("ONE") {
        return Some(confirm(text::confirm::REPLICA_OF_NO_ONE.to_owned()));
    }
    if title == "FUNCTION RESTORE"
        && words.get(3..).unwrap_or_default().iter().any(|each| each == "FLUSH" || each == "REPLACE")
    {
        return Some(confirm(text::confirm::FUNCTION_DELETE.to_owned()));
    }
    if name == "MIGRATE" && !words.get(6..).unwrap_or_default().iter().any(|each| each == "COPY") {
        return Some(confirm(text::confirm::MIGRATE.to_owned()));
    }
    let keys = connection.keys.as_ref().and_then(|keys| keys.database);
    if name == "KEYS" && keys.is_some_and(|keys| keys > KEYS_CONFIRMED_ABOVE) {
        return Some(CommandDanger {
            touches: database_touches(connection.keys.as_ref()),
            ..confirm(text::confirm::keys(session.database))
        });
    }
    None
}

/// Feature: console.classify — rule 4 alone: the danger of one command, outside a transaction.
#[must_use]
pub fn danger_of(
    command: &[Bytes],
    session: &ConsoleSession,
    connection: &ClassifiedConnection,
) -> Option<CommandDanger> {
    destructive_danger(command, session, connection).or_else(|| confirm_danger(command, session, connection))
}

fn confirmation(title: &str, connection: &ConsoleConnection, dangers: &[CommandDanger]) -> Confirmation {
    let destructive = dangers.iter().find(|each| each.danger == ConfirmDanger::Destructive);
    let touches = dangers.iter().find_map(|each| each.touches.clone());
    Confirmation {
        danger: if destructive.is_none() { ConfirmDanger::Confirm } else { ConfirmDanger::Destructive },
        title: text::confirm::title(title, &connection.name),
        texts: dangers.iter().map(|each| each.text.clone()).collect(),
        button: text::confirm::button(title),
        touches,
        name: destructive.and_then(|each| each.name.clone()),
        steps: None,
    }
}

/// Rule 5: an `EXEC` whose queued commands need a confirmation, with the steps of the whole transaction.
fn exec_confirmation(session: &ConsoleSession, connection: &ClassifiedConnection) -> Classification {
    let queued: &[CommandArguments] = session.transaction.as_ref().map_or(&[], |transaction| &transaction.queued);
    let dangers: Vec<CommandDanger> = queued.iter().filter_map(|each| danger_of(each, session, connection)).collect();
    if dangers.is_empty() {
        return Classification::Run { writes: false };
    }
    let mut steps = vec![vec![Bytes::from_text("MULTI")]];
    steps.extend(queued.iter().cloned());
    steps.push(vec![Bytes::from_text("EXEC")]);
    Classification::Confirm {
        writes: true,
        confirmation: Confirmation { steps: Some(steps), ..confirmation("EXEC", &connection.connection, &dangers) },
    }
}

/// Feature: console.classify — whether a command runs, is refused, or is confirmed first.
#[must_use]
pub fn classification(
    command: &[Bytes],
    flags: &CommandFlags,
    session: &ConsoleSession,
    connection: &ClassifiedConnection,
) -> Classification {
    let words = upper_words(command);
    if let Some(broken) = breaks_connection(&words, session) {
        return broken;
    }
    let writing = writing_of(command, flags);
    let writes = writing != Writing::Reads;
    if connection.connection.read_only
        && let Some(read_only) = refused_read_only(command, writing, &connection.connection)
    {
        return read_only;
    }
    if session.transaction.is_some() {
        return if word(&words, 0) == Some("EXEC") {
            exec_confirmation(session, connection)
        } else {
            Classification::Run { writes }
        };
    }
    if let Some(waits) = blocks_forever(command) {
        return waits;
    }
    match danger_of(command, session, connection) {
        None => Classification::Run { writes },
        Some(danger) => Classification::Confirm {
            writes,
            confirmation: confirmation(&title_of(&words), &connection.connection, &[danger]),
        },
    }
}

/// Which count a confirmation needs read first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CountNeeded {
    /// `DBSIZE` of the console's database.
    Database,
    /// `INFO keyspace`.
    Server,
}

/// Which count a confirmation needs read first: `DBSIZE` for `FLUSHDB` and `KEYS`, `INFO keyspace` for the others.
#[must_use]
pub fn count_needed(command: &[Bytes]) -> Option<CountNeeded> {
    let words = upper_words(command);
    let name = word(&words, 0).unwrap_or("");
    let second = word(&words, 1);
    let third = word(&words, 2);
    if name == "FLUSHDB" || name == "KEYS" {
        return Some(CountNeeded::Database);
    }
    let replicates = (name == "REPLICAOF" || name == "SLAVEOF") && !(second == Some("NO") && third == Some("ONE"));
    (name == "FLUSHALL" || replicates).then_some(CountNeeded::Server)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_match;
    use crate::console::parse_line::arguments_or_none;
    use crate::console::testing::{session, words};
    use crate::console::types::{ServerKeys, Transaction};
    use datardo_shared::json::to_json;
    use serde_json::json;

    fn local() -> ClassifiedConnection {
        ClassifiedConnection {
            connection: ConsoleConnection { name: "Cache local".into(), read_only: false, version: "7.2.4".into() },
            keys: Some(KeyCounts { database: Some(1204.0), server: None }),
        }
    }

    fn production() -> ClassifiedConnection {
        ClassifiedConnection {
            connection: ConsoleConnection { name: "Cache production".into(), read_only: true, version: "7.2.4".into() },
            keys: None,
        }
    }

    fn with_keys(connection: &ClassifiedConnection, keys: KeyCounts) -> ClassifiedConnection {
        ClassifiedConnection { keys: Some(keys), ..connection.clone() }
    }

    fn database_keys(count: f64) -> KeyCounts {
        KeyCounts { database: Some(count), server: None }
    }

    const NOT_TOLD: CommandFlags = CommandFlags::NotTold;
    const UNKNOWN: CommandFlags = CommandFlags::Unknown;

    fn classify_with(
        line: &str,
        connection: &ClassifiedConnection,
        flags: &CommandFlags,
        on: &ConsoleSession,
    ) -> Classification {
        classification(&arguments_or_none(line), flags, on, connection)
    }

    fn classify(line: &str, connection: &ClassifiedConnection) -> Classification {
        classify_with(line, connection, &NOT_TOLD, &session())
    }

    fn code_of(result: &Classification) -> &str {
        match result {
            Classification::Refuse { code, .. } => code,
            Classification::Run { .. } => "run",
            Classification::Confirm { .. } => "confirm",
        }
    }

    fn kind_of(result: &Classification) -> &str {
        match result {
            Classification::Refuse { .. } => "refuse",
            Classification::Run { .. } => "run",
            Classification::Confirm { .. } => "confirm",
        }
    }

    fn in_transaction(queued: &[&str]) -> ConsoleSession {
        ConsoleSession {
            transaction: Some(Transaction {
                queued: queued.iter().map(|line| arguments_or_none(line)).collect(),
                rejected: false,
            }),
            ..session()
        }
    }

    mod console_classify {
        use super::*;

        #[test]
        fn gives_each_row_of_the_examples_its_result() {
            for connection in [local(), production()] {
                assert_eq!(classify("GET greeting", &connection), Classification::Run { writes: false });
                assert_eq!(code_of(&classify("subscribe orders", &connection)), "console.run/subscribe");
                assert_eq!(kind_of(&classify("HELLO", &connection)), "run");
                assert_eq!(code_of(&classify("HELLO 2", &connection)), "console.run/connection-state");
                assert_eq!(
                    code_of(&classify("XREAD BLOCK 0 STREAMS events $", &connection)),
                    "console.run/blocks-forever"
                );
                assert_eq!(kind_of(&classify("XREAD COUNT 10 STREAMS events 0", &connection)), "run");
                assert_eq!(kind_of(&classify("CONFIG GET maxmemory", &connection)), "run");
                let many_keys = with_keys(&connection, database_keys(10_001.0));
                assert_match(&classify("KEYS *", &many_keys), &json!({ "kind": "confirm", "danger": "confirm" }));
            }
            assert_eq!(classify("SET greeting hi", &local()), Classification::Run { writes: true });
            assert_eq!(
                to_json(&classify("SET greeting hi", &production())),
                json!({
                    "kind": "refuse",
                    "code": "console.run/read-only",
                    "message": "The connection Cache production is read-only. SET writes, so the console did not send it.",
                    "offersPubSub": false,
                })
            );
            assert_match(
                &classify("SORT queue", &production()),
                &json!({
                    "code": "console.run/read-only",
                    "message": "The connection Cache production is read-only. SORT writes, so the console did not send it. Use SORT_RO to read.",
                }),
            );
            assert_eq!(code_of(&classify("PUBLISH orders hi", &production())), "console.run/read-only");
            assert_eq!(kind_of(&classify("SCRIPT LOAD \"return 1\"", &production())), "run");
            assert_match(
                &classify_with("MYMODULE.DO x", &production(), &UNKNOWN, &session()),
                &json!({
                    "code": "console.run/unknown-command",
                    "message": "The connection Cache production is read-only, and Datardo cannot tell whether MYMODULE.DO writes. The console did not send it.",
                }),
            );
            assert_eq!(kind_of(&classify_with("MYMODULE.DO x", &local(), &UNKNOWN, &session())), "run");
            assert_eq!(code_of(&classify("BLPOP queue 0", &local())), "console.run/blocks-forever");
            assert_eq!(code_of(&classify("BLPOP queue 0", &production())), "console.run/read-only");
            assert_match(
                &classify("FLUSHDB ASYNC", &local()),
                &json!({ "kind": "confirm", "danger": "destructive", "name": "db0" }),
            );
            assert_eq!(kind_of(&classify("SHUTDOWN ABORT", &local())), "run");
            assert_match(
                &classify("CONFIG SET maxmemory 1gb", &local()),
                &json!({ "kind": "confirm", "danger": "confirm" }),
            );
            assert_eq!(code_of(&classify("CONFIG SET maxmemory 1gb", &production())), "console.run/read-only");
            assert_eq!(kind_of(&classify("KEYS *", &with_keys(&local(), database_keys(10_000.0)))), "run");
            assert_eq!(kind_of(&classify_with("FLUSHALL", &local(), &NOT_TOLD, &in_transaction(&[]))), "run");
            assert_match(
                &classify_with("EXEC", &local(), &NOT_TOLD, &in_transaction(&["FLUSHALL"])),
                &json!({ "kind": "confirm", "danger": "destructive" }),
            );
        }

        #[test]
        fn says_what_each_refusal_of_rule_1_says_and_offers_pub_sub_for_subscribe() {
            assert_eq!(
                to_json(&classify("SUBSCRIBE orders", &local())),
                json!({
                    "kind": "refuse",
                    "code": "console.run/subscribe",
                    "message": "SUBSCRIBE would turn the console's connection into a subscriber, which runs no other command. Follow channels in the Pub/Sub page.",
                    "offersPubSub": true,
                })
            );
            assert_eq!(code_of(&classify("ssubscribe orders", &local())), "console.run/subscribe");
            assert_match(
                &classify("MONITOR", &local()),
                &json!({
                    "code": "console.run/monitor",
                    "message": "MONITOR sends every command the server runs, without end, and slows the server down. The console does not run it.",
                }),
            );
            assert_match(
                &classify("PSYNC ? -1", &local()),
                &json!({
                    "code": "console.run/replication-stream",
                    "message": "PSYNC starts a replication stream, which the console cannot read.",
                }),
            );
            assert_match(
                &classify("RESET", &local()),
                &json!({
                    "code": "console.run/connection-state",
                    "message": "RESET changes how the console's connection reads replies, so the console does not send it. Close the tab and open the console again to start afresh.",
                }),
            );
            for line in ["CLIENT REPLY OFF", "client reply skip", "CLIENT TRACKING on"] {
                assert_eq!(code_of(&classify(line, &local())), "console.run/connection-state", "{line}");
            }
            assert_eq!(kind_of(&classify("CLIENT REPLY ON", &local())), "run");
            let resp2 = ConsoleSession { protocol: Protocol::Resp2, ..session() };
            assert_eq!(kind_of(&classify_with("HELLO 2", &local(), &NOT_TOLD, &resp2)), "run");
            assert_eq!(kind_of(&classify("UNSUBSCRIBE", &local())), "run");
            assert_eq!(kind_of(&classify("QUIT", &local())), "run");
        }

        #[test]
        fn gives_each_command_of_the_table_of_rule_4_its_danger_its_text_and_its_name_to_type() {
            use ConfirmDanger::{Confirm, Destructive};
            let counted = with_keys(
                &local(),
                KeyCounts { database: Some(1204.0), server: Some(ServerKeys { keys: 1_204_311.0, databases: 3.0 }) },
            );
            let server = Some("1,204,311 keys in 3 databases");
            // The line, its danger, its text, its name to type and what it touches.
            type Row<'a> = (&'a str, ConfirmDanger, &'a str, Option<&'a str>, Option<&'a str>);
            let rows: &[Row] = &[
                (
                    "FLUSHALL",
                    Destructive,
                    "FLUSHALL deletes every key of every database of this server, for every client.",
                    Some("Cache local"),
                    server,
                ),
                (
                    "FLUSHDB",
                    Destructive,
                    "FLUSHDB deletes every key of db0, for every client.",
                    Some("db0"),
                    Some("1,204 keys"),
                ),
                (
                    "SHUTDOWN",
                    Destructive,
                    "The server stops and every client is disconnected. Datardo cannot start it again.",
                    Some("Cache local"),
                    None,
                ),
                (
                    "SHUTDOWN NOSAVE",
                    Destructive,
                    "The server stops and every client is disconnected. Datardo cannot start it again. What changed since the last save is lost.",
                    Some("Cache local"),
                    None,
                ),
                (
                    "REPLICAOF 10.0.0.5 6379",
                    Destructive,
                    "The server deletes its own keys and copies those of 10.0.0.5:6379.",
                    Some("Cache local"),
                    server,
                ),
                (
                    "SLAVEOF 10.0.0.5 6379",
                    Destructive,
                    "The server deletes its own keys and copies those of 10.0.0.5:6379.",
                    Some("Cache local"),
                    server,
                ),
                (
                    "FUNCTION FLUSH",
                    Destructive,
                    "FUNCTION FLUSH deletes every library of functions of this server.",
                    Some("Cache local"),
                    None,
                ),
                (
                    "DEBUG SEGFAULT",
                    Destructive,
                    "This command stops or restarts the server.",
                    Some("Cache local"),
                    None,
                ),
                (
                    "DEBUG crash-and-recover",
                    Destructive,
                    "This command stops or restarts the server.",
                    Some("Cache local"),
                    None,
                ),
                (
                    "DEBUG RELOAD",
                    Confirm,
                    "DEBUG commands are made for developing Redis: some block the server or change its data.",
                    None,
                    None,
                ),
                (
                    "SWAPDB 0 1",
                    Confirm,
                    "Every client connected to db0 sees the keys of db1 at once, and the other way round.",
                    None,
                    None,
                ),
                ("REPLICAOF NO ONE", Confirm, "The server stops copying its master and accepts writes.", None, None),
                ("slaveof no one", Confirm, "The server stops copying its master and accepts writes.", None, None),
                ("FAILOVER", Confirm, "A replica takes the place of this master; its clients must follow.", None, None),
                (
                    "CONFIG SET maxmemory 1gb",
                    Confirm,
                    "The change applies at once, for every client. It is lost when the server restarts, unless CONFIG REWRITE saves it.",
                    None,
                    None,
                ),
                (
                    "CONFIG REWRITE",
                    Confirm,
                    "The server writes its current configuration over its configuration file.",
                    None,
                    None,
                ),
                (
                    "CONFIG RESETSTAT",
                    Confirm,
                    "The counters of INFO, the latency data and the statistics of the commands start again from zero.",
                    None,
                    None,
                ),
                (
                    "SCRIPT FLUSH",
                    Confirm,
                    "Every cached script is removed: clients that call EVALSHA get NOSCRIPT until they load their scripts again.",
                    None,
                    None,
                ),
                (
                    "FUNCTION DELETE mylib",
                    Confirm,
                    "Libraries of functions are deleted or replaced, for every client.",
                    None,
                    None,
                ),
                (
                    "FUNCTION RESTORE payload REPLACE",
                    Confirm,
                    "Libraries of functions are deleted or replaced, for every client.",
                    None,
                    None,
                ),
                (
                    "ACL SETUSER app on",
                    Confirm,
                    "This changes who may connect and what they may run. The user of this connection can lock itself out.",
                    None,
                    None,
                ),
                (
                    "ACL DELUSER app",
                    Confirm,
                    "This changes who may connect and what they may run. The user of this connection can lock itself out.",
                    None,
                    None,
                ),
                ("MODULE LOAD /m.so", Confirm, "This loads code into the server, or removes it.", None, None),
                ("CLIENT KILL ID 7", Confirm, "The connections of other clients are closed.", None, None),
                ("CLIENT PAUSE 1000", Confirm, "The server stops serving its clients for the time given.", None, None),
                (
                    "MIGRATE h 6379 k 0 5000",
                    Confirm,
                    "The keys are deleted from this server once the other one has them.",
                    None,
                    None,
                ),
                (
                    "SAVE",
                    Confirm,
                    "The server serves no client until the whole dataset is written to disk.",
                    None,
                    None,
                ),
            ];
            for (line, danger, said, name, touches) in rows {
                let result = classify(line, &counted);
                let Classification::Confirm { confirmation, .. } = result else {
                    panic!("{line}: expected a confirmation, got {result:?}");
                };
                assert_eq!(confirmation.danger, *danger, "{line}");
                assert_eq!(confirmation.texts, vec![(*said).to_owned()], "{line}");
                assert_eq!(confirmation.name.as_deref(), *name, "{line}");
                assert_eq!(confirmation.touches.as_deref(), *touches, "{line}");
            }
            assert_match(
                &classify("FLUSHALL", &counted),
                &json!({ "title": "Run FLUSHALL on Cache local?", "button": "Run FLUSHALL" }),
            );
            assert_match(
                &classify("config set maxmemory 1gb", &local()),
                &json!({ "title": "Run CONFIG SET on Cache local?" }),
            );
            assert_match(
                &classify("KEYS *", &with_keys(&local(), database_keys(1_204_311.0))),
                &json!({
                    "texts": [
                        "KEYS reads every key of db0 in one command, and the server serves no other client meanwhile. The keys tab lists the same keys a page at a time.",
                    ],
                    "touches": "1,204,311 keys",
                }),
            );
            for line in ["MIGRATE h 6379 k 0 5000 COPY", "FUNCTION RESTORE payload", "DEBUG HELP", "DEL a", "KEYS *"] {
                assert_eq!(kind_of(&classify(line, &with_keys(&local(), KeyCounts::default()))), "run", "{line}");
            }
        }

        #[test]
        fn on_a_read_only_connection_sends_no_command_of_rule_2_whatever_its_case_and_the_flags_the_server_gives_it() {
            let lines = [
                "eval \"return 1\" 0",
                "EVALSHA abc 0",
                "FCALL f 0",
                "publish orders hi",
                "SPUBLISH orders hi",
                "shutdown",
                "config set maxmemory 1gb",
                "CONFIG REWRITE",
                "CONFIG RESETSTAT",
                "debug reload",
                "SCRIPT FLUSH",
                "SCRIPT KILL",
                "FUNCTION KILL",
                "REPLICAOF NO ONE",
                "SLAVEOF h 1",
                "FAILOVER",
                "ACL SETUSER app",
                "ACL DELUSER app",
                "ACL LOAD",
                "ACL SAVE",
                "acl log reset",
                "MODULE LOAD x",
                "MODULE LOADEX x",
                "MODULE UNLOAD x",
                "CLIENT KILL ID 1",
                "CLIENT PAUSE 10",
                "CLIENT UNPAUSE",
                "CLIENT UNBLOCK 1",
                "SAVE",
                "BGSAVE",
                "BGREWRITEAOF",
                "SLOWLOG RESET",
                "LATENCY RESET",
                "MEMORY PURGE",
            ];
            let read_only_flags = CommandFlags::Told { flags: vec!["readonly".into(), "fast".into()] };
            for line in lines {
                assert_eq!(
                    code_of(&classify_with(line, &production(), &read_only_flags, &session())),
                    "console.run/read-only",
                    "{line}"
                );
            }
            assert_match(
                &classify("EVAL \"return 1\" 0", &production()),
                &json!({
                    "message": "The connection Cache production is read-only. EVAL may write, so the console did not send it. Use EVAL_RO to read.",
                }),
            );
            assert_match(
                &classify("PUBLISH orders hi", &production()),
                &json!({
                    "message": "The connection Cache production is read-only. PUBLISH sends a message to other clients, so the console did not send it.",
                }),
            );
            assert_match(
                &classify("CONFIG SET maxmemory 1gb", &production()),
                &json!({
                    "message": "The connection Cache production is read-only. CONFIG SET changes the server, so the console did not send it.",
                }),
            );
            for line in [
                "EVAL_RO \"return 1\" 0",
                "MULTI",
                "EXEC",
                "DISCARD",
                "WATCH a",
                "UNWATCH",
                "SELECT 3",
                "AUTH x",
                "DEBUG HELP",
            ] {
                assert_eq!(kind_of(&classify(line, &production())), "run", "{line}");
            }
        }

        #[test]
        fn refuses_a_command_not_in_the_built_in_list_when_the_server_does_not_tell_and_uses_the_list_when_it_is() {
            assert_eq!(code_of(&classify("MYMODULE.DO x", &production())), "console.run/unknown-command");
            assert_eq!(code_of(&classify("HSET h f v", &production())), "console.run/read-only");
            assert_eq!(kind_of(&classify("HGET h f", &production())), "run");
            assert_eq!(code_of(&classify("FUNCTION FLUSH", &production())), "console.run/read-only");
            assert_eq!(kind_of(&classify("FUNCTION LIST", &production())), "run");
        }

        #[test]
        fn queues_blpop_queue_0_typed_after_multi_and_refuses_a_write_before_it_is_queued_on_a_read_only_connection() {
            assert_eq!(
                classify_with("BLPOP queue 0", &local(), &NOT_TOLD, &in_transaction(&[])),
                Classification::Run { writes: true }
            );
            assert_eq!(
                code_of(&classify_with("SET a 1", &production(), &NOT_TOLD, &in_transaction(&[]))),
                "console.run/read-only"
            );
        }

        #[test]
        fn confirms_the_exec_after_multi_set_a_1_flushdb_once_with_the_steps_of_the_whole_transaction() {
            let result = classify_with("EXEC", &local(), &NOT_TOLD, &in_transaction(&["SET a 1", "FLUSHDB"]));
            assert_match(
                &result,
                &json!({
                    "kind": "confirm",
                    "danger": "destructive",
                    "name": "db0",
                    "title": "Run EXEC on Cache local?",
                    "texts": ["FLUSHDB deletes every key of db0, for every client."],
                }),
            );
            let steps = match result {
                Classification::Confirm { confirmation, .. } => confirmation.steps.unwrap_or_default(),
                _ => vec![],
            };
            assert_eq!(
                steps,
                vec![words(&["MULTI"]), words(&["SET", "a", "1"]), words(&["FLUSHDB"]), words(&["EXEC"])]
            );
            assert_eq!(
                classify_with("EXEC", &local(), &NOT_TOLD, &in_transaction(&["SET a 1"])),
                Classification::Run { writes: false }
            );
        }

        #[test]
        fn leaves_sort_ro_out_of_the_refusal_of_sort_queue_on_a_redis_6_2_server() {
            let mut old = production();
            old.connection.version = "6.2.14".into();
            assert_match(
                &classify("SORT queue", &old),
                &json!({
                    "message": "The connection Cache production is read-only. SORT writes, so the console did not send it.",
                }),
            );
            let Classification::Refuse { message, .. } = classify("GEORADIUS g 0 0 1 km", &old) else {
                panic!("expected a refusal");
            };
            assert!(message.contains("Use GEORADIUS_RO to read."), "{message}");
        }

        #[test]
        fn refuses_each_command_that_would_wait_forever_with_an_example_that_has_a_timeout() {
            assert_match(
                &classify("BLPOP queue 0", &local()),
                &json!({
                    "message": "BLPOP with the timeout 0 waits until another client pushes, however long, and holds the console's connection. Give it a timeout, for example BLPOP queue 5.",
                }),
            );
            for line in [
                "BRPOP a 0.0",
                "BZPOPMIN z 0",
                "BLMOVE a b LEFT RIGHT 0",
                "BLMPOP 0 1 a LEFT",
                "BZMPOP 0 1 z MIN",
                "XREADGROUP GROUP g c block 0 STREAMS s >",
                "WAIT 1 0",
                "WAITAOF 1 0 0",
            ] {
                assert_eq!(code_of(&classify(line, &local())), "console.run/blocks-forever", "{line}");
            }
            for line in ["BLPOP queue 5", "BLMPOP 5 1 a LEFT", "WAIT 1 100", "XREAD STREAMS s 0"] {
                assert_eq!(kind_of(&classify(line, &local())), "run", "{line}");
            }
        }
    }
}
