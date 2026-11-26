//! Ported from `src/main/playground/run-context.ts`
//!
//! What the core keeps of a run while it answers the calls of its script (`playground.run`): the runner and its ports,
//! the run, its connection as the check of `playground.writes` reads it, what stops it, the book of its sessions
//! (`playground.sessions`), the driver's sessions and cursors it opened, by their number in the run, and the queue
//! its writes are published from for redis-oplog, one after the other.

use super::publish::Publisher;
use crate::stores::lock;
use datardo_features::playground::sessions::book::{SessionBook, empty_book};
use datardo_features::playground::writes::WriteConnection;
use datardo_runner::ports::{CancellationToken, EngineReply};
use datardo_runner::{Runner, Thrown};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::json::Json;
use datardo_shared::state::playgrounds::PlaygroundRun;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The run being answered.
pub(crate) struct RunContext {
    /// The runner, with its ports.
    pub runner: Arc<Runner>,
    /// The run.
    pub run: PlaygroundRun,
    /// Its connection, as the check of `playground.writes` reads it.
    pub connection: WriteConnection,
    /// Cancelled when the run is stopped: what is being sent is no longer waited for.
    pub cancel: CancellationToken,
    /// The book of its sessions.
    pub book: Mutex<SessionBook>,
    /// The engine's identifier of each session of the run, by its number.
    pub sessions: Mutex<HashMap<u64, String>>,
    /// The engine's identifier of each cursor of the run kept open between reads, by its number.
    pub cursors: Mutex<HashMap<u64, String>>,
    /// The publishing of the run's writes for redis-oplog, one after the other so that they go out in order.
    pub publishing: Publisher,
}

impl RunContext {
    /// A new run's context, with no session and no cursor.
    pub fn new(
        runner: Arc<Runner>,
        run: PlaygroundRun,
        connection: WriteConnection,
        cancel: CancellationToken,
    ) -> Self {
        let publishing = Publisher::start(Arc::clone(&runner), run.connection.clone());
        Self {
            runner,
            run,
            connection,
            cancel,
            book: Mutex::new(empty_book()),
            sessions: Mutex::new(HashMap::new()),
            cursors: Mutex::new(HashMap::new()),
            publishing,
        }
    }

    /// The book of the sessions as it is now.
    pub fn book(&self) -> SessionBook {
        lock(&self.book).clone()
    }

    /// Changes the book of the sessions.
    pub fn set_book(&self, book: SessionBook) {
        *lock(&self.book) = book;
    }
}

/// The error a call throws in the script: its message, without secrets, and the server's labels.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct CallError {
    /// What the script is told.
    pub message: String,
    /// The server's error labels: `TransientTransactionError`, `UnknownTransactionCommitResult`.
    pub labels: Vec<String>,
}

impl CallError {
    /// An error with what the script is told, and no label.
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), labels: Vec::new() }
    }

    /// Whether the server gave the error this label.
    pub fn has_label(&self, label: &str) -> bool {
        self.labels.iter().any(|each| each == label)
    }
}

/// An error of a call as the script gets it: the engine's message (which holds no secret) and labels.
pub(crate) fn call_error(thrown: &Thrown) -> CallError {
    let labels = thrown
        .field("labels")
        .and_then(Json::as_array)
        .map(|all| all.iter().filter_map(Json::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    CallError { message: thrown.text(), labels }
}

/// A reply of the engines as the JSON the script is given.
pub(crate) fn reply_json(reply: EngineReply) -> Json {
    match reply {
        EngineReply::Mongo(json) => json,
        other => other.to_json(),
    }
}

/// Sends one request on the run's connection, as the engine gives it back: its reply, or what it threw.
pub(crate) async fn sent(
    context: &RunContext,
    request: MongoRequest,
    cancel: &CancellationToken,
) -> Result<Json, Thrown> {
    let request =
        ConnectionRequest { connection: context.run.connection.clone(), request: EngineRequest::Mongodb(request) };
    context.runner.ports().engines.send(&request, cancel).await.map(reply_json)
}

/// Sends one request on the run's connection; what fails is a [`CallError`].
pub(crate) async fn send(context: &RunContext, request: MongoRequest) -> Result<Json, CallError> {
    send_with(context, request, &context.cancel).await
}

/// Sends one request on the run's connection with its own cancel: what closes the run after it was stopped.
pub(crate) async fn send_with(
    context: &RunContext,
    request: MongoRequest,
    cancel: &CancellationToken,
) -> Result<Json, CallError> {
    sent(context, request, cancel).await.map_err(|thrown| call_error(&thrown))
}

/// The engine's identifier of a session of the run, for a call made in it; none outside a session.
pub(crate) fn session_of(context: &RunContext, number: Option<u64>) -> Result<Option<String>, CallError> {
    let Some(number) = number else { return Ok(None) };
    // The driver's own words for a session used after `endSession()`.
    lock(&context.sessions).get(&number).cloned().map(Some).ok_or_else(|| CallError::new(ENDED_SESSION))
}

/// The driver's words for a session used after `endSession()`.
pub(crate) const ENDED_SESSION: &str = "Cannot use a session that has ended";

/// A request on a database of the run, with no collection and no session.
pub(crate) fn database_request(database: &str, method: &str, arguments: Vec<Json>) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    mod the_errors_of_the_calls {
        use super::*;

        #[test]
        fn keep_the_message_and_the_labels_of_the_engine() {
            let thrown = Thrown::Error(json!({
                "name": "MongoServerError", "message": "WriteConflict", "labels": ["TransientTransactionError"]
            }));
            let error = call_error(&thrown);
            assert_eq!(error.message, "WriteConflict");
            assert!(error.has_label("TransientTransactionError"));
            assert!(!error.has_label("UnknownTransactionCommitResult"));
        }

        #[test]
        fn have_no_label_when_the_engine_gave_none() {
            assert_eq!(call_error(&Thrown::message("refused")), CallError::new("refused"));
        }
    }
}
