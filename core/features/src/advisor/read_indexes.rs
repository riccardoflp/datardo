//! Ported from `src/features/advisor/read-indexes.ts`
//! Feature: advisor.read-indexes
//!
//! The collections of a scope, each with its indexes, their sizes, how often each was used and since when. Read in
//! three calls, each one read named by `args.step`: `databases` (for the scope of a connection only), `collections`
//! (for the databases), then `indexes` for at most eight collections at a time ([`collection_batches`]);
//! [`scope_indexes`] puts the replies together. It changes nothing. Ported from Mongoster's `src/advisor.ts`
//! (`databases`, `collections`).

use super::parts::index_replies::read_indexes_of;
use super::types::{AdvisorCollection, FailedCollection, SKIPPED_DATABASES, collection_namespace, text_arg, texts_arg};
use crate::monitor::parts::ejson::{int, is_record, list_of, record_of, text_of};
use crate::monitor::parts::failure::failure_of;
use crate::monitor::parts::requests::{
    COMMAND_TIME_LIMIT_MS, CollectionCall, admin_command, collection_call, engine_read,
};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::utf16_cmp;
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How many collections are read at a time.
pub const COLLECTIONS_AT_A_TIME: usize = 8;

/// The requests of each collection, in this order, four per collection.
pub const REQUESTS_PER_COLLECTION: usize = 4;

/// A collection to read, by its database and its name.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CollectionName {
    /// Its database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// What the step `collections` gave.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ListedCollections {
    /// The collections of the databases.
    pub collections: Vec<CollectionName>,
    /// The databases that have a `system.profile` collection.
    pub profiled: Vec<String>,
    /// The server's message when the collections of a database could not be listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What one call of the step `indexes` gave.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct IndexBatch {
    /// The collections that have at least one index.
    pub collections: Vec<AdvisorCollection>,
    /// The collections whose indexes could not be read.
    pub failed: Vec<FailedCollection>,
}

/// What one call gave, by its step.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum IndexesReply {
    /// The databases of the connection.
    Databases {
        /// The databases, by name.
        databases: Vec<String>,
    },
    /// The collections of the databases.
    Collections(ListedCollections),
    /// The indexes of a batch of collections.
    Indexes(IndexBatch),
}

/// What the read returns once every call has answered.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ScopeIndexes {
    /// The databases of the scope.
    pub databases: Vec<String>,
    /// The databases that have a `system.profile` collection.
    pub profiled: Vec<String>,
    /// The collections that have at least one index.
    pub collections: Vec<AdvisorCollection>,
    /// The collections whose indexes could not be read.
    pub failed: Vec<FailedCollection>,
}

fn list_databases_request() -> MongoRequest {
    admin_command(json!({ "listDatabases": int(1.0), "nameOnly": true, "authorizedDatabases": true }), None)
}

fn collectionless_call(database: &str, method: &str, arguments: Vec<Json>) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: Some(COMMAND_TIME_LIMIT_MS),
        session: None,
    }
}

fn list_collections_request(database: &str, filter: Json) -> MongoRequest {
    collectionless_call(database, "listCollections", vec![filter, json!({ "authorizedCollections": true })])
}

/// The four requests of one collection: its indexes, their uses, their sizes, its number of documents.
#[must_use]
pub fn collection_requests(name: &CollectionName) -> Vec<MongoRequest> {
    let call = |method: &str, arguments: Vec<Json>| {
        collection_call(CollectionCall {
            database: name.database.clone(),
            collection: name.collection.clone(),
            method: method.to_owned(),
            arguments,
            ..CollectionCall::default()
        })
    };
    vec![
        call("listIndexes", vec![]),
        call("aggregate", vec![json!([{ "$indexStats": {} }])]),
        call("aggregate", vec![json!([{ "$collStats": { "storageStats": {} } }])]),
        call("estimatedDocumentCount", vec![]),
    ]
}

fn collections_arg(args: &Json) -> Vec<CollectionName> {
    list_of(record_of(args).and_then(|record| record.get("collections")))
        .iter()
        .filter_map(|each| {
            let record = record_of(each);
            let database = text_of(record.and_then(|record| record.get("database")))?;
            let collection = text_of(record.and_then(|record| record.get("collection")))?;
            Some(CollectionName { database: database.to_owned(), collection: collection.to_owned() })
        })
        .collect()
}

/// The step of a call: `databases`, `collections`, or `indexes` when none is named.
fn step_of(args: &Json) -> &str {
    text_arg(args, "step").unwrap_or("indexes")
}

/// Feature: advisor.read-indexes — one call: `{ connection, step: 'databases', fallback }`, `{ connection, step:
/// 'collections', databases, collection? }` (with `collection` for the scope of a collection), or `{ connection, step:
/// 'indexes', collections: [{ database, collection }] }`.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = ConnectionId::from(text_arg(args, "connection").unwrap_or(""));
    let requests = match step_of(args) {
        "databases" => vec![list_databases_request()],
        "collections" => {
            let collection = text_arg(args, "collection");
            let databases = texts_arg(args, "databases");
            let filter = collection.map_or_else(|| json!({}), |collection| json!({ "name": collection }));
            let mut requests: Vec<MongoRequest> =
                databases.iter().map(|database| list_collections_request(database, filter.clone())).collect();
            if collection.is_some() {
                requests.extend(
                    databases.iter().map(|each| list_collections_request(each, json!({ "name": "system.profile" }))),
                );
            }
            requests
        }
        _ => collections_arg(args).iter().flat_map(collection_requests).collect(),
    };
    Ok(ReadStart::Request(engine_read(&connection, requests)))
}

/// The databases of a reply of `listDatabases`, without `admin`, `local` and `config`, sorted by name.
#[must_use]
pub fn databases_of(reply: &Json, fallback: &str) -> Vec<String> {
    if failure_of(reply).is_some() {
        return vec![fallback.to_owned()];
    }
    let mut databases: Vec<String> = list_of(record_of(reply).and_then(|record| record.get("databases")))
        .iter()
        .filter_map(|each| text_of(record_of(each).and_then(|record| record.get("name"))))
        .filter(|name| !SKIPPED_DATABASES.contains(name))
        .map(str::to_owned)
        .collect();
    databases.sort_by(|one, other| utf16_cmp(one, other));
    databases
}

/// A name of a reply of `listCollections`, and whether it is a view.
struct ListedName<'a> {
    name: &'a str,
    view: bool,
}

fn names_of(reply: &Json) -> Vec<ListedName<'_>> {
    list_of(reply)
        .iter()
        .filter_map(|each| {
            let record = record_of(each);
            let name = text_of(record.and_then(|record| record.get("name")))?;
            let view = record.and_then(|record| record.get("type")).and_then(Json::as_str) == Some("view");
            Some(ListedName { name, view })
        })
        .collect()
}

fn reply_at(replies: &[Json], at: usize) -> &Json {
    replies.get(at).unwrap_or(&Json::Null)
}

fn collections_of(replies: &[Json], args: &Json) -> ListedCollections {
    let databases = texts_arg(args, "databases");
    let scoped = text_arg(args, "collection").is_some();
    let failure = (0..databases.len()).find_map(|index| failure_of(reply_at(replies, index)));
    let profiled = databases
        .iter()
        .enumerate()
        .filter(|(index, _)| {
            let at = if scoped { databases.len() + index } else { *index };
            names_of(reply_at(replies, at)).iter().any(|each| each.name == "system.profile")
        })
        .map(|(_, database)| (*database).to_owned())
        .collect();
    let collections = databases
        .iter()
        .enumerate()
        .flat_map(|(index, database)| {
            names_of(reply_at(replies, index))
                .into_iter()
                .filter(|each| !each.view && !each.name.starts_with("system."))
                .map(|each| CollectionName { database: (*database).to_owned(), collection: each.name.to_owned() })
                .collect::<Vec<_>>()
        })
        .collect();
    ListedCollections { collections, profiled, error: failure.map(|failure| failure.message) }
}

fn indexes_of(replies: &[Json], args: &Json) -> IndexBatch {
    let mut collections = Vec::new();
    let mut failed = Vec::new();
    for (index, name) in collections_arg(args).iter().enumerate() {
        let start = (index * REQUESTS_PER_COLLECTION).min(replies.len());
        let end = ((index + 1) * REQUESTS_PER_COLLECTION).min(replies.len());
        let own = replies.get(start..end).unwrap_or_default();
        if let Some(failure) = failure_of(reply_at(own, 0)) {
            failed.push(FailedCollection {
                namespace: collection_namespace(&name.database, &name.collection),
                message: failure.message,
            });
            continue;
        }
        let read = read_indexes_of(&name.database, &name.collection, own);
        if !read.indexes.is_empty() {
            collections.push(read);
        }
    }
    IndexBatch { collections, failed }
}

/// What one call gave, from the replies as JSON.
#[must_use]
pub fn indexes_reply(replies: &[Json], args: &Json) -> IndexesReply {
    match step_of(args) {
        "databases" => IndexesReply::Databases {
            databases: databases_of(reply_at(replies, 0), text_arg(args, "fallback").unwrap_or("test")),
        },
        "collections" => IndexesReply::Collections(collections_of(replies, args)),
        _ => IndexesReply::Indexes(indexes_of(replies, args)),
    }
}

/// Feature: advisor.read-indexes — what one call gave.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&indexes_reply(&replies, args)))
}

/// Feature: advisor.read-indexes.
pub const READ_INDEXES: ReadFeature = ReadFeature { id: "advisor.read-indexes", request, parse, after: None };

/// The collections in batches of eight, as the calls of the step `indexes` read them.
#[must_use]
pub fn collection_batches(collections: &[CollectionName]) -> Vec<Vec<CollectionName>> {
    collections.chunks(COLLECTIONS_AT_A_TIME).map(<[CollectionName]>::to_vec).collect()
}

/// The result of the read, from the databases, the reply of the step `collections` and those of the step `indexes`.
#[must_use]
pub fn scope_indexes(databases: &[String], listed: &ListedCollections, indexes: &[IndexBatch]) -> ScopeIndexes {
    ScopeIndexes {
        databases: databases.to_vec(),
        profiled: listed.profiled.clone(),
        collections: indexes.iter().flat_map(|each| each.collections.iter().cloned()).collect(),
        failed: indexes.iter().flat_map(|each| each.failed.iter().cloned()).collect(),
    }
}

/// Whether a value is a result of the read.
#[must_use]
pub fn is_scope_indexes(value: &Json) -> bool {
    is_record(value)
        && record_of(value).is_some_and(|record| {
            record.get("collections").is_some_and(Json::is_array) && record.get("databases").is_some_and(Json::is_array)
        })
}

#[cfg(test)]
mod tests {
    mod advisor_read_indexes {
        use super::super::*;
        use crate::advisor::parts::reading::{AnalysisInput, NOTHING_READ, next_read, with_reply};
        use crate::advisor::testing::recorded;
        use crate::advisor::types::Scope;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::parts::ejson::date_of;
        use crate::monitor::testing::{context_of, date, failed, local, long, requests_of};

        fn connection() -> String {
            local().saved.id.to_string()
        }

        fn listed(names: &[(&str, Option<&str>)]) -> Json {
            Json::Array(
                names
                    .iter()
                    .map(|(name, kind)| json!({ "name": name, "type": kind.unwrap_or("collection") }))
                    .collect(),
            )
        }

        fn batch_of(replies: &[Json], collections: &Json) -> IndexBatch {
            match indexes_reply(
                replies,
                &json!({ "connection": connection(), "step": "indexes", "collections": collections }),
            ) {
                IndexesReply::Indexes(batch) => batch,
                other => panic!("Expected the step indexes, got {}", to_json(&other)),
            }
        }

        fn orders() -> Json {
            json!({ "database": "shop", "collection": "orders" })
        }

        fn orders_name() -> CollectionName {
            CollectionName { database: "shop".to_owned(), collection: "orders".to_owned() }
        }

        fn recorded_replies() -> Vec<Json> {
            ["list-indexes", "index-stats", "coll-stats", "estimated-document-count"]
                .iter()
                .map(|name| recorded(name))
                .collect()
        }

        fn sent(args: &Json) -> Vec<MongoRequest> {
            requests_of(request(&context_of("advisor.read-indexes"), args))
        }

        #[test]
        fn sends_list_databases_with_name_only_and_authorized_databases_for_the_scope_of_a_connection() {
            let requests = sent(&json!({ "connection": connection(), "step": "databases" }));
            assert_match(
                &requests[0],
                &json!({
                    "database": "admin",
                    "method": "runCommand",
                    "arguments": [{ "listDatabases": { "$numberInt": "1" }, "nameOnly": true, "authorizedDatabases": true }],
                }),
            );
        }

        #[test]
        fn for_local_with_admin_config_crm_local_and_shop_the_collections_of_crm_and_shop_are_read_crm_first() {
            let names: Vec<Json> =
                ["shop", "local", "crm", "config", "admin"].iter().map(|name| json!({ "name": name })).collect();
            let reply = json!({ "databases": names, "ok": 1 });
            let databases = databases_of(&reply, "test");
            assert_eq!(databases, vec!["crm", "shop"]);
            let requests = sent(&json!({ "connection": connection(), "step": "collections", "databases": databases }));
            let shown: Vec<Json> =
                requests.iter().map(|each| json!([each.database, each.method, each.arguments])).collect();
            assert_eq!(
                shown,
                vec![
                    json!(["crm", "listCollections", [{}, { "authorizedCollections": true }]]),
                    json!(["shop", "listCollections", [{}, { "authorizedCollections": true }]]),
                ]
            );
        }

        #[test]
        fn the_recorded_list_databases_of_mongodb_8_2_gives_shop_alone() {
            let reply = indexes_reply(
                &[recorded("list-databases")],
                &json!({ "connection": connection(), "step": "databases", "fallback": "test" }),
            );
            assert_json(&reply, &json!({ "step": "databases", "databases": ["shop"] }));
        }

        #[test]
        fn when_list_databases_is_refused_and_the_connection_string_names_shop_only_shop_is_read() {
            let refused = failed("not authorized on admin to execute command { listDatabases: 1 }", Some(13));
            let reply = indexes_reply(
                &[refused],
                &json!({ "connection": connection(), "step": "databases", "fallback": "shop" }),
            );
            assert_json(&reply, &json!({ "step": "databases", "databases": ["shop"] }));
        }

        #[test]
        fn a_view_system_views_and_system_profile_are_not_in_the_result_a_database_with_system_profile_is_profiled() {
            let shop =
                listed(&[("orders", None), ("paid", Some("view")), ("system.views", None), ("system.profile", None)]);
            let reply = indexes_reply(
                &[shop, listed(&[("users", None)])],
                &json!({ "connection": connection(), "step": "collections", "databases": ["shop", "crm"] }),
            );
            assert_json(
                &reply,
                &json!({
                    "step": "collections",
                    "collections": [orders(), { "database": "crm", "collection": "users" }],
                    "profiled": ["shop"],
                }),
            );
            let recorded_reply = indexes_reply(
                &[recorded("list-collections")],
                &json!({ "connection": connection(), "step": "collections", "databases": ["shop"] }),
            );
            assert_json(
                &recorded_reply,
                &json!({ "step": "collections", "collections": [orders()], "profiled": ["shop"] }),
            );
        }

        #[test]
        fn for_the_scope_shop_orders_list_collections_is_sent_with_name_orders_and_one_collection_is_returned() {
            let args = json!({ "connection": connection(), "step": "collections", "databases": ["shop"], "collection": "orders" });
            let firsts: Vec<Json> = sent(&args).iter().map(|each| each.arguments[0].clone()).collect();
            assert_eq!(firsts, vec![json!({ "name": "orders" }), json!({ "name": "system.profile" })]);
            let reply = indexes_reply(&[listed(&[("orders", None)]), listed(&[("system.profile", None)])], &args);
            assert_json(&reply, &json!({ "step": "collections", "collections": [orders()], "profiled": ["shop"] }));
        }

        #[test]
        fn sends_get_indexes_index_stats_coll_stats_and_the_count_for_each_collection_eight_collections_at_a_time() {
            let requests = sent(&json!({ "connection": connection(), "step": "indexes", "collections": [orders()] }));
            let shown: Vec<Json> =
                requests.iter().map(|each| json!([each.collection, each.method, each.arguments])).collect();
            assert_eq!(
                shown,
                vec![
                    json!(["orders", "listIndexes", []]),
                    json!(["orders", "aggregate", [[{ "$indexStats": {} }]]]),
                    json!(["orders", "aggregate", [[{ "$collStats": { "storageStats": {} } }]]]),
                    json!(["orders", "estimatedDocumentCount", []]),
                ]
            );
            let twenty: Vec<CollectionName> = (0..20)
                .map(|at| CollectionName { database: "shop".to_owned(), collection: format!("c{at}") })
                .collect();
            let sizes: Vec<usize> = collection_batches(&twenty).iter().map(Vec::len).collect();
            assert_eq!(sizes, vec![8, 8, 4]);
        }

        #[test]
        fn the_recorded_replies_of_mongodb_8_2_give_each_index_with_its_kind_its_size_and_its_uses() {
            let batch = batch_of(&recorded_replies(), &json!([orders()]));
            let collection = &batch.collections[0];
            assert_eq!(collection.documents, Some(60.0));
            let by_name = |name: &str| collection.indexes.iter().find(|each| each.name == name).cloned();
            assert_match(&by_name("email_1"), &json!({ "unique": true, "size": 20_480 }));
            assert_match(&by_name("expiresAt_1"), &json!({ "expireAfterSeconds": 86_400 }));
            assert_match(&by_name("customerId_1"), &json!({ "partialFilterExpression": { "active": true } }));
            assert_match(&by_name("note_1"), &json!({ "sparse": true }));
            assert_match(&by_name("total_1"), &json!({ "hidden": true }));
            assert_match(&by_name("name_1"), &json!({ "collation": "fr" }));
            assert_match(
                &by_name("status_1"),
                &json!({ "uses": 1, "building": false, "key": [{ "field": "status", "value": 1 }] }),
            );
            assert_json(
                &by_name("status_1_createdAt_-1").map(|index| index.key),
                &json!([{ "field": "status", "value": 1 }, { "field": "createdAt", "value": -1 }]),
            );
        }

        #[test]
        fn without_the_privilege_for_index_stats_the_indexes_have_no_uses_and_no_start_and_the_read_does_not_fail() {
            let recorded = recorded_replies();
            let replies =
                [recorded[0].clone(), failed("not authorized", Some(13)), recorded[2].clone(), recorded[3].clone()];
            let read = batch_of(&replies, &json!([orders()]));
            assert!(read.failed.is_empty());
            assert!(read.collections[0].indexes.iter().all(|each| each.uses.is_none() && each.since.is_none()));
            assert_eq!(read.collections[0].indexes[1].size, Some(20_480.0));
        }

        #[test]
        fn an_index_with_accesses_ops_number_long_0_since_2026_11_06t09_00_00z_has_0_uses_since_that_time() {
            let definitions = json!([{ "v": 2, "key": { "note": 1 }, "name": "note_1" }]);
            let stats =
                json!([{ "name": "note_1", "accesses": { "ops": long(0), "since": date("2026-11-06T09:00:00Z") } }]);
            let read = batch_of(&[definitions, stats, json!([]), json!(12)], &json!([orders()]));
            let since = date_of(&date("2026-11-06T09:00:00Z"));
            assert_eq!(read.collections[0].indexes[0].uses, Some(0.0));
            assert_eq!(read.collections[0].indexes[0].since, since);
        }

        #[test]
        fn a_collection_whose_get_indexes_fails_is_a_failed_collection_and_the_others_are_returned() {
            let audit = json!({ "database": "shop", "collection": "audit" });
            let mut replies = vec![
                failed("not authorized on shop to execute command { listIndexes: \"audit\" }", Some(13)),
                json!([]),
                json!([]),
                json!(0),
            ];
            replies.extend(recorded_replies());
            let read = batch_of(&replies, &json!([audit, orders()]));
            assert_json(
                &read.failed,
                &json!([{ "namespace": "shop.audit",
                    "message": "not authorized on shop to execute command { listIndexes: \"audit\" }" }]),
            );
            let names: Vec<&str> = read.collections.iter().map(|each| each.collection.as_str()).collect();
            assert_eq!(names, vec!["orders"]);
        }

        #[test]
        fn the_reads_follow_each_other_databases_collections_the_batches_of_indexes_then_the_slow_operations() {
            let input =
                AnalysisInput { connection: local().saved.id, scope: Scope::Connection, fallback: "test".to_owned() };
            let args_of = |need: Option<datardo_shared::feature::ReadNeed>| need.map(|need| need.args);
            assert_match(
                &args_of(next_read(&input, &NOTHING_READ)),
                &json!({ "step": "databases", "fallback": "test" }),
            );
            let mut progress = with_reply(NOTHING_READ, IndexesReply::Databases { databases: vec!["shop".to_owned()] });
            assert_match(
                &args_of(next_read(&input, &progress)),
                &json!({ "step": "collections", "databases": ["shop"] }),
            );
            progress = with_reply(
                progress,
                IndexesReply::Collections(ListedCollections {
                    collections: vec![orders_name()],
                    profiled: vec!["shop".to_owned()],
                    error: None,
                }),
            );
            assert_match(
                &args_of(next_read(&input, &progress)),
                &json!({ "step": "indexes", "collections": [orders()] }),
            );
            progress = with_reply(progress, IndexesReply::Indexes(batch_of(&recorded_replies(), &json!([orders()]))));
            assert_match(
                &next_read(&input, &progress),
                &json!({
                    "key": "slow",
                    "read": "advisor.read-slow-operations",
                    "args": { "connection": connection(), "databases": ["shop"], "profiled": ["shop"],
                        "collections": ["shop.orders"] },
                }),
            );
        }

        #[test]
        fn for_the_scope_of_a_database_list_databases_is_not_sent() {
            let input = AnalysisInput {
                connection: local().saved.id,
                scope: Scope::Database { database: "shop".to_owned() },
                fallback: "test".to_owned(),
            };
            assert_match(
                &next_read(&input, &NOTHING_READ).map(|need| need.args),
                &json!({ "step": "collections", "databases": ["shop"] }),
            );
        }

        #[test]
        fn puts_the_replies_of_the_calls_together() {
            let listed_reply =
                ListedCollections { collections: vec![orders_name()], profiled: vec!["shop".to_owned()], error: None };
            let read = batch_of(&recorded_replies(), &json!([orders()]));
            assert_eq!(
                scope_indexes(&["shop".to_owned()], &listed_reply, std::slice::from_ref(&read)),
                ScopeIndexes {
                    databases: vec!["shop".to_owned()],
                    profiled: vec!["shop".to_owned()],
                    collections: read.collections.clone(),
                    failed: vec![],
                }
            );
        }
    }
}
