//! Ported from `src/features/palette/find-collections.ts`
//! Feature: palette.find-collections
//!
//! Reads the names of the databases, collections and views of a connected MongoDB connection, so that Go to finds them
//! without a delay. It is read in two rounds: the databases (`args` without `databases`), then the collections of each
//! database, one database at a time (`args.databases`). The names are kept until the connection is disconnected, and
//! read again when Go to opens more than 5 minutes after the last read.

use super::types::{CollectionName, CollectionNameKind, KnownCollections};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::utf16_cmp;
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

/// How long the names are used before Go to reads them again, in ms (Datardo's choice).
pub const NAMES_KEPT_MS: f64 = 5.0 * 60.0 * 1000.0;

/// How many names are kept for a connection at most (Datardo's choice).
pub const MOST_NAMES: usize = 10_000;

/// How long each request may take, in ms (R9.2).
pub const TIME_LIMIT_MS: u64 = 10_000;

/// What the read is started with.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FindCollectionsArgs {
    /// The connection.
    pub connection: String,
    /// The databases whose collections to list; absent for the first round, which lists the databases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub databases: Option<Vec<String>>,
}

/// What a round gives: the names of the databases, or the names of the collections, views and buckets.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum FoundCollections {
    /// The names of the databases, sorted.
    Databases {
        /// The names.
        databases: Vec<String>,
    },
    /// The collections, views and buckets of the databases asked for.
    Collections {
        /// The names, at most [`MOST_NAMES`].
        names: Vec<CollectionName>,
        /// More than [`MOST_NAMES`] were found.
        more: bool,
    },
}

/// The arguments, read from JSON.
#[must_use]
pub fn read_args(args: &Json) -> FindCollectionsArgs {
    let object = args.as_object();
    let field = |name: &str| object.and_then(|object| object.get(name));
    let connection = field("connection").and_then(Json::as_str).unwrap_or_default().to_owned();
    let databases = field("databases")
        .and_then(Json::as_array)
        .map(|databases| databases.iter().filter_map(Json::as_str).map(str::to_owned).collect());
    FindCollectionsArgs { connection, databases }
}

/// `db.adminCommand({ listDatabases: 1, nameOnly: true })`.
#[must_use]
pub fn list_databases_request() -> MongoRequest {
    MongoRequest {
        database: "admin".to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![json!({ "listDatabases": 1, "nameOnly": true, "authorizedDatabases": true })],
        limit: None,
        time_limit_ms: Some(TIME_LIMIT_MS),
        session: None,
    }
}

/// `db.getSiblingDB("<name>").getCollectionInfos({}, { nameOnly: true, authorizedCollections: true })`.
#[must_use]
pub fn list_collections_request(database: &str) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "listCollections".to_owned(),
        arguments: vec![json!({}), json!({ "nameOnly": true, "authorizedCollections": true })],
        limit: Some(MOST_NAMES as u64 + 1),
        time_limit_ms: Some(TIME_LIMIT_MS),
        session: None,
    }
}

/// The databases first, then the collections of the databases named, one request for each, in order.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    let asked = read_args(args);
    let connection = ConnectionId::from(asked.connection.as_str());
    let requests = match &asked.databases {
        None => vec![list_databases_request()],
        Some(databases) => databases.iter().map(|database| list_collections_request(database)).collect(),
    };
    ReadRequest::Engine {
        requests: requests
            .into_iter()
            .map(|each| ConnectionRequest { connection: connection.clone(), request: EngineRequest::Mongodb(each) })
            .collect(),
        failed_requests: None,
    }
}

/// The names of the databases of a `listDatabases` reply, sorted by name.
fn databases_of(reply: Option<&Json>) -> Vec<String> {
    let list = reply.and_then(Json::as_object).and_then(|reply| reply.get("databases")).and_then(Json::as_array);
    let mut names: Vec<String> = list
        .map(|list| list.iter().filter_map(|each| each.as_object()?.get("name")?.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    names.sort_by(|one, other| utf16_cmp(one, other));
    names
}

/// The collections, views and buckets of one database's `listCollections` reply.
#[must_use]
pub fn names_of(database: &str, reply: Option<&Json>) -> Vec<CollectionName> {
    let infos: Vec<&serde_json::Map<String, Json>> = reply
        .and_then(Json::as_array)
        .map(|list| list.iter().filter_map(Json::as_object).collect())
        .unwrap_or_default();
    let all: Vec<(&str, Option<&Json>)> = infos
        .iter()
        .filter_map(|info| info.get("name").and_then(Json::as_str).map(|name| (name, info.get("type"))))
        .collect();
    // The names once each, in the order they first came.
    let mut names: Vec<&str> = Vec::new();
    for (name, _) in &all {
        if !names.contains(name) {
            names.push(name);
        }
    }
    let buckets: Vec<&str> = names
        .iter()
        .filter_map(|name| name.strip_suffix(".files"))
        .filter(|bucket| names.contains(&format!("{bucket}.chunks").as_str()))
        .collect();
    let in_buckets: BTreeSet<String> =
        buckets.iter().flat_map(|bucket| [format!("{bucket}.files"), format!("{bucket}.chunks")]).collect();
    let others = all.iter().filter(|(name, _)| !in_buckets.contains(*name)).map(|(name, kind)| CollectionName {
        database: database.to_owned(),
        name: (*name).to_owned(),
        kind: if kind.and_then(|kind| kind.as_str()) == Some("view") {
            CollectionNameKind::View
        } else {
            CollectionNameKind::Collection
        },
    });
    buckets
        .iter()
        .map(|bucket| CollectionName {
            database: database.to_owned(),
            name: (*bucket).to_owned(),
            kind: CollectionNameKind::Bucket,
        })
        .chain(others)
        .collect()
}

/// What a round's replies give, in the order of the requests.
#[must_use]
pub fn parse(replies: &[Json], args: &Json) -> FoundCollections {
    let asked = read_args(args);
    let Some(databases) = asked.databases else {
        return FoundCollections::Databases { databases: databases_of(replies.first()) };
    };
    let names: Vec<CollectionName> =
        databases.iter().enumerate().flat_map(|(index, database)| names_of(database, replies.get(index))).collect();
    let more = names.len() > MOST_NAMES;
    FoundCollections::Collections { names: names.into_iter().take(MOST_NAMES).collect(), more }
}

/// Whether the names known for a connection are to be read again when Go to opens at `now`.
#[must_use]
pub fn is_stale(known: Option<&KnownCollections>, now: f64) -> bool {
    known.is_none_or(|known| now - known.at > NAMES_KEPT_MS)
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

fn parse_replies(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&parse(&replies, args)))
}

/// `palette.find-collections`: the names of a round, by [`request`] and [`parse`], as the area's index registers it.
pub const FIND_COLLECTIONS: ReadFeature =
    ReadFeature { id: "palette.find-collections", request: start, parse: parse_replies, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::palette::open::{GoToInput, view};
    use crate::palette::testing::{
        PaletteHarness, assert_same_text, assert_written, knowledge_of, local, mongo_recorded, typescript,
    };

    fn context() -> Context {
        PaletteHarness::new().tabs.context("palette.find-keys")
    }

    mod palette_find_collections {
        use super::*;

        #[test]
        fn asks_for_the_databases_first_then_the_collections_of_each_database_one_request_for_each() {
            let first = request(&context(), &json!({ "connection": "local" }));
            assert_match(
                &first,
                &json!({
                    "kind": "engine",
                    "requests": [{
                        "request": {
                            "database": "admin",
                            "method": "runCommand",
                            "arguments": [{ "listDatabases": 1, "nameOnly": true }],
                        },
                    }],
                }),
            );
            let second = request(&context(), &json!({ "connection": "local", "databases": ["crm", "shop"] }));
            let ReadRequest::Engine { requests, .. } = second else { panic!("A read of the engine.") };
            let requests: Vec<EngineRequest> = requests.into_iter().map(|each| each.request).collect();
            assert_match(
                &requests,
                &json!([
                    {
                        "database": "crm",
                        "method": "listCollections",
                        "arguments": [{}, { "nameOnly": true, "authorizedCollections": true }],
                    },
                    { "database": "shop", "method": "listCollections" },
                ]),
            );
        }

        #[test]
        fn reads_the_databases_of_the_reply_recorded_from_mongodb_8_2_sorted_by_name() {
            assert_json(
                &parse(&[mongo_recorded("mongodb-8.2-listDatabases")], &json!({ "connection": "local" })),
                &json!({ "kind": "databases", "databases": ["admin", "config", "goto_shop", "local"] }),
            );
        }

        #[test]
        fn the_collections_fs_files_and_fs_chunks_are_one_row_the_bucket_fs_a_view_is_a_view() {
            let found = parse(
                &[mongo_recorded("mongodb-8.2-listCollections")],
                &json!({ "connection": "local", "databases": ["goto_shop"] }),
            );
            assert_json(
                &found,
                &json!({
                    "kind": "collections",
                    "more": false,
                    "names": [
                        { "database": "goto_shop", "name": "fs", "kind": "bucket" },
                        { "database": "goto_shop", "name": "order_items", "kind": "collection" },
                        { "database": "goto_shop", "name": "orders", "kind": "collection" },
                        { "database": "goto_shop", "name": "system.views", "kind": "collection" },
                        { "database": "goto_shop", "name": "big_orders", "kind": "view" },
                    ],
                }),
            );
        }

        #[test]
        fn beyond_10_000_names_go_to_says_that_the_tree_reaches_the_others() {
            let many: Vec<Json> =
                (0..10_001).map(|index| json!({ "name": format!("c{index}"), "type": "collection" })).collect();
            let found = parse(&[Json::Array(many)], &json!({ "connection": "local", "databases": ["shop"] }));
            assert_match(&found, &json!({ "kind": "collections", "more": true }));
            let FoundCollections::Collections { names, .. } = found else { panic!("The collections.") };
            assert_eq!(names.len(), 10_000);
            let mut h = PaletteHarness::new();
            h.connect(&local().saved.id);
            let state = &h.tabs.state;
            let mut knowledge = knowledge_of(state, &[]);
            knowledge.collections.insert(
                local().saved.id.as_str().to_owned(),
                KnownCollections { names: Vec::new(), more: true, at: 0.0 },
            );
            let shown = view(GoToInput { state, knowledge: &knowledge, typed: "#c1", keys: None });
            assert_eq!(shown.notes, ["Local has more than 10,000 collections. Use the tree to reach the others."]);
        }

        #[test]
        fn the_names_are_read_again_when_go_to_opens_more_than_5_minutes_after_the_last_read() {
            let read_at_0 = KnownCollections { names: Vec::new(), more: false, at: 0.0 };
            assert!(is_stale(None, 0.0));
            assert!(!is_stale(Some(&read_at_0), 60_000.0));
            assert!(is_stale(Some(&read_at_0), 5.0 * 60_000.0 + 1.0));
        }

        /// Datardo's own check: the requests and the names read are the JSON the TypeScript gives
        /// (`scripts/fixtures/palette.ts`).
        #[test]
        fn sends_and_reads_as_the_typescript_does() {
            assert_written(&request(&context(), &json!({ "connection": "local" })), "databasesRequest");
            let both = json!({ "connection": "local", "databases": ["crm", "shop"] });
            assert_written(&request(&context(), &both), "collectionsRequest");
            let databases = parse(&[mongo_recorded("mongodb-8.2-listDatabases")], &json!({ "connection": "local" }));
            assert_written(&databases, "databases");
            let asked = json!({ "connection": "local", "databases": ["goto_shop"] });
            let replies = [Reply::Mongo(mongo_recorded("mongodb-8.2-listCollections"))];
            let read = (FIND_COLLECTIONS.parse)(&replies, &asked).unwrap();
            assert_same_text(&read, &typescript("collections"), "collections");
        }
    }
}
