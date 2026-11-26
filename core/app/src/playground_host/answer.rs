//! Ported from `src/main/playground/answer.ts`
//!
//! The answer of the core to each call of a script (`playground.run`, step 3): the check of `playground.writes` first,
//! made here on every call so that no code of the script can go around it; then the call refused, asked about (a
//! drop), read from a cursor, carried out on a session, written and published, or sent.

use super::cursors::cursor_call;
use super::drops::drop_call;
use super::publish::published_write;
use super::run_context::{CallError, RunContext, send, session_of};
use super::sessions::session_call;
use datardo_features::playground::runtime::calls::{PlaygroundCall, Receiver};
use datardo_features::playground::sessions::with_replica_set_hint;
use datardo_features::playground::writes::{WriteCheck, write_check};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::json::Json;

async fn answered(context: &RunContext, call: &PlaygroundCall) -> Result<Json, CallError> {
    let check = write_check(call, &context.connection);
    if let WriteCheck::Refuse { message } = check {
        return Err(CallError::new(message));
    }
    if call.on == Receiver::Cursor {
        return cursor_call(context, call).await;
    }
    if call.on == Receiver::Session || (call.on == Receiver::Mongo && call.method == "startSession") {
        return session_call(context, call).await;
    }
    let in_session = |request: MongoRequest| -> Result<MongoRequest, CallError> {
        Ok(MongoRequest { session: session_of(context, call.session)?, ..request })
    };
    match check {
        WriteCheck::Ask { drop, request } => {
            drop_call(context, &drop, in_session(request)?, &call.script_database).await
        }
        WriteCheck::Send { request, publish: Some(write) } => {
            published_write(context, in_session(request)?, &write).await
        }
        WriteCheck::Send { request, publish: None } => send(context, in_session(request)?).await,
        WriteCheck::Refuse { message } => Err(CallError::new(message)),
    }
}

/// Answers one call of the script: its reply as canonical Extended JSON, or a [`CallError`] that the script gets as
/// its error, the sentence about replica sets added to the server's refusal of a transaction.
pub(crate) async fn answer_call(context: &RunContext, call: &PlaygroundCall) -> Result<Json, CallError> {
    answered(context, call)
        .await
        .map_err(|failed| CallError { message: with_replica_set_hint(&failed.message), labels: failed.labels })
}
