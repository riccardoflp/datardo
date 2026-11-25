//! Ported from `src/features/tree/list-collections.ts`
//! Feature: tree.list-collections
//!
//! Reads the collections, views and time series collections of one database, with their names and kinds only
//! (`nameOnly`, which keeps the command from locking the collections), and finds its GridFS buckets.

use super::types::{CollectionEntry, CollectionKind, DatabaseContents, compare_names, failure_of, is_object, text_arg};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use serde_json::json;
use std::cmp::Ordering;
use std::collections::HashSet;

/// How long the server may take, in ms (R9.2; Datardo's choice).
pub const LIST_TIME_LIMIT_MS: u64 = 10_000;

/// How many entries of a database are read at most (R9.2; Datardo's choice).
pub const MOST_ENTRIES: u64 = 10_000;

/// Feature: tree.list-collections, as the runner starts it.
pub const LIST_COLLECTIONS: ReadFeature =
    ReadFeature { id: "tree.list-collections", request: start, parse: parse_json, after: None };

/// `db.getSiblingDB("<database>").getCollectionInfos({}, { nameOnly: true, authorizedCollections: true })`.
#[must_use]
pub fn list_collections_request(database: &str) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "listCollections".to_owned(),
        arguments: vec![json!({}), json!({ "nameOnly": true, "authorizedCollections": true })],
        limit: Some(MOST_ENTRIES),
        time_limit_ms: Some(LIST_TIME_LIMIT_MS),
        session: None,
    }
}

/// Feature: tree.list-collections — the request for `args.database` (`{ connection, database }`).
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_arg(args, "connection", "")),
            request: EngineRequest::Mongodb(list_collections_request(&text_arg(args, "database", ""))),
        }],
        failed_requests: None,
    }
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

/// The buckets of a database: the names `X` for which both `X.files` and `X.chunks` are listed, sorted by name.
#[must_use]
pub fn bucket_names(names: &[String]) -> Vec<String> {
    let all: HashSet<&str> = names.iter().map(String::as_str).collect();
    let mut buckets: Vec<String> = names
        .iter()
        .filter_map(|name| name.strip_suffix(".files"))
        .filter(|bucket| all.contains(format!("{bucket}.chunks").as_str()))
        .map(str::to_owned)
        .collect();
    buckets.sort_by(|one, other| compare_names(one, other));
    buckets
}

fn kind_of(kind: Option<&Json>) -> CollectionKind {
    match kind.and_then(Json::as_str) {
        Some("view") => CollectionKind::View,
        Some("timeseries") => CollectionKind::Timeseries,
        _ => CollectionKind::Collection,
    }
}

/// The order of the tree: names that do not start with `system.` by name, then those that do, by name.
#[must_use]
pub fn compare_entries(one: &CollectionEntry, other: &CollectionEntry) -> Ordering {
    one.system.cmp(&other.system).then_with(|| compare_names(&one.name, &other.name))
}

/// What one database's `listCollections` reply gives.
#[must_use]
pub fn contents_of(reply: &Json) -> DatabaseContents {
    let infos = reply.as_array().map(|items| items.iter().filter(|each| is_object(each))).into_iter().flatten();
    let entries: Vec<CollectionEntry> = infos
        .filter_map(|info| {
            let name = info.get("name")?.as_str()?;
            Some(CollectionEntry {
                name: name.to_owned(),
                kind: kind_of(info.get("type")),
                system: name.starts_with("system."),
            })
        })
        .collect();
    let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
    let mut sorted = entries;
    sorted.sort_by(compare_entries);
    DatabaseContents { buckets: bucket_names(&names), entries: sorted }
}

/// Feature: tree.list-collections — the buckets and the entries of the database, in the order of the tree. A request
/// that failed fails the read with the server's message, which the tree shows under the database.
///
/// # Errors
/// The server's message, when the request failed.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<DatabaseContents> {
    let reply = replies.first().map_or(Json::Null, Reply::to_json);
    if let Some(failure) = failure_of(&reply) {
        return Err(Failure::new(failure));
    }
    Ok(contents_of(&reply))
}

fn parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    parse(replies, args).map(|contents| to_json(&contents))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::testing::{context_of, default_state, failed, recorded};

    const RECORDED: &str = include_str!("../../../../test/fixtures/replies/mongodb-8.2-tree-listCollections.json");

    fn contents(replies: &[Reply]) -> DatabaseContents {
        parse(replies, &Json::Null).unwrap_or_default()
    }

    mod tree_list_collections {
        use super::*;

        #[test]
        fn asks_get_collection_infos_name_only_true_authorized_collections_true_of_the_database_no_option_index_or_count()
         {
            let read = request(
                &context_of("tree.list-collections", default_state()),
                &json!({ "connection": "c-local", "database": "shop" }),
            );
            let requests = match read {
                ReadRequest::Engine { requests, .. } => requests,
                ReadRequest::App { .. } => Vec::new(),
            };
            assert_eq!(
                to_json(&requests),
                json!([{ "connection": "c-local", "request": {
                    "engine": "mongodb", "database": "shop", "method": "listCollections",
                    "arguments": [{}, { "nameOnly": true, "authorizedCollections": true }],
                    "limit": 10_000, "timeLimitMs": 10_000,
                } }])
            );
        }

        #[test]
        fn gives_each_entry_with_its_name_and_its_kind_from_type_in_the_order_of_the_tree_recorded_from_mongodb_8_2() {
            let contents = contents(&[recorded(RECORDED)]);
            let entries: Vec<String> =
                contents.entries.iter().map(|each| format!("{} {}", each.name, to_json(&each.kind))).collect();
            assert_eq!(
                entries,
                [
                    r#"active_orders "view""#,
                    r#"Customers "collection""#,
                    r#"fs.chunks "collection""#,
                    r#"fs.files "collection""#,
                    r#"img.files "collection""#,
                    r#"orders "collection""#,
                    r#"weather "timeseries""#,
                    r#"system.buckets.weather "collection""#,
                    r#"system.views "collection""#,
                ]
            );
            let system: Vec<&str> =
                contents.entries.iter().filter(|each| each.system).map(|each| each.name.as_str()).collect();
            assert_eq!(system, ["system.buckets.weather", "system.views"]);
        }

        #[test]
        fn the_buckets_are_the_names_x_with_both_x_files_and_x_chunks_fs_files_fs_chunks_and_img_files_give_fs_only() {
            assert_eq!(contents(&[recorded(RECORDED)]).buckets, ["fs"]);
            let names: Vec<String> =
                ["b.files", "b.chunks", "a.files", "a.chunks", "c.chunks"].map(str::to_owned).to_vec();
            assert_eq!(bucket_names(&names), ["a", "b"]);
        }

        #[test]
        fn a_user_who_may_read_some_collections_only_gets_those_the_server_lists() {
            let contents = contents(&[Reply::Mongo(json!([{ "name": "orders", "type": "collection" }]))]);
            let names: Vec<&str> = contents.entries.iter().map(|each| each.name.as_str()).collect();
            assert_eq!(names, ["orders"]);
        }

        #[test]
        fn a_database_with_no_collection_gives_an_empty_list() {
            assert_eq!(to_json(&contents(&[Reply::Mongo(json!([]))])), json!({ "buckets": [], "entries": [] }));
        }

        #[test]
        fn a_list_that_is_refused_fails_with_the_message_of_the_server() {
            let message = "not authorized on shop to execute command { listCollections: 1, … }";
            assert_eq!(parse(&[failed(message)], &Json::Null), Err(Failure::new(message)));
        }
    }
}
