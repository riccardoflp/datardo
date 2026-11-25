//! Sessions and transactions a client keeps for a playground (`playground.sessions`). Ported from
//! `src/engines/mongodb/sessions.ts`:
//!
//! - `startSession` `[options]` (mongosh's options: `causalConsistency`, `readConcern`, `writeConcern`,
//!   `readPreference`, `defaultTransactionOptions`) replies `{ session, id }`: the identifier that requests name in
//!   their `session` to run in it, and the server's session id (`lsid`).
//! - `startTransaction` `[session, options]`, `commitTransaction` `[session]`, `abortTransaction` `[session]` and
//!   `endSession` `[session]` reply `{ ok: 1 }`; `endSession` aborts a transaction still open and forgets the session.
//! - `sessionInfo` `[session]` replies `{ id, inTransaction, hasEnded, clusterTime, operationTime }`.
//!
//! A failed operation of a transaction carries the server's error labels (`TransientTransactionError`,
//! `UnknownTransactionCommitResult`), which say whether `withTransaction` tries again.

use crate::error::EngineError;
use crate::mongodb::call::{Call, KeptSession};
use crate::mongodb::errors::error_of;
use crate::mongodb::forms::{session_options, transaction_options};
use crate::mongodb::handles::Kept;
use bson::{Bson, doc};
use std::sync::Arc;

fn ok() -> Bson {
    Bson::Document(doc! { "ok": 1 })
}

/// Ends a session: a transaction still open is aborted first.
pub(crate) async fn end(kept: &mut KeptSession) {
    if kept.in_transaction {
        // The session ends either way: a transaction that fails to abort ends with it on the server.
        let _ = kept.session.abort_transaction().await;
        kept.in_transaction = false;
    }
}

async fn started(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    let options = session_options(call.arg(0))?;
    let session = call.client.start_session().with_options(options).await.map_err(|error| error_of(&error))?;
    let id = Bson::Document(session.id().clone());
    let kept = KeptSession { session, in_transaction: false };
    let handle = call.handles.keep(Kept::Session(Arc::new(tokio::sync::Mutex::new(kept))))?;
    Ok(Bson::Document(doc! { "session": handle, "id": id }))
}

/// Runs `work` on the session the first argument names, locked; the request's own session when it is the same.
async fn with_session<T>(
    call: &mut Call<'_>,
    work: impl AsyncFnOnce(&mut KeptSession) -> Result<T, EngineError>,
) -> Result<T, EngineError> {
    let shared = call.handles.session(call.arg(0))?;
    if call.shared_session.as_ref().is_some_and(|own| Arc::ptr_eq(own, &shared))
        && let Some(kept) = call.session.as_deref_mut()
    {
        return work(kept).await;
    }
    let mut kept = shared.lock().await;
    work(&mut kept).await
}

fn information(kept: &KeptSession) -> Bson {
    let cluster_time =
        kept.session.cluster_time().and_then(|time| bson::serialize_to_bson(time).ok()).unwrap_or(Bson::Null);
    let operation_time = kept.session.operation_time().map_or(Bson::Null, Bson::Timestamp);
    Bson::Document(doc! {
        "id": Bson::Document(kept.session.id().clone()),
        "inTransaction": kept.in_transaction,
        "hasEnded": false,
        "clusterTime": cluster_time,
        "operationTime": operation_time,
    })
}

/// Carries out a method of sessions; none when the method is not one of them.
pub(crate) async fn session_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    let reply = match call.request.method.as_str() {
        "startSession" => started(call).await,
        "startTransaction" => match transaction_options(call.arg(1)) {
            Ok(options) => {
                with_session(call, async |kept| {
                    kept.session.start_transaction().with_options(options).await.map_err(|error| error_of(&error))?;
                    kept.in_transaction = true;
                    Ok(ok())
                })
                .await
            }
            Err(error) => Err(error),
        },
        "commitTransaction" => {
            with_session(call, async |kept| {
                kept.session.commit_transaction().await.map_err(|error| error_of(&error))?;
                kept.in_transaction = false;
                Ok(ok())
            })
            .await
        }
        "abortTransaction" => {
            with_session(call, async |kept| {
                let aborted = kept.session.abort_transaction().await.map_err(|error| error_of(&error));
                kept.in_transaction = false;
                aborted.map(|()| ok())
            })
            .await
        }
        "endSession" => match call.handles.session(call.arg(0)) {
            Ok(_) => {
                let ended = with_session(call, async |kept| {
                    end(kept).await;
                    Ok(ok())
                })
                .await;
                call.handles.release(call.arg(0));
                ended
            }
            Err(error) => Err(error),
        },
        "sessionInfo" => with_session(call, async |kept| Ok(information(kept))).await,
        _ => return None,
    };
    Some(reply)
}
