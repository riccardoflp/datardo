//! Ported from `src/main/playground/sessions.ts`
//!
//! The sessions and transactions of a run, as the core carries them out (`playground.sessions`): the driver's sessions
//! are kept by the engine, and the book of the run says which are open, which have a transaction, and the writes each
//! transaction keeps for redis-oplog until its commit. When the run ends, fails or is stopped, what is still open is
//! closed, and the notes say so.

use super::cursors::close_cursor;
use super::run_context::{CallError, ENDED_SESSION, RunContext, database_request, send, send_with};
use crate::stores::lock;
use datardo_features::playground::runtime::calls::PlaygroundCall;
use datardo_features::playground::sessions::book::{
    CloseReason, aborted, closed, committed, ended, started, transaction_started,
};
use datardo_features::playground::sessions::{SessionRuntime, SessionStart, session, transaction_options};
use datardo_runner::ports::CancellationToken;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::json::Json;
use serde_json::json;
use std::time::Duration;

/// How long closing what a run left open may take, after the run.
const CLOSING: Duration = Duration::from_secs(10);

/// A request about a session, on the run's database.
fn session_request(context: &RunContext, method: &str, arguments: Vec<Json>) -> MongoRequest {
    database_request(&context.run.database, method, arguments)
}

/// `startSession(options)`: the session's number in the run, and its id.
async fn start_session(context: &RunContext, call: &PlaygroundCall) -> Result<Json, CallError> {
    let start = session(SessionRuntime { cancelled: context.book().cancelled }, call.arguments.first());
    let options = match start {
        SessionStart::Refused { message } => return Err(CallError::new(message)),
        SessionStart::Start { options } => options,
    };
    let reply = send(context, session_request(context, "startSession", vec![options])).await?;
    let Some(engine_session) = reply.get("session").and_then(Json::as_str).map(str::to_owned) else {
        return Err(CallError::new("The session could not be started."));
    };
    let next = started(&context.book());
    context.set_book(next.book);
    lock(&context.sessions).insert(next.id, engine_session);
    // `reply.id ?? null`.
    let id = reply.get("id").cloned().unwrap_or(Json::Null);
    Ok(json!({ "number": next.id, "id": id }))
}

/// `commitTransaction()`: its writes are published once it has committed.
async fn commit(context: &RunContext, number: u64, engine_session: String) -> Result<Json, CallError> {
    match send(context, session_request(context, "commitTransaction", vec![Json::from(engine_session)])).await {
        Ok(reply) => {
            let done = committed(&context.book(), number);
            context.set_book(done.book);
            context.publishing.publish(done.publish);
            Ok(reply)
        }
        Err(error) => {
            // A commit whose outcome is unknown is tried again by `withTransaction`: its writes wait for that commit.
            if !error.has_label("UnknownTransactionCommitResult") {
                context.set_book(aborted(&context.book(), number));
            }
            Err(error)
        }
    }
}

/// Answers `startSession`, and a method of a session: its transactions, its end, what the driver knows of it.
pub(crate) async fn session_call(context: &RunContext, call: &PlaygroundCall) -> Result<Json, CallError> {
    if call.method == "startSession" {
        return start_session(context, call).await;
    }
    let found = call.session.and_then(|number| lock(&context.sessions).get(&number).cloned().map(|id| (number, id)));
    let Some((number, engine_session)) = found else {
        return Err(CallError::new(ENDED_SESSION));
    };
    let session_json = Json::from(engine_session.clone());
    match call.method.as_str() {
        "startTransaction" => {
            let options = Json::Object(transaction_options(call.arguments.first()));
            let reply =
                send(context, session_request(context, "startTransaction", vec![session_json, options])).await?;
            context.set_book(transaction_started(&context.book(), number));
            Ok(reply)
        }
        "commitTransaction" => commit(context, number, engine_session).await,
        "abortTransaction" => {
            let reply = send(context, session_request(context, "abortTransaction", vec![session_json])).await?;
            context.set_book(aborted(&context.book(), number));
            Ok(reply)
        }
        "endSession" => {
            context.set_book(ended(&context.book(), number));
            lock(&context.sessions).remove(&number);
            send(context, session_request(context, "endSession", vec![session_json])).await
        }
        "sessionInfo" => send(context, session_request(context, "sessionInfo", vec![session_json])).await,
        _ => Err(CallError::new(format!("session.{}() is not available", call.method))),
    }
}

/// Aborts the transaction of a session when it has one, then ends the session.
async fn end_one(context: &RunContext, engine_session: String, abort: bool, cancel: &CancellationToken) {
    if abort {
        // endSession aborts a transaction still open all the same.
        let request = session_request(context, "abortTransaction", vec![Json::from(engine_session.clone())]);
        let _ = send_with(context, request, cancel).await;
    }
    let _ = send_with(context, session_request(context, "endSession", vec![Json::from(engine_session)]), cancel).await;
}

/// Closes what the run left open: its cursors, its transactions (aborted, never committed) and its sessions. Gives the
/// notes the output ends with. What fails to close is closed by the server in time: the notes say what was done.
pub(crate) async fn close_run(context: &RunContext, reason: CloseReason) -> Vec<String> {
    let cancel = CancellationToken::new();
    let closing = closed(&context.book(), reason);
    context.set_book(closing.book);
    let cursors: Vec<u64> = lock(&context.cursors).keys().copied().collect();
    let sessions: Vec<(String, bool)> = closing
        .end
        .iter()
        .filter_map(|number| {
            let engine_session = lock(&context.sessions).remove(number)?;
            Some((engine_session, closing.abort.contains(number)))
        })
        .collect();
    let closing_cursors = futures_util::future::join_all(cursors.into_iter().map(|number| {
        let cancel = cancel.clone();
        async move {
            let _ = close_cursor(context, number, &cancel).await;
        }
    }));
    let ending_sessions = futures_util::future::join_all(
        sessions.into_iter().map(|(engine_session, abort)| end_one(context, engine_session, abort, &cancel)),
    );
    // A cursor or a session that could not be closed is closed by the server on its own (10 and 30 minutes idle).
    if tokio::time::timeout(CLOSING, futures_util::future::join(closing_cursors, ending_sessions)).await.is_err() {
        cancel.cancel();
    }
    closing.notes
}
