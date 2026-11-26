//! Ported from `src/features/console/session.ts`
//! Feature: console.session
//!
//! Keeps track of what the console's connection is in: which database, whether a transaction is open with which
//! commands queued, whether `WATCH` is in force, and the protocol. The prompt and the status line show it, and
//! `console.classify` reads it.

use super::text;
use super::types::{ConsoleSession, Protocol, Reply, Transaction, argument_text, upper_words};
use datardo_shared::js::string_to_number;
use datardo_shared::json::Bytes;
use serde::{Deserialize, Serialize};

/// The session of a console just opened on `database`.
#[must_use]
pub fn opened_session(database: u32, protocol: Protocol) -> ConsoleSession {
    ConsoleSession { database, transaction: None, watching: false, protocol }
}

fn is_ok(reply: Option<&Reply>) -> bool {
    match reply {
        Some(Reply::Simple { text }) => text == "OK",
        Some(Reply::Bulk { bytes }) => argument_text(Some(bytes)) == "OK",
        _ => false,
    }
}

fn is_queued(reply: &Reply) -> bool {
    matches!(reply, Reply::Simple { text } if text == "QUEUED")
}

/// The database a `SELECT` names, as JavaScript's `Number` reads it: a whole number, 0 or more.
fn database_of(command: &[Bytes]) -> Option<u32> {
    let number = string_to_number(&argument_text(command.get(1)));
    if number.is_finite() && number.fract() == 0.0 && number >= 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(number as u32)
    } else {
        None
    }
}

/// The commands the server runs at once inside a transaction instead of queueing them.
const RUN_IN_TRANSACTION: &[&str] = &["EXEC", "DISCARD", "MULTI", "WATCH"];

fn name_of(command: &[Bytes]) -> String {
    upper_words(command).into_iter().next().unwrap_or_default()
}

/// The database after `EXEC`: the `n` of the last queued `SELECT <n>` whose own reply is `OK`.
fn database_after_exec(session: &ConsoleSession, reply: &Reply) -> u32 {
    let Reply::Array { items } = reply else {
        return session.database;
    };
    let queued = session.transaction.as_ref().map_or(&[][..], |transaction| &transaction.queued);
    let mut database = session.database;
    for (index, each) in queued.iter().enumerate() {
        let selected = if name_of(each) == "SELECT" { database_of(each) } else { None };
        if let Some(selected) = selected
            && is_ok(items.get(index))
        {
            database = selected;
        }
    }
    database
}

fn closed(session: &ConsoleSession, database: u32) -> ConsoleSession {
    ConsoleSession { database, transaction: None, watching: false, protocol: session.protocol }
}

fn in_transaction(session: &ConsoleSession, command: &[Bytes], reply: &Reply) -> ConsoleSession {
    let transaction = session.transaction.clone().unwrap_or(Transaction { queued: vec![], rejected: false });
    let name = name_of(command);
    if name == "EXEC" {
        return closed(session, database_after_exec(session, reply));
    }
    if name == "DISCARD" {
        return if is_ok(Some(reply)) { closed(session, session.database) } else { session.clone() };
    }
    if RUN_IN_TRANSACTION.contains(&name.as_str()) {
        return session.clone();
    }
    if is_queued(reply) {
        let mut queued = transaction.queued;
        queued.push(command.to_vec());
        return ConsoleSession { transaction: Some(Transaction { queued, ..transaction }), ..session.clone() };
    }
    if matches!(reply, Reply::Error { .. }) {
        ConsoleSession { transaction: Some(Transaction { rejected: true, ..transaction }), ..session.clone() }
    } else {
        session.clone()
    }
}

/// Feature: console.session — the session after `command` was answered with `reply`.
#[must_use]
pub fn session_after(session: &ConsoleSession, command: &[Bytes], reply: &Reply) -> ConsoleSession {
    if session.transaction.is_some() {
        return in_transaction(session, command, reply);
    }
    if !is_ok(Some(reply)) {
        return session.clone();
    }
    match name_of(command).as_str() {
        "SELECT" => database_of(command)
            .map_or_else(|| session.clone(), |database| ConsoleSession { database, ..session.clone() }),
        "MULTI" => {
            ConsoleSession { transaction: Some(Transaction { queued: vec![], rejected: false }), ..session.clone() }
        }
        "WATCH" => ConsoleSession { watching: true, ..session.clone() },
        "UNWATCH" => ConsoleSession { watching: false, ..session.clone() },
        _ => session.clone(),
    }
}

/// The notes the output adds under a reply: `EXEC` answered nil because a watched key changed.
#[must_use]
pub fn session_notes(session: &ConsoleSession, command: &[Bytes], reply: &Reply) -> Vec<String> {
    if session.transaction.is_some() && name_of(command) == "EXEC" && matches!(reply, Reply::Null) {
        vec![text::session::WATCHED_KEY_CHANGED.to_owned()]
    } else {
        vec![]
    }
}

/// The prompt: `db0>`, `db0 (MULTI, 2 queued)>`, `db0 (MULTI, rejected)>`.
#[must_use]
pub fn prompt_of(session: &ConsoleSession) -> String {
    match &session.transaction {
        None => text::session::prompt(session.database),
        Some(transaction) if transaction.rejected => text::session::rejected(session.database),
        Some(transaction) => text::session::queued(session.database, transaction.queued.len()),
    }
}

/// The session once the console's connection is opened again, and the notes the output gets.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Reopened {
    /// The session.
    pub session: ConsoleSession,
    /// The notes.
    pub notes: Vec<String>,
}

/// The session once the console's connection is opened again: the same database (`console.connect` selects it), no
/// transaction and no watching; and the notes the output gets.
#[must_use]
pub fn reopened_session(session: &ConsoleSession, protocol: Protocol) -> Reopened {
    let mut notes = vec![text::session::connected_again(session.database)];
    if session.transaction.is_some() {
        notes.push(text::session::TRANSACTION_DISCARDED.to_owned());
    }
    Reopened { session: opened_session(session.database, protocol), notes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::parse_line::arguments_or_none;
    use crate::console::testing::simple;
    use datardo_shared::json::BigInt;

    fn ok() -> Reply {
        simple("OK")
    }

    fn queued() -> Reply {
        simple("QUEUED")
    }

    fn error(message: &str) -> Reply {
        Reply::Error { message: message.into() }
    }

    /// The session after each command and its reply, from db0 with no transaction.
    fn after(steps: &[(&str, Reply)]) -> ConsoleSession {
        steps.iter().fold(opened_session(0, Protocol::Resp3), |session, (line, reply)| {
            session_after(&session, &arguments_or_none(line), reply)
        })
    }

    mod console_session {
        use super::*;

        #[test]
        fn gives_each_row_of_the_table_its_session_and_its_prompt() {
            let select3 = after(&[("SELECT 3", ok())]);
            assert_eq!(select3.database, 3);
            assert_eq!(prompt_of(&select3), "db3>");

            let select99 = after(&[("SELECT 99", error("ERR DB index is out of range"))]);
            assert_eq!(prompt_of(&select99), "db0>");

            let two = after(&[("MULTI", ok()), ("SET a 1", queued()), ("INCR a", queued())]);
            assert_eq!(two.transaction.as_ref().map(|each| each.queued.len()), Some(2));
            assert_eq!(prompt_of(&two), "db0 (MULTI, 2 queued)>");

            let exec = Reply::Array { items: vec![ok(), Reply::Integer { value: BigInt(2) }] };
            let executed = after(&[("MULTI", ok()), ("SET a 1", queued()), ("INCR a", queued()), ("EXEC", exec)]);
            assert_eq!(executed.transaction, None);
            assert_eq!(prompt_of(&executed), "db0>");

            let rejected =
                after(&[("MULTI", ok()), ("SET a", error("ERR wrong number of arguments for 'set' command"))]);
            assert_eq!(rejected.transaction.as_ref().map(|each| each.rejected), Some(true));
            assert_eq!(prompt_of(&rejected), "db0 (MULTI, rejected)>");

            let aborted = after(&[
                ("MULTI", ok()),
                ("SET a", error("ERR wrong number of arguments for 'set' command")),
                ("EXEC", error("EXECABORT Transaction discarded because of previous errors.")),
            ]);
            assert_eq!(prompt_of(&aborted), "db0>");

            let selected =
                after(&[("MULTI", ok()), ("SELECT 2", queued()), ("EXEC", Reply::Array { items: vec![ok()] })]);
            assert_eq!(selected, opened_session(2, Protocol::Resp3));
            assert_eq!(prompt_of(&selected), "db2>");

            assert_eq!(prompt_of(&after(&[("MULTI", ok()), ("DISCARD", ok())])), "db0>");

            let watched = after(&[("WATCH a", ok()), ("MULTI", ok()), ("SET a 1", queued()), ("EXEC", Reply::Null)]);
            assert_eq!(watched, opened_session(0, Protocol::Resp3));
        }

        #[test]
        fn says_under_nil_that_the_transaction_did_not_run_because_a_watched_key_changed() {
            let before = after(&[("WATCH a", ok()), ("MULTI", ok()), ("SET a 1", queued())]);
            assert_eq!(
                session_notes(&before, &arguments_or_none("EXEC"), &Reply::Null),
                ["The transaction did not run: a watched key changed."]
            );
            assert_eq!(
                session_notes(&before, &arguments_or_none("EXEC"), &Reply::Array { items: vec![ok()] }),
                Vec::<String>::new()
            );
        }

        #[test]
        fn starts_and_ends_the_watching_with_watch_and_unwatch_swapdb_does_not_change_the_database() {
            assert!(after(&[("WATCH a", ok())]).watching);
            assert!(!after(&[("WATCH a", ok()), ("UNWATCH", ok())]).watching);
            assert_eq!(after(&[("SWAPDB 0 1", ok())]).database, 0);
            assert_eq!(after(&[("select 4", ok())]).database, 4);
        }

        #[test]
        fn sets_the_database_to_the_last_queued_select_whose_own_reply_in_exec_is_ok() {
            let exec = Reply::Array { items: vec![ok(), error("ERR DB index is out of range")] };
            assert_eq!(
                after(&[("MULTI", ok()), ("SELECT 2", queued()), ("SELECT 99", queued()), ("EXEC", exec)]).database,
                2
            );
        }

        #[test]
        fn after_the_connection_closed_with_2_commands_queued_keeps_the_database_and_says_the_transaction_was_discarded()
         {
            let two = after(&[("SELECT 2", ok()), ("MULTI", ok()), ("SET a 1", queued()), ("INCR a", queued())]);
            let reopened = reopened_session(&two, Protocol::Resp3);
            assert_eq!(reopened.session, opened_session(2, Protocol::Resp3));
            assert_eq!(prompt_of(&reopened.session), "db2>");
            assert_eq!(
                reopened.notes,
                ["Connected again on db2.", "The transaction was discarded: the console's connection closed."]
            );
        }
    }
}
