//! Ported from `src/features/oplog/reads/documents.ts`
//! The reads of `oplog.publish` (its **Reads** line, with no card of its own): the documents by `_id` after an update
//! whose fields aren't known, and the `_id`s still there after a delete that deleted fewer documents than it matched.
//! Both are plain engine requests, in batches of 1,000.

use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The identifier of the read of the documents by `_id`.
pub const DOCUMENTS_READ: &str = "oplog.read-documents";

/// The `_id`s are read in batches of 1,000.
pub const ID_BATCH: usize = 1000;

/// How long each read may take, in milliseconds (R9.2; Datardo's choice).
pub const READ_TIME_LIMIT_MS: u64 = 30_000;

/// What the read is asked: the collection, the `_id`s, and whether only the `_id`s are wanted.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentsArgs {
    /// The MongoDB connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The `_id`s, as canonical Extended JSON.
    pub ids: Vec<Json>,
    /// Whether only the `_id`s are wanted.
    pub only_ids: bool,
}

fn args_of(args: &Json) -> DocumentsArgs {
    let fields = args.as_object();
    let text =
        |name: &str| fields.and_then(|fields| fields.get(name)).and_then(Json::as_str).unwrap_or_default().to_owned();
    DocumentsArgs {
        connection: text("connection"),
        database: text("database"),
        collection: text("collection"),
        ids: fields.and_then(|fields| fields.get("ids")).and_then(Json::as_array).cloned().unwrap_or_default(),
        only_ids: fields.and_then(|fields| fields.get("onlyIds")) == Some(&Json::Bool(true)),
    }
}

/// `db.orders.find({ _id: { $in: [<1,000 ids>] } })`, with `{ _id: 1 }` when only the `_id`s are wanted.
#[must_use]
pub fn document_requests(args: &DocumentsArgs) -> Vec<ConnectionRequest> {
    args.ids
        .chunks(ID_BATCH)
        .map(|batch| {
            let filter = json!({ "_id": { "$in": batch } });
            let arguments =
                if args.only_ids { vec![filter, json!({ "projection": { "_id": 1 } })] } else { vec![filter] };
            ConnectionRequest {
                connection: ConnectionId::from(args.connection.as_str()),
                request: EngineRequest::Mongodb(MongoRequest {
                    database: args.database.clone(),
                    collection: Some(args.collection.clone()),
                    method: "find".to_owned(),
                    arguments,
                    limit: None,
                    time_limit_ms: Some(READ_TIME_LIMIT_MS),
                    session: None,
                }),
            }
        })
        .collect()
}

/// The read: one request per batch.
///
/// # Errors
/// Never: the read always has requests to send, none when there is no `_id`.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::Engine { requests: document_requests(&args_of(args)), failed_requests: None }))
}

/// The documents of every batch, in order.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let documents: Vec<Json> =
        replies.iter().filter_map(|reply| reply.to_json().as_array().cloned()).flatten().collect();
    Ok(Json::Array(documents))
}
