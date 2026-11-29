//! What `transfer.paste` and `transfer.move` read before they plan: the collections and views of the copied database
//! and of the destination database (`transfer.paste:list`), then the indexes and the count of each collection pasted
//! (`transfer.paste:read`).

use crate::transfer::copy_collection::COUNT_TIME_LIMIT_MS;
use crate::transfer::types::JsonDocument;
use crate::tree::types::{arg, failure_of, number_of, text_arg};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, js_number, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

/// A collection or view of a database, as `listCollections` gives it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Listed {
    /// Its name.
    pub name: String,
    /// `collection`, `view` or `timeseries`.
    #[serde(rename = "type")]
    pub type_: String,
    /// Its options, a view's definition among them.
    #[serde(default)]
    pub options: JsonDocument,
}

/// The collections and views of both databases.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct BothListed {
    /// Those of the copied database, without the `system.` ones.
    pub sources: Vec<Listed>,
    /// Those of the destination database.
    pub existing: Vec<Listed>,
}

/// The indexes and the count of a collection pasted.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Details {
    /// Its indexes.
    pub indexes: Vec<JsonDocument>,
    /// Its documents, estimated.
    pub count: f64,
}

fn mongo(database: &str, collection: Option<&str>, method: &str, arguments: Vec<Json>) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: collection.map(str::to_owned),
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: Some(COUNT_TIME_LIMIT_MS),
        session: None,
    }
}

fn on(connection: &str, request: MongoRequest) -> ConnectionRequest {
    ConnectionRequest { connection: ConnectionId::from(connection), request: EngineRequest::Mongodb(request) }
}

fn place_of(args: &Json, name: &str) -> (String, String) {
    let place = arg(args, name).cloned().unwrap_or(Json::Null);
    (text_arg(&place, "connection", ""), text_arg(&place, "database", ""))
}

fn list_request(_context: &datardo_shared::feature::Context, args: &Json) -> Decided<ReadStart> {
    let requests = ["source", "destination"]
        .iter()
        .map(|name| {
            let (connection, database) = place_of(args, name);
            on(&connection, mongo(&database, None, "listCollections", vec![json!({}), json!({})]))
        })
        .collect();
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

fn checked(reply: &Json) -> Result<&Json, Failure> {
    match failure_of(reply) {
        Some(failure) => Err(Failure::new(failure)),
        None => Ok(reply),
    }
}

fn listed_of(reply: &Json) -> Vec<Listed> {
    let entries = reply.as_array().cloned().unwrap_or_default();
    let mut listed: Vec<Listed> = entries
        .iter()
        .filter_map(|entry| {
            let name = entry.get("name")?.as_str()?.to_owned();
            let type_ = entry.get("type").and_then(Json::as_str).unwrap_or("collection").to_owned();
            let options = entry.get("options").and_then(Json::as_object).cloned().unwrap_or_default();
            Some(Listed { name, type_, options })
        })
        .collect();
    listed.sort_by(|a, b| a.name.cmp(&b.name));
    listed
}

fn list_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    let source = checked(replies.first().unwrap_or(&Json::Null))?;
    let destination = checked(replies.get(1).unwrap_or(&Json::Null))?;
    let sources = listed_of(source).into_iter().filter(|each| !each.name.starts_with("system.")).collect();
    Ok(to_json(&BothListed { sources, existing: listed_of(destination) }))
}

/// `transfer.paste:list`: `listCollections` of the copied database and of the destination database.
pub const LIST_READ: ReadFeature =
    ReadFeature { id: "transfer.paste:list", request: list_request, parse: list_parse, after: None };

fn names_of(args: &Json) -> Vec<String> {
    arg(args, "collections")
        .and_then(Json::as_array)
        .map(|names| names.iter().filter_map(Json::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn details_request(_context: &datardo_shared::feature::Context, args: &Json) -> Decided<ReadStart> {
    let connection = text_arg(args, "connection", "");
    let database = text_arg(args, "database", "");
    let requests = names_of(args)
        .iter()
        .flat_map(|name| {
            [
                on(
                    &connection,
                    MongoRequest { limit: Some(1000), ..mongo(&database, Some(name), "listIndexes", vec![]) },
                ),
                on(&connection, mongo(&database, Some(name), "estimatedDocumentCount", vec![])),
            ]
        })
        .collect();
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

fn details_parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    let mut details = BTreeMap::new();
    for (at, name) in names_of(args).into_iter().enumerate() {
        let indexes = checked(replies.get(at * 2).unwrap_or(&Json::Null))?;
        let count = checked(replies.get(at * 2 + 1).unwrap_or(&Json::Null))?;
        let indexes = indexes.as_array().map(|all| all.iter().filter_map(|each| each.as_object().cloned()).collect());
        let count = number_of(count).unwrap_or(0.0);
        details.insert(
            name,
            json!({ "indexes": indexes.unwrap_or_else(Vec::<JsonDocument>::new), "count": js_number(count) }),
        );
    }
    Ok(to_json(&details))
}

/// `transfer.paste:read`: the indexes and the estimated count of each collection pasted.
pub const DETAILS_READ: ReadFeature =
    ReadFeature { id: "transfer.paste:read", request: details_request, parse: details_parse, after: None };
