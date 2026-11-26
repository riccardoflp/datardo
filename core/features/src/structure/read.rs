//! Ported from `src/features/structure/read.ts`
//! Feature: structure.read
//!
//! Reads what a database is made of, without reading any document: its collections and views with their options,
//! their indexes, their search indexes and their shard keys, reduced to what `structure.steps` compares. Started with
//! `{ connection, database }`, for each side of a comparison, both sides at the same time.
//!
//! The read goes in phases, each knowing what the one before answered. The runner (or a worker) carries it out as a
//! loop over pure functions, the replies kept in the order their requests were sent:
//!
//! 1. [`request`] gives the first two requests: `listCollections` of the database and `hello` on `admin`;
//! 2. [`next_requests`] gives what to send next, given every reply so far, and nothing once the read is complete:
//!    through a mongos, the shard keys from `config.collections` with the first indexes; the indexes of the
//!    collections that are not views, [`INDEXES_AT_ONCE`] (8) at a time; then the search indexes of the collections
//!    that are neither views nor time series, one after the other, stopping at the first that fails;
//! 3. [`read_progress`] says how many collections have their indexes read, for *left 3 of 12 collections*;
//! 4. [`parse`] turns every reply into the structure, or the message of the read that failed it.
//!
//! The replies are laid out as they were asked: `listCollections`, `hello`, `config.collections` (only through a
//! mongos), the indexes in order of name, then the search indexes in order of name. A reply is the JSON the
//! TypeScript was given ([`Reply::to_json`]): a request that failed is `{ kind: "error", message, code? }`.

use super::model::normalize::{index_definition, normalized_collection_options, search_index_definition};
use super::model::replies::{documents_of, failure_of, is_mongos, is_search_unsupported};
use super::model::values::{document_of, int};
use super::types::{
    CollectionStructure, CollectionType, DatabaseStructure, SearchIndexDefinition, SearchState, ShardKey, StructureSide,
};
use crate::nav::types::text_arg;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::locale_compare;
use datardo_shared::json::{Json, JsonObject, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;

/// How many collections have their indexes read at the same time (Mongoster's).
pub const INDEXES_AT_ONCE: usize = 8;

/// How long each request may take on the server, in milliseconds (Datardo's choice, R9.2).
pub const READ_TIME_LIMIT_MS: u64 = 30_000;

/// The most collections and indexes a cursor of the read returns (Datardo's choice, R9.2).
pub const MOST_LISTED: u64 = 10_000;

/// What the read gives: the structure, or the server's message of the read that failed it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum StructureRead {
    /// The structure.
    Structure {
        /// The structure of the database.
        structure: DatabaseStructure,
    },
    /// The read failed.
    Error {
        /// The server's message.
        message: String,
    },
}

/// One collection as `listCollections` lists it.
#[derive(Clone, PartialEq, Debug)]
struct Listed {
    name: String,
    r#type: CollectionType,
    options: Json,
}

fn side_of(args: &Json) -> StructureSide {
    StructureSide {
        connection: text_arg(args, "connection").unwrap_or_default().to_owned(),
        database: text_arg(args, "database").unwrap_or_default().to_owned(),
    }
}

/// A request of the read: `database`, `collection`, `method`, `arguments` and `limit` of [`MongoRequest`].
struct Asked<'a> {
    database: &'a str,
    collection: Option<&'a str>,
    method: &'a str,
    arguments: Vec<Json>,
    limit: Option<u64>,
}

fn mongo_request(side: &StructureSide, asked: Asked<'_>) -> ConnectionRequest {
    ConnectionRequest {
        connection: ConnectionId::from(side.connection.as_str()),
        request: EngineRequest::Mongodb(MongoRequest {
            database: asked.database.to_owned(),
            collection: asked.collection.map(str::to_owned),
            method: asked.method.to_owned(),
            arguments: asked.arguments,
            limit: asked.limit,
            time_limit_ms: Some(READ_TIME_LIMIT_MS),
            session: None,
        }),
    }
}

/// The text with the characters of a regular expression escaped, as `/[.*+?^${}()|[\]\\]/gu` with `\\$&` does.
fn escaped_pattern(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if ".*+?^${}()|[]\\".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// `db.getSiblingDB("config").collections.find({ _id: /^shop\./, dropped: { $ne: true } })`.
#[must_use]
pub fn shard_keys_request(side: &StructureSide) -> ConnectionRequest {
    let pattern = json!({ "$regularExpression": {
        "pattern": format!("^{}\\.", escaped_pattern(&side.database)),
        "options": "",
    } });
    mongo_request(
        side,
        Asked {
            database: "config",
            collection: Some("collections"),
            method: "find",
            arguments: vec![json!({ "_id": pattern, "dropped": { "$ne": true } })],
            limit: Some(MOST_LISTED),
        },
    )
}

/// `db.getCollection("orders").getIndexes()`, as the cursor of `listIndexes`.
#[must_use]
pub fn indexes_request(side: &StructureSide, collection: &str) -> ConnectionRequest {
    mongo_request(
        side,
        Asked {
            database: &side.database,
            collection: Some(collection),
            method: "listIndexes",
            arguments: Vec::new(),
            limit: Some(MOST_LISTED),
        },
    )
}

/// `db.getCollection("orders").getSearchIndexes()`, as the stage `$listSearchIndexes`.
#[must_use]
pub fn search_indexes_request(side: &StructureSide, collection: &str) -> ConnectionRequest {
    mongo_request(
        side,
        Asked {
            database: &side.database,
            collection: Some(collection),
            method: "aggregate",
            arguments: vec![json!([{ "$listSearchIndexes": {} }])],
            limit: Some(MOST_LISTED),
        },
    )
}

/// Feature: structure.read — the first requests: `listCollections` of the database and `hello`.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    let side = side_of(args);
    ReadRequest::Engine {
        requests: vec![
            mongo_request(
                &side,
                Asked {
                    database: &side.database,
                    collection: None,
                    method: "listCollections",
                    arguments: vec![json!({}), json!({ "nameOnly": false })],
                    limit: Some(MOST_LISTED),
                },
            ),
            mongo_request(
                &side,
                Asked {
                    database: "admin",
                    collection: None,
                    method: "runCommand",
                    arguments: vec![json!({ "hello": int(1) })],
                    limit: None,
                },
            ),
        ],
        failed_requests: None,
    }
}

fn type_of(raw: Option<&Json>) -> CollectionType {
    match raw.and_then(Json::as_str) {
        Some("view") => CollectionType::View,
        Some("timeseries") => CollectionType::Timeseries,
        _ => CollectionType::Collection,
    }
}

/// The reply at a place, or `null` for one not there (`undefined` in the TypeScript, which no reading tells apart).
fn reply_at(replies: &[Json], at: usize) -> &Json {
    static NULL: Json = Json::Null;
    replies.get(at).unwrap_or(&NULL)
}

/// The collections `listCollections` answered, without `system.` ones, sorted by name.
fn listed(reply: &Json) -> Vec<Listed> {
    let mut collections: Vec<Listed> = documents_of(reply)
        .into_iter()
        .filter_map(|each| {
            let name = each.get("name")?.as_str()?;
            (!name.starts_with("system.")).then(|| Listed {
                name: name.to_owned(),
                r#type: type_of(each.get("type")),
                options: each.get("options").cloned().unwrap_or_else(|| json!({})),
            })
        })
        .collect();
    collections.sort_by(|a, b| locale_compare(&a.name, &b.name));
    collections
}

/// Where the replies of each phase start, from the first two replies.
struct Layout {
    collections: Vec<Listed>,
    mongos: bool,
    /// The places in `collections` of those whose indexes are read: not views.
    indexed: Vec<usize>,
    indexes_at: usize,
    /// The places in `collections` of those whose search indexes are read: neither views nor time series.
    searchable: Vec<usize>,
    search_at: usize,
}

fn layout_of(replies: &[Json]) -> Layout {
    let collections = listed(reply_at(replies, 0));
    let mongos = is_mongos(reply_at(replies, 1));
    let places = |keep: fn(CollectionType) -> bool| -> Vec<usize> {
        collections.iter().enumerate().filter(|(_, each)| keep(each.r#type)).map(|(at, _)| at).collect()
    };
    let indexed = places(|r#type| r#type != CollectionType::View);
    let searchable = places(|r#type| r#type == CollectionType::Collection);
    let indexes_at = if mongos { 3 } else { 2 };
    let search_at = indexes_at + indexed.len();
    Layout { collections, mongos, indexed, indexes_at, searchable, search_at }
}

fn search_stopped(replies: &[Json], layout: &Layout) -> bool {
    replies.len() > layout.search_at && replies.last().is_some_and(|last| failure_of(last).is_some())
}

/// Feature: structure.read — what to send next, given every reply so far in the order they were asked; nothing once
/// the read is complete (or has failed).
#[must_use]
pub fn next_requests(args: &Json, replies: &[Json]) -> Vec<ConnectionRequest> {
    if replies.len() < 2 || failure_of(reply_at(replies, 0)).is_some() {
        return Vec::new();
    }
    let side = side_of(args);
    let layout = layout_of(replies);
    let index_batch = |from: usize| -> Vec<ConnectionRequest> {
        layout
            .indexed
            .iter()
            .skip(from)
            .take(INDEXES_AT_ONCE)
            .map(|at| indexes_request(&side, &layout.collections[*at].name))
            .collect()
    };
    if layout.mongos && replies.len() == 2 {
        return std::iter::once(shard_keys_request(&side)).chain(index_batch(0)).collect();
    }
    let indexes_sent = replies.len().saturating_sub(layout.indexes_at);
    if indexes_sent < layout.indexed.len() {
        let failed = replies.iter().skip(layout.indexes_at).any(|reply| failure_of(reply).is_some());
        return if failed { Vec::new() } else { index_batch(indexes_sent) };
    }
    let next = replies.len().checked_sub(layout.search_at).and_then(|sent| layout.searchable.get(sent));
    match next {
        Some(at) if !search_stopped(replies, &layout) => {
            vec![search_indexes_request(&side, &layout.collections[*at].name)]
        }
        _ => Vec::new(),
    }
}

/// How far the read of the indexes is: the collections whose indexes are read, over the collections of the database.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ReadProgress {
    /// The collections whose indexes are read, views counted.
    pub done: usize,
    /// The collections of the database.
    pub total: usize,
}

/// Feature: structure.read — the collections whose indexes are read, over the collections of the database.
#[must_use]
pub fn read_progress(replies: &[Json]) -> Option<ReadProgress> {
    if replies.len() < 2 {
        return None;
    }
    let layout = layout_of(replies);
    let indexes_read = layout.indexed.len().min(replies.len().saturating_sub(layout.indexes_at));
    let views = layout.collections.len() - layout.indexed.len();
    Some(ReadProgress { done: views + indexes_read, total: layout.collections.len() })
}

fn shard_keys_of(reply: &Json, database: &str) -> Option<HashMap<String, ShardKey>> {
    if failure_of(reply).is_some() {
        return None;
    }
    let prefix = format!("{database}.");
    let mut keys = HashMap::new();
    for each in documents_of(reply) {
        let (Some(id), Some(key)) = (each.get("_id").and_then(Json::as_str), document_of(each.get("key"))) else {
            continue;
        };
        if let Some(collection) = id.strip_prefix(&prefix) {
            let unique = (each.get("unique") == Some(&Json::Bool(true))).then_some(true);
            keys.insert(collection.to_owned(), ShardKey { key: key.clone(), unique });
        }
    }
    Some(keys)
}

fn collection_of(each: &Listed, indexes: &Json, shard_key: Option<ShardKey>) -> CollectionStructure {
    let mut definitions: Vec<_> = documents_of(indexes).iter().filter_map(index_definition).collect();
    definitions.sort_by(|a, b| locale_compare(&a.name, &b.name));
    let empty = JsonObject::new();
    let options = normalized_collection_options(each.r#type, document_of(Some(&each.options)).unwrap_or(&empty));
    CollectionStructure {
        name: each.name.clone(),
        r#type: each.r#type,
        options,
        indexes: definitions,
        search_indexes: None,
        shard_key,
    }
}

fn with_search(
    collections: Vec<CollectionStructure>,
    layout: &Layout,
    replies: &[Json],
    sharded: bool,
) -> DatabaseStructure {
    let mut found: HashMap<String, Vec<SearchIndexDefinition>> = HashMap::new();
    for (at, place) in layout.searchable.iter().enumerate() {
        let reply = reply_at(replies, layout.search_at + at);
        if let Some(failure) = failure_of(reply) {
            let (search, search_error) = if is_search_unsupported(&failure) {
                (SearchState::Unsupported, None)
            } else {
                (SearchState::Error, Some(failure.message))
            };
            return DatabaseStructure { collections, search, search_error, sharded };
        }
        let mut indexes: Vec<_> = documents_of(reply).iter().filter_map(search_index_definition).collect();
        indexes.sort_by(|a, b| locale_compare(&a.name, &b.name));
        found.insert(layout.collections[*place].name.clone(), indexes);
    }
    let searched = collections
        .into_iter()
        .map(|mut each| {
            if let Some(search_indexes) = found.remove(&each.name) {
                each.search_indexes = Some(search_indexes);
            }
            each
        })
        .collect();
    DatabaseStructure { collections: searched, search: SearchState::Ok, search_error: None, sharded }
}

/// Feature: structure.read — the structure of the database from every reply, or the message of the read that failed.
#[must_use]
pub fn parse(replies: &[Json], args: &Json) -> StructureRead {
    if let Some(listing) = failure_of(reply_at(replies, 0)) {
        return StructureRead::Error { message: listing.message };
    }
    let layout = layout_of(replies);
    let index_replies: Vec<&Json> =
        (0..layout.indexed.len()).map(|at| reply_at(replies, layout.indexes_at + at)).collect();
    if let Some(failed) = index_replies.iter().find_map(|reply| failure_of(reply)) {
        return StructureRead::Error { message: failed.message };
    }
    let mut keys = if layout.mongos { shard_keys_of(reply_at(replies, 2), &side_of(args).database) } else { None };
    let sharded = keys.is_some();
    let none = Json::Array(Vec::new());
    let collections = layout
        .collections
        .iter()
        .enumerate()
        .map(|(place, each)| {
            let indexes = layout.indexed.iter().position(|at| *at == place).map_or(&none, |at| index_replies[at]);
            let shard_key = keys.as_mut().and_then(|keys| keys.remove(&each.name));
            collection_of(each, indexes, shard_key)
        })
        .collect();
    StructureRead::Structure { structure: with_search(collections, &layout, replies, sharded) }
}

/// A collection as the TypeScript wrote it: its search indexes, added once read, after its shard key.
fn collection_json(collection: &CollectionStructure) -> Json {
    let mut written = to_json(collection);
    if let Some(fields) = written.as_object_mut()
        && fields.contains_key("shardKey")
        && let Some(search_indexes) = fields.shift_remove("searchIndexes")
    {
        fields.insert("searchIndexes".to_owned(), search_indexes);
    }
    written
}

/// What the read gives, as the JSON the TypeScript gave: the keys in the order it wrote them.
#[must_use]
pub fn read_json(read: &StructureRead) -> Json {
    let mut written = to_json(read);
    if let StructureRead::Structure { structure } = read
        && let Some(collections) = written.pointer_mut("/structure/collections")
    {
        *collections = Json::Array(structure.collections.iter().map(collection_json).collect());
    }
    written
}

/// The action of the main process that reads both sides, phase after phase (`src/main/structure-reads.ts`).
pub const READ_BOTH_ACTION: &str = "structure.read-both";

/// What the page is given: the structure of each side, or the message of the read that failed it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BothStructures {
    /// The left side.
    pub left: StructureRead,
    /// The right side.
    pub right: StructureRead,
}

fn is_both(args: &Json) -> bool {
    args.as_object().is_some_and(|args| args.contains_key("left") && args.contains_key("right"))
}

/// Feature: structure.read — as the page starts it, with `{ left, right }`: the app action that reads both sides at the
/// same time, each as a loop over [`request`], [`next_requests`] and [`parse`], saying how far each is. Started with
/// one side `{ connection, database }`, its first requests.
///
/// # Errors
/// Never: the read has no failure of its own.
pub fn page_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(if is_both(args) {
        ReadRequest::App { action: READ_BOTH_ACTION.to_owned(), args: args.clone() }
    } else {
        request(context, args)
    }))
}

/// Feature: structure.read — what the main process read of both sides, or the structure of one side.
///
/// # Errors
/// Never: a reply that is not what was asked is read as no structure.
pub fn page_parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    if is_both(args) {
        return Ok(replies.first().map_or(Json::Null, Reply::to_json));
    }
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(read_json(&parse(&replies, args)))
}

/// The feature, as the runner starts it.
pub const READ: ReadFeature =
    ReadFeature { id: "structure.read", request: page_request, parse: page_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::structure::testing::{context_with, dev_shop, int, prod_shop};

    fn args() -> Json {
        json!({ "connection": "c-dev", "database": "shop" })
    }

    fn mongo(each: &ConnectionRequest) -> &MongoRequest {
        match &each.request {
            EngineRequest::Mongodb(request) => request,
            EngineRequest::Redis(_) => panic!("Expected a MongoDB request."),
        }
    }

    /// What a request asks: `listCollections`, `hello`, `config`, `listIndexes orders`, `search orders`.
    fn asked(each: &ConnectionRequest) -> String {
        let sent = mongo(each);
        let collection = sent.collection.clone().unwrap_or_default();
        if sent.method == "runCommand" {
            return "hello".to_owned();
        }
        if sent.database == "config" {
            return "config".to_owned();
        }
        if sent.method == "aggregate" {
            return format!("search {collection}");
        }
        if sent.method == "listIndexes" { format!("listIndexes {collection}") } else { sent.method.clone() }
    }

    /// A server that answers each request with `answer`, read as the runner does; every batch, and every reply.
    fn read_with(answer: impl Fn(&str) -> Json) -> (Vec<Vec<String>>, Vec<Json>) {
        let ReadRequest::Engine { requests, .. } = request(&context_with("structure.read", None), &args()) else {
            panic!("Expected engine requests.");
        };
        let mut batches: Vec<Vec<String>> = Vec::new();
        let mut replies: Vec<Json> = Vec::new();
        let mut batch = requests;
        while !batch.is_empty() {
            let names: Vec<String> = batch.iter().map(asked).collect();
            replies.extend(names.iter().map(|name| answer(name)));
            batches.push(names);
            batch = next_requests(&args(), &replies);
        }
        (batches, replies)
    }

    fn listing(collections: &[(&str, &str)]) -> Json {
        Json::Array(
            collections.iter().map(|(name, r#type)| json!({ "name": name, "type": r#type, "options": {} })).collect(),
        )
    }

    fn named(names: &[String]) -> Json {
        Json::Array(names.iter().map(|name| json!({ "name": name, "type": "collection", "options": {} })).collect())
    }

    fn id_index() -> Json {
        json!({ "v": int(2), "key": { "_id": int(1) }, "name": "_id_" })
    }

    fn no_search() -> Json {
        json!({ "kind": "error", "message": "Unrecognized pipeline stage name: '$listSearchIndexes'", "code": 40324 })
    }

    fn structure_of(read: StructureRead) -> DatabaseStructure {
        match read {
            StructureRead::Structure { structure } => structure,
            StructureRead::Error { message } => panic!("{message}"),
        }
    }

    fn flat(batches: &[Vec<String>]) -> Vec<String> {
        batches.iter().flatten().cloned().collect()
    }

    fn recorded() -> Vec<Json> {
        let text = include_str!("../../../../test/fixtures/replies/mongodb-8.2-structure-shop.json");
        serde_json::from_str(text).unwrap()
    }

    mod structure_read {
        use super::*;

        #[test]
        fn reads_the_recorded_database_of_mongodb_8_2_system_collections_left_out_views_not_asked_for_indexes() {
            let read = parse(&recorded(), &json!({ "connection": "c-dev", "database": "structure-record" }));
            let structure = structure_of(read);
            let names: Vec<(String, Json)> =
                structure.collections.iter().map(|each| (each.name.clone(), to_json(&each.r#type))).collect();
            assert_eq!(
                names,
                vec![
                    ("big".to_owned(), json!("view")),
                    ("metrics".to_owned(), json!("timeseries")),
                    ("orders".to_owned(), json!("collection")),
                    ("recent".to_owned(), json!("view")),
                    ("users".to_owned(), json!("collection")),
                ]
            );
            assert_eq!(structure.search, SearchState::Unsupported);
            assert!(!structure.sharded);
            let by_name = |name: &str| structure.collections.iter().find(|each| each.name == name).unwrap();
            assert_eq!(
                Json::Object(by_name("orders").options.clone()),
                json!({ "validator": { "total": { "$exists": true } }, "validationLevel": "moderate" })
            );
            assert_eq!(
                Json::Object(by_name("users").options.clone()),
                json!({ "capped": true, "size": int(8192), "max": int(10) })
            );
            assert_eq!(
                Json::Object(by_name("metrics").options.clone()),
                json!({
                    "expireAfterSeconds": { "$numberLong": "60" },
                    "timeseries": { "timeField": "t", "metaField": "m", "granularity": "hours" },
                })
            );
            assert_eq!(
                Json::Object(by_name("recent").options.clone()),
                json!({ "viewOn": "orders", "pipeline": [{ "$sort": { "date": int(-1) } }] })
            );
            let orders = &by_name("orders").indexes;
            let index_names: Vec<&str> = orders.iter().map(|each| each.name.as_str()).collect();
            assert_eq!(index_names, ["byDate", "email_fr", "search_text", "status_1"]);
            let index = |name: &str| orders.iter().find(|each| each.name == name).unwrap();
            assert_eq!(
                to_json(index("status_1")),
                json!({ "name": "status_1", "keys": { "status": int(1) }, "options": {} })
            );
            assert_eq!(Json::Object(index("byDate").options.clone()), json!({ "expireAfterSeconds": int(3600) }));
            let collation = index("email_fr").options.get("collation").unwrap();
            assert_eq!(collation["locale"], json!("fr"));
            assert!(collation.get("version").is_none());
            assert_eq!(Json::Object(index("search_text").keys.clone()), json!({ "body": "text", "title": "text" }));
            assert!(by_name("users").indexes.is_empty());
            assert!(by_name("recent").indexes.is_empty());
        }

        #[test]
        fn gives_two_entries_for_orders_recent_and_system_views_and_asks_the_indexes_of_orders_only() {
            let (batches, _) = read_with(|what| match what {
                "listCollections" => {
                    listing(&[("orders", "collection"), ("recent", "view"), ("system.views", "collection")])
                }
                "hello" => json!({ "isWritablePrimary": true }),
                _ if what.starts_with("listIndexes") => json!([id_index()]),
                _ => no_search(),
            });
            assert_eq!(
                batches,
                vec![vec!["listCollections", "hello"], vec!["listIndexes orders"], vec!["search orders"]]
            );
        }

        #[test]
        fn never_makes_the_index_id_part_of_a_structure() {
            let (_, replies) = read_with(|what| match what {
                "listCollections" => listing(&[("orders", "collection")]),
                "hello" => json!({}),
                _ if what.starts_with("listIndexes") => {
                    json!([id_index(), { "v": int(2), "key": { "a": int(1) }, "name": "a_1" }])
                }
                _ => json!([]),
            });
            let structure = structure_of(parse(&replies, &args()));
            let names: Vec<&str> = structure.collections[0].indexes.iter().map(|each| each.name.as_str()).collect();
            assert_eq!(names, ["a_1"]);
        }

        #[test]
        fn asks_the_indexes_of_no_more_than_8_collections_at_the_same_time_and_says_how_far_it_is() {
            let names: Vec<String> = (0..20).map(|at| format!("c{at:02}")).collect();
            let (batches, replies) = read_with(|what| match what {
                "listCollections" => named(&names),
                "hello" => json!({}),
                _ if what.starts_with("search") => no_search(),
                _ => json!([]),
            });
            let index_batches: Vec<usize> = batches
                .iter()
                .filter(|batch| batch.iter().any(|what| what.starts_with("listIndexes")))
                .map(Vec::len)
                .collect();
            assert_eq!(index_batches, [INDEXES_AT_ONCE, INDEXES_AT_ONCE, 4]);
            assert_eq!(read_progress(&replies[..2]), Some(ReadProgress { done: 0, total: 20 }));
            assert_eq!(read_progress(&replies[..10]), Some(ReadProgress { done: 8, total: 20 }));
            assert_eq!(read_progress(&replies), Some(ReadProgress { done: 20, total: 20 }));
            assert_eq!(read_progress(&[]), None);
        }

        #[test]
        fn asks_the_first_collection_only_for_search_indexes_on_a_server_without_search() {
            let (batches, replies) = read_with(|what| match what {
                "listCollections" => {
                    listing(&[("a", "collection"), ("b", "collection"), ("c", "collection"), ("m", "timeseries")])
                }
                "hello" => json!({}),
                _ if what.starts_with("search") => no_search(),
                _ => json!([]),
            });
            let searched: Vec<String> = flat(&batches).into_iter().filter(|what| what.starts_with("search")).collect();
            assert_eq!(searched, ["search a"]);
            assert_eq!(structure_of(parse(&replies, &args())).search, SearchState::Unsupported);
        }

        #[test]
        fn reads_the_search_indexes_of_every_collection_that_is_neither_a_view_nor_a_time_series_sorted_by_name() {
            let (batches, replies) = read_with(|what| match what {
                "listCollections" => {
                    listing(&[("a", "collection"), ("b", "collection"), ("m", "timeseries"), ("v", "view")])
                }
                "hello" => json!({}),
                "search a" => json!([
                    { "name": "zeta", "type": "search", "latestDefinition": { "mappings": { "dynamic": true } } },
                    { "name": "alpha", "type": "vectorSearch", "latestDefinition": { "fields": [] } },
                ]),
                _ => json!([]),
            });
            let searched: Vec<String> = flat(&batches).into_iter().filter(|what| what.starts_with("search")).collect();
            assert_eq!(searched, ["search a", "search b"]);
            let structure = structure_of(parse(&replies, &args()));
            assert_eq!(structure.search, SearchState::Ok);
            assert_eq!(
                to_json(&structure.collections[0].search_indexes),
                json!([
                    { "name": "alpha", "type": "vectorSearch", "definition": { "fields": [] } },
                    { "name": "zeta", "type": "search", "definition": { "mappings": { "dynamic": true } } },
                ])
            );
            assert_eq!(structure.collections[2].search_indexes, None);
        }

        #[test]
        fn keeps_the_reason_when_the_search_indexes_fail_for_another_reason() {
            let (_, replies) = read_with(|what| match what {
                "listCollections" => listing(&[("a", "collection"), ("b", "collection")]),
                "hello" => json!({}),
                _ if what.starts_with("search") => {
                    json!({ "kind": "error", "message": "not authorized on shop to execute command", "code": 13 })
                }
                _ => json!([]),
            });
            let structure = structure_of(parse(&replies, &args()));
            assert_eq!(structure.search, SearchState::Error);
            assert_eq!(structure.search_error.as_deref(), Some("not authorized on shop to execute command"));
        }

        #[test]
        fn reads_the_shard_keys_through_a_mongos_with_the_first_indexes() {
            let (batches, replies) = read_with(|what| match what {
                "listCollections" => listing(&[("orders", "collection"), ("users", "collection")]),
                "hello" => json!({ "msg": "isdbgrid" }),
                "config" => json!([
                    { "_id": "shop.orders", "key": { "region": int(1) } },
                    { "_id": "shop.users", "key": { "_id": "hashed" }, "unique": true },
                ]),
                _ if what.starts_with("search") => no_search(),
                _ => json!([]),
            });
            assert_eq!(batches[1], ["config", "listIndexes orders", "listIndexes users"]);
            let structure = structure_of(parse(&replies, &args()));
            assert!(structure.sharded);
            let keys: Vec<Json> = structure.collections.iter().map(|each| to_json(&each.shard_key)).collect();
            assert_eq!(
                keys,
                vec![json!({ "key": { "region": int(1) } }), json!({ "key": { "_id": "hashed" }, "unique": true })]
            );
        }

        #[test]
        fn asks_config_collections_for_the_database_alone() {
            let (_, replies) =
                read_with(|what| if what == "listCollections" { json!([]) } else { json!({ "msg": "isdbgrid" }) });
            assert_eq!(replies.len(), 3);
            let other = json!({ "connection": "c-dev", "database": "a.b" });
            let first = request(&context_with("structure.read", None), &other);
            assert!(matches!(first, ReadRequest::Engine { .. }));
            let config = next_requests(&other, &[json!([]), json!({ "msg": "isdbgrid" })]);
            assert_eq!(
                mongo(&config[0]).arguments,
                vec![json!({
                    "_id": { "$regularExpression": { "pattern": "^a\\.b\\.", "options": "" } },
                    "dropped": { "$ne": true },
                })]
            );
        }

        #[test]
        fn does_not_read_config_collections_on_a_replica_set() {
            let (batches, _) = read_with(|what| match what {
                "listCollections" => listing(&[("orders", "collection")]),
                "hello" => json!({ "setName": "rs0" }),
                _ => no_search(),
            });
            assert!(!flat(&batches).contains(&"config".to_owned()));
        }

        #[test]
        fn gives_a_structure_without_shard_keys_and_no_error_when_config_collections_cannot_be_read() {
            let (_, replies) = read_with(|what| match what {
                "listCollections" => listing(&[("orders", "collection")]),
                "hello" => json!({ "msg": "isdbgrid" }),
                "config" => json!({ "kind": "error", "message": "not authorized on config", "code": 13 }),
                _ if what.starts_with("search") => no_search(),
                _ => json!([]),
            });
            let structure = structure_of(parse(&replies, &args()));
            assert!(!structure.sharded);
            assert_eq!(structure.collections[0].shard_key, None);
        }

        #[test]
        fn treats_a_hello_that_fails_as_not_sharded() {
            // The TypeScript answered with an `Error`, which is neither a reply nor a failure the runner gives.
            let (batches, _) = read_with(|what| match what {
                "listCollections" => listing(&[("orders", "collection")]),
                "hello" => json!("hello failed"),
                _ => no_search(),
            });
            assert!(!flat(&batches).contains(&"config".to_owned()));
        }

        #[test]
        fn gives_the_server_s_message_and_no_result_when_the_indexes_of_a_collection_cannot_be_listed() {
            let names: Vec<String> = (0..10).map(|at| format!("c{at}")).collect();
            let message = "not authorized on shop to execute command { listIndexes: \"c0\" }";
            let (batches, replies) = read_with(|what| match what {
                "listCollections" => named(&names),
                "hello" => json!({}),
                _ => json!({ "kind": "error", "message": message, "code": 13 }),
            });
            assert_eq!(batches.len(), 2);
            assert_eq!(to_json(&parse(&replies, &args())), json!({ "kind": "error", "message": message }));
        }

        #[test]
        fn fails_with_the_server_s_message_when_the_collections_cannot_be_listed() {
            let (batches, replies) = read_with(|what| {
                if what == "listCollections" {
                    json!({ "kind": "error", "message": "not authorized", "code": 13 })
                } else {
                    json!({})
                }
            });
            assert_eq!(batches.len(), 1);
            assert_eq!(to_json(&parse(&replies, &args())), json!({ "kind": "error", "message": "not authorized" }));
        }

        #[test]
        fn reads_no_document_and_writes_nothing() {
            let (batches, _) = read_with(|what| match what {
                "listCollections" => listing(&[("orders", "collection")]),
                "hello" => json!({ "msg": "isdbgrid" }),
                _ => json!([]),
            });
            let ReadRequest::Engine { requests, .. } = request(&context_with("structure.read", None), &args()) else {
                panic!("Expected engine requests.");
            };
            let methods: Vec<&str> = requests.iter().map(|each| mongo(each).method.as_str()).collect();
            assert_eq!(methods, ["listCollections", "runCommand"]);
            let mut asked = flat(&batches);
            asked.sort();
            assert_eq!(asked, ["config", "hello", "listCollections", "listIndexes orders", "search orders"]);
        }

        // From test/unit/structure/memory.test.ts.
        #[test]
        fn reads_both_sides_through_the_app_action_of_the_main_process_and_one_side_by_its_first_requests() {
            let context = context_with("structure.read", None);
            let both = json!({ "left": dev_shop(), "right": prod_shop() });
            assert_eq!(
                page_request(&context, &both).unwrap(),
                ReadStart::Request(ReadRequest::App { action: READ_BOTH_ACTION.to_owned(), args: both.clone() })
            );
            assert!(matches!(
                page_request(&context, &to_json(&dev_shop())).unwrap(),
                ReadStart::Request(ReadRequest::Engine { .. })
            ));
            let read =
                json!({ "left": { "kind": "error", "message": "x" }, "right": { "kind": "error", "message": "y" } });
            assert_eq!(page_parse(&[Reply::App(read.clone())], &both).unwrap(), read);
        }

        #[test]
        fn writes_the_search_indexes_of_a_sharded_collection_after_its_shard_key_as_the_typescript() {
            let (_, replies) = read_with(|what| match what {
                "listCollections" => listing(&[("orders", "collection")]),
                "hello" => json!({ "msg": "isdbgrid" }),
                "config" => json!([{ "_id": "shop.orders", "key": { "region": int(1) } }]),
                _ => json!([]),
            });
            let written = read_json(&parse(&replies, &args()));
            let keys: Vec<&String> = written["structure"]["collections"][0].as_object().unwrap().keys().collect();
            assert_eq!(keys, ["name", "type", "options", "indexes", "shardKey", "searchIndexes"]);
            let fields: Vec<&String> = written["structure"].as_object().unwrap().keys().collect();
            assert_eq!(fields, ["collections", "search", "sharded"]);
        }
    }
}
