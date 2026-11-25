//! The methods of MongoDB a request can name, as mongosh names them. Arguments arrive as canonical Extended JSON and
//! replies leave as canonical Extended JSON, so that every BSON type survives (R5.5). Ported from
//! `src/engines/mongodb/methods.ts` and `requests.ts`: a request that names a session runs in it, and a method that
//! no module knows fails with *Datardo cannot call … yet.*

use crate::engine::{seconds_text, within};
use crate::error::{EngineError, cancelled};
use crate::mongodb::call::{Call, array_of};
use crate::mongodb::commands::{
    aggregate_command, count_pipeline, find_command, has_write_stage, list_collections_command, list_indexes_command,
    with_count_options,
};
use crate::mongodb::ejson::{from_extended, promoted_document, to_canonical};
use crate::mongodb::forms::{document, documents};
use crate::mongodb::handles::Handles;
use crate::mongodb::unwritable::check_writable;
use crate::mongodb::{
    change_streams, collection_methods, database_methods, gridfs, index_methods, kept_cursors, sessions, writes,
};
use bson::{Bson, doc};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::json::Json;
use mongodb::Client;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How many documents a method that returns many gives at most when the request names no limit (R9.2).
pub const MOST_DOCUMENTS: usize = 1000;

/// The methods that outlive their request or wait on their own, which the request's time limit does not stop, as
/// the TypeScript driver did not give them the time limit.
const LASTING: [&str; 17] = [
    "startSession",
    "startTransaction",
    "commitTransaction",
    "abortTransaction",
    "endSession",
    "sessionInfo",
    "openCursor",
    "cursorNext",
    "cursorNextBytes",
    "cursorHasNext",
    "cursorExplain",
    "closeCursor",
    "watch",
    "openChangeStream",
    "changeStreamNext",
    "openDownload",
    "readDownload",
];

/// `find(filter, options)`: the documents.
async fn find(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let options = document(call.arg(1));
    let mut command = find_command(collection, document(call.arg(0)), &options)?;
    call.inherit_read_concern(&mut command);
    call.time_limited(&mut command);
    let criteria = call.read_criteria(&options)?;
    Ok(array_of(call.documents(command, criteria).await?))
}

/// `findOne(filter, options)`: the first document, or `null`.
async fn find_one(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let options = document(call.arg(1));
    let mut command = find_command(collection, document(call.arg(0)), &options)?;
    command.insert("limit", 1);
    command.insert("singleBatch", true);
    command.insert("batchSize", 1);
    call.inherit_read_concern(&mut command);
    call.time_limited(&mut command);
    let criteria = call.read_criteria(&options)?;
    let db = call.db.clone();
    let found = call.documents_on(&db, command, criteria, 1).await?;
    Ok(found.into_iter().next().map_or(Bson::Null, Bson::Document))
}

/// `aggregate(pipeline, options)`, on a collection or on the database: the documents.
async fn aggregate(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    let pipeline = documents(call.arg(0));
    let options = document(call.arg(1));
    let writes = has_write_stage(&pipeline);
    let target = call.collection().map_or(Bson::Int32(1), Bson::from);
    let mut command = aggregate_command(target, pipeline, &options);
    call.inherit_read_concern(&mut command);
    if writes {
        call.inherit_write_concern(&mut command);
    }
    call.time_limited(&mut command);
    let criteria = call.read_criteria(&options)?;
    Ok(array_of(call.documents(command, criteria).await?))
}

/// `countDocuments(filter, options)`: the count, `0` when nothing matches.
async fn count_documents(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let options = document(call.arg(1));
    let pipeline = count_pipeline(document(call.arg(0)), &options);
    let mut command =
        with_count_options(doc! { "aggregate": collection, "pipeline": pipeline, "cursor": {} }, &options);
    call.inherit_read_concern(&mut command);
    call.time_limited(&mut command);
    let criteria = call.read_criteria(&options)?;
    let db = call.db.clone();
    let counted = call.documents_on(&db, command, criteria, 1).await?;
    Ok(counted.into_iter().next().and_then(|each| each.get("n").cloned()).unwrap_or(Bson::Int32(0)))
}

/// `estimatedDocumentCount(options)`: the count of the collection's metadata.
async fn estimated_count(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let options = document(call.arg(0));
    let mut command = with_count_options(doc! { "count": collection }, &options);
    command.remove("hint");
    command.remove("collation");
    call.inherit_read_concern(&mut command);
    call.time_limited(&mut command);
    let criteria = call.read_criteria(&options)?;
    let reply = call.command(command, criteria).await?;
    Ok(reply.get("n").cloned().unwrap_or(Bson::Int32(0)))
}

/// `distinct(key, filter, options)`: the values.
async fn distinct(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let key = match call.arg(0) {
        Some(Bson::String(key)) => key.clone(),
        Some(other) => to_canonical(other).to_string(),
        None => "undefined".to_owned(),
    };
    let options = document(call.arg(2));
    let command = doc! { "distinct": collection, "key": key, "query": document(call.arg(1)) };
    let mut command = with_count_options(command, &options);
    call.inherit_read_concern(&mut command);
    call.time_limited(&mut command);
    let criteria = call.read_criteria(&options)?;
    let reply = call.command(command, criteria).await?;
    Ok(reply.get("values").cloned().unwrap_or(Bson::Array(Vec::new())))
}

/// `listCollections(filter, options)`: what the server lists.
async fn list_collections(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    let options = document(call.arg(1));
    let command = list_collections_command(document(call.arg(0)), &options);
    let criteria = call.read_criteria(&options)?;
    Ok(array_of(call.documents(command, criteria).await?))
}

/// `listIndexes(options)`: the indexes of the collection.
async fn list_indexes(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let options = document(call.arg(0));
    let command = list_indexes_command(collection, &options);
    let criteria = call.read_criteria(&options)?;
    Ok(array_of(call.documents(command, criteria).await?))
}

/// The methods of `methods.ts`; none when the method is not one of them.
async fn base_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    let method = call.request.method.clone();
    if method == "runCommand" {
        let command = document(call.arg(0));
        return Some(call.command(command, None).await.map(|reply| Bson::Document(promoted_document(reply))));
    }
    if method == "aggregate" {
        return Some(aggregate(call).await);
    }
    if method == "listCollections" {
        return Some(list_collections(call).await);
    }
    let collection = call.collection()?.to_owned();
    Some(match method.as_str() {
        "find" => find(call, &collection).await,
        "findOne" => find_one(call, &collection).await,
        "countDocuments" => count_documents(call, &collection).await,
        "estimatedDocumentCount" => estimated_count(call, &collection).await,
        "distinct" => distinct(call, &collection).await,
        "listIndexes" => list_indexes(call, &collection).await,
        _ => return None,
    })
}

/// Carries out the method of a call, trying each module in turn.
async fn dispatch(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    if let Some(reply) = sessions::session_method(call).await {
        return reply;
    }
    if let Some(reply) = kept_cursors::kept_cursor_method(call).await {
        return reply;
    }
    if let Some(reply) = change_streams::change_stream_method(call).await {
        return reply;
    }
    if let Some(reply) = gridfs::grid_fs_method(call).await {
        return reply;
    }
    if let Some(reply) = writes::write_method(call).await {
        return reply;
    }
    if let Some(reply) = collection_methods::collection_method(call).await {
        return reply;
    }
    if let Some(reply) = index_methods::index_method(call).await {
        return reply;
    }
    if let Some(reply) = database_methods::database_method(call).await {
        return reply;
    }
    if let Some(reply) = base_method(call).await {
        return reply;
    }
    Err(EngineError::new(format!("Datardo cannot call {} on MongoDB yet.", call.request.method)))
}

/// Carries out a request and gives its reply as canonical Extended JSON. A request that names a session runs in it;
/// the time limit stops a request that takes longer, unless the method waits on its own.
///
/// # Errors
/// The server's error, a refusal of the engine, or *Cancelled.*; not yet masked.
pub(crate) async fn carry_out(
    client: &Client,
    handles: &Handles,
    request: &MongoRequest,
    cancel: &CancellationToken,
) -> Result<Json, EngineError> {
    check_writable(&request.method, &request.arguments)?;
    let args = request.arguments.iter().map(from_extended).collect::<Result<Vec<_>, _>>()?;
    let shared_session = match &request.session {
        Some(id) => Some(handles.session(Some(&Bson::String(id.clone())))?),
        None => None,
    };
    let limit = request.limit.and_then(|limit| usize::try_from(limit).ok()).unwrap_or(MOST_DOCUMENTS);
    let work = async {
        let session = match &shared_session {
            Some(shared) => Some(std::sync::Arc::clone(shared).lock_owned().await),
            None => None,
        };
        let mut call = Call {
            client,
            db: client.database(&request.database),
            request,
            args,
            handles,
            limit,
            shared_session: shared_session.clone(),
            session,
            cancel,
        };
        dispatch(&mut call).await
    };
    let limit_ms = request.time_limit_ms.filter(|ms| *ms > 0 && !LASTING.contains(&request.method.as_str()));
    let late =
        || EngineError::new(format!("The operation timed out after {} seconds.", seconds_text(limit_ms.unwrap_or(0))));
    // The server's own `MaxTimeMSExpired` comes first when it can: the driver waited a little longer than the server.
    let limited = within(limit_ms.map(|ms| Duration::from_millis(ms + 250)), late, work);
    // The method is polled first, so that one that keeps something closes it when cancelled.
    let reply = tokio::select! {
        biased;
        reply = limited => reply?,
        () = cancel.cancelled() => return Err(cancelled()),
    };
    Ok(to_canonical(&reply))
}
