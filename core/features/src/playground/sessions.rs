//! Ported from `src/features/playground/sessions.ts`
//! Feature: playground.sessions
//!
//! A script starts sessions and transactions as in mongosh, and what it leaves open is closed for it. The process of a
//! run asks for each session with [`session`]; the core keeps the driver's sessions and, with the book of [`book`],
//! the writes of each transaction that wait for its commit, and the notes of what was closed at the end. Ported from
//! Mongoster's `src/playground/shell.ts` (`ShellSession`, `Shell.startSession`, `Shell.closeSessions`,
//! `transactionOptions`).
//!
//! The TypeScript re-exports the book of [`book`]; it is used from there.

pub mod book;

use super::text::sessions as text_sessions;
use super::types::json_object;
use crate::query::mongosh::ejson::js_entries;
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};

/// What [`session`] needs to know of the run: whether it was stopped, after which no session starts.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SessionRuntime {
    /// Whether the run was stopped.
    pub cancelled: bool,
}

/// A session to start, with the options the driver takes, or the error the script gets.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SessionStart {
    /// The session starts with these options.
    Start {
        /// The options.
        options: Json,
    },
    /// The script gets this error.
    Refused {
        /// The error.
        message: String,
    },
}

/// The value as an object, its keys in JavaScript's order; empty when it is not one.
fn object_of(value: Option<&Json>) -> JsonObject {
    json_object(value)
        .map(|object| js_entries(object).into_iter().map(|(key, item)| (key.clone(), item.clone())).collect())
        .unwrap_or_default()
}

/// A read preference as a mode (`"secondary"`), or as `{ mode, tags, maxStalenessSeconds }`, as one object.
#[must_use]
pub fn read_preference_of(value: Option<&Json>) -> Option<Json> {
    if let Some(Json::String(mode)) = value {
        let mut preference = JsonObject::new();
        preference.insert("mode".to_owned(), Json::String(mode.clone()));
        return Some(Json::Object(preference));
    }
    let given = object_of(value);
    let mode = given.get("mode").filter(|mode| mode.is_string())?;
    let mut preference = JsonObject::new();
    preference.insert("mode".to_owned(), mode.clone());
    for key in ["tags", "maxStalenessSeconds"] {
        if let Some(item) = given.get(key) {
            preference.insert(key.to_owned(), item.clone());
        }
    }
    Some(Json::Object(preference))
}

/// The options of a transaction as the driver takes them, from mongosh's (`startTransaction`, `withTransaction`).
#[must_use]
pub fn transaction_options(value: Option<&Json>) -> JsonObject {
    let mut options = object_of(value);
    let read_preference = options.shift_remove("readPreference");
    if let Some(preference) = read_preference_of(read_preference.as_ref()) {
        options.insert("readPreference".to_owned(), preference);
    }
    options
}

/// Feature: playground.sessions — `db.getMongo().startSession(options)`: the options the driver starts the session
/// with. Its `readConcern`, `writeConcern` and `readPreference`, and those of `defaultTransactionOptions`, are the
/// defaults of its transactions. After a stop the script can start no session: *The run was cancelled.*
#[must_use]
pub fn session(runtime: SessionRuntime, options: Option<&Json>) -> SessionStart {
    if runtime.cancelled {
        return SessionStart::Refused { message: text_sessions::CANCELLED.to_owned() };
    }
    let mut rest = object_of(options);
    let read_concern = rest.shift_remove("readConcern");
    let write_concern = rest.shift_remove("writeConcern");
    let read_preference = rest.shift_remove("readPreference");
    let default_transaction_options = rest.shift_remove("defaultTransactionOptions");
    let mut defaults = object_of(default_transaction_options.as_ref());
    for (key, item) in
        [("readConcern", read_concern), ("writeConcern", write_concern), ("readPreference", read_preference)]
    {
        if let Some(item) = item {
            defaults.insert(key.to_owned(), item);
        }
    }
    rest.insert(
        "defaultTransactionOptions".to_owned(),
        Json::Object(transaction_options(Some(&Json::Object(defaults)))),
    );
    SessionStart::Start { options: Json::Object(rest) }
}

/// The error of `session.getDatabase(name)` with a name that is not a string; nothing when it is one.
#[must_use]
pub fn database_name_problem(name: Option<&Json>) -> Option<String> {
    match name {
        Some(Json::String(name)) if !name.is_empty() => None,
        _ => Some(text_sessions::DATABASE_NAME.to_owned()),
    }
}

/// The error of `withTransaction(fn)` with a first argument that is not a function.
pub const CALLBACK_PROBLEM: &str = text_sessions::CALLBACK;

/// What a session shows as a result: `{ id, inTransaction, hasEnded }`.
#[must_use]
pub fn session_value(id: Json, in_transaction: bool, has_ended: bool) -> Json {
    serde_json::json!({ "id": id, "inTransaction": in_transaction, "hasEnded": has_ended })
}

/// A character as the flags `iu` of a regular expression compare it: its lower case, when that is one character
/// (`ſ` is `s`, as Unicode's simple case folding has it).
fn folded(character: char) -> char {
    if character == 'ſ' {
        return 's';
    }
    let mut lower = character.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(one), None) => one,
        _ => character,
    }
}

/// The server's message of a transaction refused by a standalone server, with the sentence about replica sets.
#[must_use]
pub fn with_replica_set_hint(message: &str) -> String {
    // `/only allowed on a replica set member or mongos|Transactions? (are|is) not supported/iu`.
    let text: String = message.chars().map(folded).collect();
    let standalone = text.contains("only allowed on a replica set member or mongos")
        || ["transactions are", "transactions is", "transaction are", "transaction is"]
            .iter()
            .any(|start| text.contains(&format!("{start} not supported")));
    if standalone { format!("{message}{}", text_sessions::REPLICA_SET) } else { message.to_owned() }
}

#[cfg(test)]
mod tests {
    mod playground_sessions {
        use super::super::book::*;
        use super::super::*;
        use crate::playground::writes::PlaygroundWrite;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn write(method: &str, session: Option<u64>) -> PlaygroundWrite {
            PlaygroundWrite {
                database: "shop".to_owned(),
                collection: if method == "insertOne" { "orders" } else { "stock" }.to_owned(),
                method: method.to_owned(),
                arguments: Vec::new(),
                session,
                learned: None,
            }
        }

        #[test]
        fn starts_a_session_with_the_defaults_of_its_transactions() {
            let options = json!({
                "causalConsistency": true,
                "readConcern": { "level": "majority" },
                "readPreference": "primary",
                "defaultTransactionOptions": { "writeConcern": { "w": "majority" } }
            });
            assert_eq!(
                to_json(&session(SessionRuntime { cancelled: false }, Some(&options))),
                json!({
                    "kind": "start",
                    "options": {
                        "causalConsistency": true,
                        "defaultTransactionOptions": {
                            "writeConcern": { "w": "majority" },
                            "readConcern": { "level": "majority" },
                            "readPreference": { "mode": "primary" }
                        }
                    }
                })
            );
        }

        #[test]
        fn takes_a_read_preference_as_a_mode_or_as_mode_tags_max_staleness_seconds() {
            let given = json!({ "readPreference": { "mode": "secondary", "tags": [{ "dc": "a" }], "maxStalenessSeconds": 90 } });
            assert_eq!(Json::Object(transaction_options(Some(&given))), given);
        }

        #[test]
        fn starts_no_session_after_a_stop() {
            assert_eq!(
                to_json(&session(SessionRuntime { cancelled: true }, None)),
                json!({ "kind": "refused", "message": "The run was cancelled." })
            );
        }

        #[test]
        fn refuses_a_database_name_that_is_not_a_string_and_a_callback_that_is_not_a_function() {
            assert_eq!(
                database_name_problem(Some(&json!(3))).as_deref(),
                Some("getDatabase(): the database name is a string")
            );
            assert_eq!(database_name_problem(Some(&json!("shop"))), None);
            assert_eq!(CALLBACK_PROBLEM, "withTransaction(): the first argument is a function");
        }

        #[test]
        fn shows_a_session_as_id_in_transaction_has_ended() {
            assert_eq!(
                session_value(json!({ "id": "x" }), false, true),
                json!({ "id": { "id": "x" }, "inTransaction": false, "hasEnded": true })
            );
        }

        #[test]
        fn publishes_the_writes_of_the_worked_example_after_the_commit_the_insert_first_and_notes_the_session() {
            let first = started(&empty_book());
            let book = transaction_started(&first.book, first.id);
            let insert = written(&book, write("insertOne", Some(first.id)));
            assert_eq!(insert.publish_now, None);
            let update = written(&insert.book, write("updateOne", Some(first.id)));
            assert_eq!(update.publish_now, None);
            let commit = committed(&update.book, first.id);
            let methods: Vec<&str> = commit.publish.iter().map(|each| each.method.as_str()).collect();
            assert_eq!(methods, ["insertOne", "updateOne"]);
            let closing = closed(&commit.book, CloseReason::End);
            assert_eq!(closing.abort, Vec::<u64>::new());
            assert_eq!(closing.end, [1]);
            assert_eq!(closing.notes, ["Note: a session left open was ended."]);
        }

        #[test]
        fn publishes_nothing_of_an_aborted_transaction_and_starts_a_retry_over() {
            let first = started(&empty_book());
            let book = written(&transaction_started(&first.book, first.id), write("insertOne", Some(first.id))).book;
            assert_eq!(committed(&aborted(&book, first.id), first.id).publish, Vec::new());
            assert_eq!(committed(&transaction_started(&book, first.id), first.id).publish, Vec::new());
        }

        #[test]
        fn publishes_a_write_out_of_a_transaction_now() {
            assert_eq!(written(&empty_book(), write("insertOne", None)).publish_now, Some(write("insertOne", None)));
        }

        #[test]
        fn aborts_a_transaction_left_open_at_the_end_of_the_script_with_its_note() {
            let first = started(&empty_book());
            let closing = closed(&transaction_started(&first.book, first.id), CloseReason::End);
            assert_eq!(closing.abort, [1]);
            assert_eq!(
                closing.notes,
                [
                    "Note: The transaction still open was aborted at the end of the script: nothing of it was committed (session.commitTransaction() commits)."
                ]
            );
        }

        #[test]
        fn counts_several_transactions_and_sessions_after_an_error_or_a_stop() {
            let mut book = empty_book();
            for _ in 0..4 {
                book = started(&book).book;
            }
            book = transaction_started(&transaction_started(&book, 1), 2);
            assert_eq!(
                closed(&book, CloseReason::Error).notes,
                [
                    "Note: The 2 transactions still open were aborted after the error: nothing of them was committed (session.commitTransaction() commits).",
                    "Note: 2 sessions left open were ended."
                ]
            );
            let stop = closed(&book, CloseReason::Cancel);
            assert!(stop.notes.first().is_some_and(|note| note.contains("because the run was cancelled")));
            assert_eq!(closed(&stop.book, CloseReason::End).notes, Vec::<String>::new());
        }

        #[test]
        fn leaves_a_session_ended_by_the_script_out_of_the_notes() {
            let first = started(&empty_book());
            assert_eq!(closed(&ended(&first.book, first.id), CloseReason::End).notes, Vec::<String>::new());
        }

        #[test]
        fn adds_the_sentence_about_replica_sets_to_the_error_of_a_standalone_server() {
            let message = "Transaction numbers are only allowed on a replica set member or mongos";
            assert_eq!(
                with_replica_set_hint(message),
                format!(
                    "{message} — transactions need a replica set or a sharded cluster (a single-node replica set is enough)."
                )
            );
            assert_eq!(with_replica_set_hint("E11000 duplicate key"), "E11000 duplicate key");
        }
    }
}
