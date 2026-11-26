//! Ported from `src/features/index/list-search.ts`
//! Feature: index.list-search
//!
//! The Atlas Search and Vector Search indexes of a collection with their states, telling a server without search from
//! an error. The arguments are `{ connection, database, collection }`, with `name` to ask for one index.

use crate::index::search_checks::{explained_search_error, is_search_unsupported, search_index_type};
use crate::index::types::{
    JsonDocument, SearchHost, SearchIndexInfo, SearchIndexList, as_document, failure_of, json_text_of, read_target,
    relaxed_document,
};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use serde_json::json;

/// How long the server may take, in ms (R9.2; Datardo's choice).
pub const LIST_SEARCH_TIME_LIMIT_MS: u64 = 20_000;

/// How many search indexes are read at most (R9.2; Datardo's choice).
pub const MOST_SEARCH_INDEXES: u64 = 1000;

/// `db.movies.aggregate([{ $listSearchIndexes: {} }])`, or with `{ name }` for one index.
#[must_use]
pub fn list_search_request(args: &Json) -> MongoRequest {
    let target = read_target(args);
    let stage = match as_document(args).and_then(|args| args.get("name")).and_then(Json::as_str) {
        Some(name) => json!({ "name": name }),
        None => json!({}),
    };
    MongoRequest {
        database: target.database,
        collection: Some(target.collection),
        method: "aggregate".to_owned(),
        arguments: vec![json!([{ "$listSearchIndexes": stage }])],
        limit: Some(MOST_SEARCH_INDEXES),
        time_limit_ms: Some(LIST_SEARCH_TIME_LIMIT_MS),
        session: None,
    }
}

/// Feature: index.list-search — the request for the collection of `args`.
///
/// # Errors
///
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = ConnectionId::from(read_target(args).connection);
    // A server without search answers with an error, which `parse` tells from other errors.
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest { connection, request: EngineRequest::Mongodb(list_search_request(args)) }],
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

fn text_of(value: Option<&Json>) -> Option<String> {
    value.and_then(Json::as_str).filter(|text| !text.is_empty()).map(str::to_owned)
}

fn boolean_of(values: &[Option<&Json>]) -> Option<bool> {
    values.iter().find_map(|value| value.and_then(Json::as_bool))
}

fn host_of(detail: &JsonDocument) -> SearchHost {
    let empty = JsonDocument::new();
    let main = detail.get("mainIndex").and_then(as_document).unwrap_or(&empty);
    let staged = detail.get("stagedIndex").and_then(as_document);
    let present = |key: &str| detail.get(key).filter(|value| !value.is_null());
    SearchHost {
        host: json_text_of(Some(present("hostname").or_else(|| present("host")).unwrap_or(&Json::from("?")))),
        status: text_of(detail.get("status")).or_else(|| text_of(main.get("status"))),
        queryable: boolean_of(&[detail.get("queryable"), main.get("queryable")]),
        message: text_of(detail.get("message"))
            .or_else(|| text_of(main.get("message")))
            .or_else(|| staged.and_then(|staged| text_of(staged.get("message")))),
        staged: staged.and_then(|staged| text_of(staged.get("status"))),
    }
}

/// An index of `$listSearchIndexes` as the section shows it.
#[must_use]
pub fn search_index_of(reported: &JsonDocument) -> SearchIndexInfo {
    let index = relaxed_document(Some(&Json::Object(reported.clone())));
    let details: Vec<&JsonDocument> =
        index.get("statusDetail").and_then(Json::as_array).into_iter().flatten().filter_map(as_document).collect();
    let definition = index.get("latestDefinition").and_then(as_document).cloned().unwrap_or_default();
    SearchIndexInfo {
        name: json_text_of(index.get("name")),
        type_: search_index_type(index.get("type"), &Json::Object(definition.clone())),
        status: text_of(index.get("status")),
        queryable: index.get("queryable").and_then(Json::as_bool),
        message: text_of(index.get("message")),
        hosts: (!details.is_empty()).then(|| details.into_iter().map(host_of).collect()),
        definition,
    }
}

/// Feature: index.list-search — the search indexes; *unsupported* with the server's message on a server without
/// search; any other error with its text as `index.search-checks` says it. The replies are given as JSON.
#[must_use]
pub fn parse_search_list(replies: &[Json]) -> SearchIndexList {
    let reply = replies.first();
    if let Some(failure) = reply.and_then(failure_of) {
        return if is_search_unsupported(&failure) {
            SearchIndexList::Unsupported { message: failure.message }
        } else {
            SearchIndexList::Error { message: explained_search_error(&failure) }
        };
    }
    let indexes = reply.and_then(Json::as_array).into_iter().flatten().filter_map(as_document);
    SearchIndexList::Indexes { indexes: indexes.map(search_index_of).collect() }
}

/// Feature: index.list-search — [`parse_search_list`] of the replies, as JSON.
///
/// # Errors
///
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&parse_search_list(&replies)))
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "index.list-search", request, parse, after: None };

#[cfg(test)]
mod tests {
    mod index_list_search {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match, mongo_reply};

        fn parsed(replies: Vec<Reply>) -> SearchIndexList {
            serde_json::from_value(parse(&replies, &Json::Null).unwrap()).unwrap()
        }

        #[test]
        fn tells_the_type_of_an_index_of_mongot_that_reports_none_from_its_definition() {
            assert_json(
                &list_search_request(
                    &json!({ "connection": "c", "database": "shop", "collection": "movies", "name": "default" }),
                )
                .arguments,
                &json!([[{ "$listSearchIndexes": { "name": "default" } }]]),
            );
            let result = parsed(vec![Reply::Mongo(json!([
                {
                    "name": "vectors",
                    "status": "READY",
                    "queryable": true,
                    "latestDefinition": { "fields": [{ "type": "vector", "path": "v" }] },
                },
                { "name": "default", "status": "READY", "queryable": true, "latestDefinition": { "mappings": { "dynamic": true } } },
            ]))]);
            let types: Vec<String> = match result {
                SearchIndexList::Indexes { indexes } => indexes.into_iter().map(|index| index.type_).collect(),
                _ => Vec::new(),
            };
            assert_eq!(types, ["vectorSearch", "search"]);
        }

        #[test]
        fn returns_a_host_with_its_main_status_and_the_status_of_its_staged_definition() {
            let result = parsed(vec![Reply::Mongo(json!([{
                "name": "titles",
                "status": "READY",
                "queryable": true,
                "latestDefinition": { "mappings": { "dynamic": true } },
                "statusDetail": [{
                    "hostname": "mongot1:27028",
                    "mainIndex": { "status": "READY", "queryable": true },
                    "stagedIndex": { "status": "BUILDING", "queryable": false },
                }],
            }]))]);
            let host = match result {
                SearchIndexList::Indexes { indexes } => indexes.into_iter().next().and_then(|index| index.hosts),
                _ => None,
            }
            .and_then(|hosts| hosts.into_iter().next());
            assert_match(&host, &json!({ "host": "mongot1:27028", "status": "READY", "staged": "BUILDING" }));
        }

        #[test]
        fn returns_unsupported_with_no_indexes_and_no_error_on_a_server_without_mongot() {
            let recorded =
                mongo_reply(include_str!("../../../../test/fixtures/replies/mongodb-8.2-index-list-search-error.json"));
            let message = recorded["message"].as_str().unwrap().to_owned();
            let result = parsed(vec![Reply::Failed { message: message.clone(), code: None }]);
            assert_eq!(result, SearchIndexList::Unsupported { message });
        }

        #[test]
        fn returns_an_error_never_unsupported_for_a_mongot_that_does_not_answer() {
            let result = parsed(vec![Reply::Failed {
                message: "Error connecting to Search Index Management service.".to_owned(),
                code: Some(json!(508)),
            }]);
            let SearchIndexList::Error { message } = result else {
                panic!("not an error: {result:?}");
            };
            assert!(message.starts_with("The server is set up for search but cannot reach mongot"));
        }
    }
}
