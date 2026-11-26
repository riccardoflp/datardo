//! Ported from `src/features/manage/reads/index-names.ts`
//! The indexes of a collection, for the text of the confirmation of `manage.drop-collection`: `db.orders.getIndexes()`.
//! A read of its own, named as a variant of the feature that reads it, because the card wants the number left out of
//! the text when the read fails, where `index.list` (M22) ends the read on a failure of `getIndexes`.

use crate::manage::types::{as_document, mongo_request};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde_json::json;

/// How long the server may take, in ms (Datardo's choice, as the tree's counts).
pub const INDEX_NAMES_TIME_LIMIT_MS: u64 = 5000;

/// How many indexes are read at most (MongoDB allows 64 a collection).
pub const MOST_INDEXES: u64 = 1000;

/// The identifier the runner knows this read by.
pub const INDEX_NAMES_READ: &str = "manage.drop-collection:indexes";

fn text_of<'a>(args: &'a Json, name: &str) -> &'a str {
    as_document(Some(args)).and_then(|args| args.get(name)).and_then(Json::as_str).unwrap_or("")
}

/// The request for `{ connection, database, collection }`; a failure is given to [`parse`].
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    let mut request = mongo_request(text_of(args, "database"), Some(text_of(args, "collection")), "getIndexes", vec![]);
    request.limit = Some(MOST_INDEXES);
    request.time_limit_ms = Some(INDEX_NAMES_TIME_LIMIT_MS);
    ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_of(args, "connection")),
            request: EngineRequest::Mongodb(request),
        }],
        // A failure leaves the number out of the confirmation: the drop goes on.
        failed_requests: Some(FailedRequests::AreReplies),
    }
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

fn is_error(reply: &Json) -> bool {
    as_document(Some(reply)).is_some_and(|reply| reply.get("kind").and_then(Json::as_str) == Some("error"))
}

/// `{ indexes }`, the indexes listed; `{ kind: 'error', message }` when the server refused.
#[must_use]
pub fn parse(replies: &[Reply]) -> Json {
    match replies.first().map(Reply::to_json) {
        Some(Json::Array(listed)) => {
            let indexes: Vec<Json> = listed.into_iter().filter(|each| as_document(Some(each)).is_some()).collect();
            json!({ "indexes": indexes })
        }
        Some(reply) if is_error(&reply) => reply,
        _ => json!({ "kind": "error", "message": "No list of indexes." }),
    }
}

fn parse_json(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(parse(replies))
}

/// The read, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: INDEX_NAMES_READ, request: start, parse: parse_json, after: None };
