//! Ported from `src/features/search/collections.ts`
//! Feature: search.collections
//!
//! The collections a search reads, in the order they are read and shown, each with its estimated number of documents.
//! Started with `{ connection, database?, collections?, views, fallback, exclusions? }` ([`collections_args`] builds
//! them from the page): **In** (absent for **Every database**), the collections ticked, **Views**, the database the
//! connection string names, searched alone when the user may not list the databases, and the keys the connection
//! excludes from searches when the search starts (`tree.excluded`).
//!
//! The read goes in steps, each knowing what the one before answered. The runner (or the worker of the search) carries
//! it out as a loop over pure functions, the replies kept in the order their requests were sent:
//!
//! 1. [`request`] gives the first request: `listDatabases` on `admin` for **Every database**, otherwise the
//!    `listCollections` of the database;
//! 2. [`next_requests`] gives what to send next and nothing once the read is complete or has failed: the
//!    `listCollections` of every database searched, then the `estimatedDocumentCount` of every collection that is not
//!    a view;
//! 3. [`parse_replies`] gives the collections and how many were left out because they are excluded from searches, or
//!    the server's message when a database could not be listed.
//!
//! A request that fails reaches the read as an entry of `replies` (`{ kind: 'error', message }`), not as the end of
//! the read: a refused `listDatabases` and a failed count are part of the rules.

use super::types::{SearchCollection, SearchInput};
use crate::tree::list_collections::bucket_names;
use crate::tree::list_databases::database_of_address;
use crate::tree::types::{compare_names, failure_of, is_object, number_of};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::exclusion::exclusions_of;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

/// How long listing the databases, the collections and counting may take, in milliseconds (Datardo's choice, R9.2).
pub const LIST_TIME_LIMIT_MS: u64 = 20_000;

/// The most databases and collections a listing returns (Datardo's choice, R9.2).
pub const MOST_LISTED: u64 = 10_000;

/// The databases a search of **Every database** leaves out.
pub const SKIPPED_DATABASES: [&str; 3] = ["admin", "local", "config"];

/// What the read is started with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CollectionsArgs {
    /// The connection.
    pub connection: String,
    /// **In**; `None` for **Every database**.
    pub database: Option<String>,
    /// The collections ticked: always read, whatever they are.
    pub collections: Vec<String>,
    /// **Views**.
    pub views: bool,
    /// The database searched alone when the user may not list the databases.
    pub fallback: String,
    /// The keys the connection excludes from searches (`tree.excluded`), as they were when the search started.
    pub exclusions: Vec<String>,
}

/// What the read gives: the collections and the number of databases and collections left out because they are
/// excluded from searches (rule 7), or the server's message when the collections could not be listed.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CollectionsRead {
    /// The collections.
    Collections {
        /// The collections, in the order they are read.
        collections: Vec<SearchCollection>,
        /// How many databases and collections were left out.
        excluded: usize,
    },
    /// The server's message.
    Error {
        /// The message.
        message: String,
    },
}

/// The arguments of the read for a search of `connection` with what the page shows.
#[must_use]
pub fn collections_args(state: &AppState, connection: &ConnectionId, input: &SearchInput) -> Json {
    let saved = saved_connection(&state.connections, connection);
    let fallback = database_of_address(saved.and_then(|view| view.address.as_deref()).unwrap_or_default())
        .unwrap_or_else(|| "test".to_owned());
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::String(connection.to_string()));
    if let Some(database) = &input.database {
        args.insert("database".to_owned(), Json::String(database.clone()));
        args.insert("collections".to_owned(), to_json(&input.collections));
    }
    args.insert("views".to_owned(), Json::Bool(input.views));
    args.insert("fallback".to_owned(), Json::String(fallback));
    let exclusions = saved.and_then(|view| view.saved.exclusions.clone()).unwrap_or_default();
    args.insert("exclusions".to_owned(), to_json(&exclusions));
    Json::Object(args)
}

fn args_of(args: &Json) -> CollectionsArgs {
    let empty = JsonObject::new();
    let fields = args.as_object().filter(|_| is_object(args)).unwrap_or(&empty);
    let text = |name: &str| fields.get(name).and_then(Json::as_str).map(str::to_owned);
    let collections = match fields.get("collections") {
        Some(Json::Array(ticked)) => ticked.iter().filter_map(Json::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    CollectionsArgs {
        connection: text("connection").unwrap_or_default(),
        database: text("database"),
        collections,
        views: fields.get("views") == Some(&Json::Bool(true)),
        fallback: text("fallback").unwrap_or_else(|| "test".to_owned()),
        exclusions: fields.get("exclusions").and_then(exclusions_of).unwrap_or_default(),
    }
}

fn on(args: &CollectionsArgs, request: MongoRequest) -> ConnectionRequest {
    ConnectionRequest {
        connection: ConnectionId::from(args.connection.as_str()),
        request: EngineRequest::Mongodb(MongoRequest { time_limit_ms: Some(LIST_TIME_LIMIT_MS), ..request }),
    }
}

fn mongo(database: &str, collection: Option<&str>, method: &str, arguments: Vec<Json>) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: collection.map(str::to_owned),
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// `db.adminCommand({ listDatabases: 1, nameOnly: true, authorizedDatabases: true })`.
fn databases_request(args: &CollectionsArgs) -> ConnectionRequest {
    let command = json!({ "listDatabases": { "$numberInt": "1" }, "nameOnly": true, "authorizedDatabases": true });
    on(args, mongo("admin", None, "runCommand", vec![command]))
}

/// `listCollections` with `nameOnly: false` and `authorizedCollections: true`, read to its end.
fn collections_request(args: &CollectionsArgs, database: &str) -> ConnectionRequest {
    let options = json!({ "nameOnly": false, "authorizedCollections": true });
    let request = mongo(database, None, "listCollections", vec![json!({}), options]);
    on(args, MongoRequest { limit: Some(MOST_LISTED), ..request })
}

/// `db.orders.estimatedDocumentCount()`.
fn count_request(args: &CollectionsArgs, each: &SearchCollection) -> ConnectionRequest {
    on(args, mongo(&each.database, Some(&each.collection), "estimatedDocumentCount", Vec::new()))
}

/// The first request of the read: `listDatabases` for **Every database**, the `listCollections` of **In** otherwise.
#[must_use]
pub fn first_request(args: &Json) -> ConnectionRequest {
    let asked = args_of(args);
    match &asked.database {
        None => databases_request(&asked),
        Some(database) => collections_request(&asked, database),
    }
}

/// Feature: search.collections — the first request.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    ReadRequest::Engine { requests: vec![first_request(args)], failed_requests: None }
}

/// The failure of a reply that may be missing.
fn failure_of_reply(reply: Option<&Json>) -> Option<String> {
    reply.and_then(failure_of)
}

/// The databases `listDatabases` answered without the three of the server; the fallback when it could not answer.
fn listed_databases(args: &CollectionsArgs, replies: &[Json]) -> Vec<String> {
    let reply = replies.first();
    let list =
        reply.filter(|reply| is_object(reply) && failure_of(reply).is_none()).and_then(|reply| reply.get("databases"));
    let Some(Json::Array(list)) = list else {
        return vec![args.fallback.clone()];
    };
    let mut names: Vec<String> = list
        .iter()
        .filter(|each| is_object(each))
        .filter_map(|each| each.get("name").and_then(Json::as_str))
        .filter(|name| !SKIPPED_DATABASES.contains(name))
        .map(str::to_owned)
        .collect();
    names.sort_by(|one, other| compare_names(one, other));
    names
}

/// The databases searched: **In**, even when it is excluded; or those listed, without those excluded from searches
/// (rule 6).
fn databases_of(args: &CollectionsArgs, replies: &[Json]) -> Vec<String> {
    if let Some(database) = &args.database {
        return vec![database.clone()];
    }
    listed_databases(args, replies).into_iter().filter(|name| !args.exclusions.contains(name)).collect()
}

/// The databases rule 6 left out: those listed that are excluded, with **Every database**.
fn excluded_databases(args: &CollectionsArgs, replies: &[Json]) -> usize {
    if args.database.is_some() {
        return 0;
    }
    listed_databases(args, replies).iter().filter(|name| args.exclusions.contains(name)).count()
}

struct Listed {
    name: String,
    view: bool,
}

fn listed_of(reply: Option<&Json>) -> Vec<Listed> {
    let Some(Json::Array(documents)) = reply else {
        return Vec::new();
    };
    documents
        .iter()
        .filter(|each| is_object(each))
        .filter_map(|each| {
            let name = each.get("name").and_then(Json::as_str)?;
            Some(Listed { name: name.to_owned(), view: each.get("type").and_then(Json::as_str) == Some("view") })
        })
        .collect()
}

/// The collections of one database a search reads, and how many rule 6 left out.
struct Kept {
    collections: Vec<SearchCollection>,
    excluded: usize,
}

/// Rules 1 to 3 and 6: the collections of one database a search reads, sorted by name.
fn kept_of(args: &CollectionsArgs, database: &str, reply: Option<&Json>) -> Kept {
    let listed = listed_of(reply);
    let names: Vec<String> = listed.iter().map(|each| each.name.clone()).collect();
    let chunks: HashSet<String> = bucket_names(&names).into_iter().map(|bucket| format!("{bucket}.chunks")).collect();
    let ticked = !args.collections.is_empty();
    let searchable: Vec<&Listed> = if ticked {
        listed.iter().filter(|each| args.collections.contains(&each.name)).collect()
    } else {
        listed
            .iter()
            .filter(|each| {
                !each.name.starts_with("system.") && !chunks.contains(&each.name) && (args.views || !each.view)
            })
            .collect()
    };
    let mut kept: Vec<&Listed> = if ticked {
        searchable.clone()
    } else {
        searchable
            .iter()
            .copied()
            .filter(|each| !args.exclusions.contains(&format!("{database}.{}", each.name)))
            .collect()
    };
    let excluded = searchable.len() - kept.len();
    kept.sort_by(|one, other| compare_names(&one.name, &other.name));
    let collections = kept
        .into_iter()
        .map(|each| SearchCollection {
            database: database.to_owned(),
            collection: each.name.clone(),
            view: each.view,
            estimate: None,
        })
        .collect();
    Kept { collections, excluded }
}

/// Where the replies of each step start, from the replies so far.
struct Layout {
    databases: Vec<String>,
    listed_at: usize,
    counts_at: usize,
}

fn layout_of(args: &CollectionsArgs, replies: &[Json]) -> Layout {
    let listed_at = usize::from(args.database.is_none());
    let databases = databases_of(args, replies);
    let counts_at = listed_at + databases.len();
    Layout { databases, listed_at, counts_at }
}

/// The replies from one place to another, as `slice` cuts them.
fn slice(replies: &[Json], from: usize, to: usize) -> &[Json] {
    let to = to.min(replies.len());
    replies.get(from.min(to)..to).unwrap_or_default()
}

/// The collections listed, in order, once every database was listed, with how many were left out; or a failure's
/// message.
fn listed_collections(args: &CollectionsArgs, replies: &[Json]) -> Result<Kept, String> {
    let layout = layout_of(args, replies);
    let listings = slice(replies, layout.listed_at, layout.counts_at);
    if let Some(failed) = listings.iter().find_map(failure_of) {
        return Err(failed);
    }
    let kept: Vec<Kept> = layout
        .databases
        .iter()
        .enumerate()
        .map(|(index, database)| kept_of(args, database, listings.get(index)))
        .collect();
    let excluded = excluded_databases(args, replies) + kept.iter().map(|each| each.excluded).sum::<usize>();
    Ok(Kept { collections: kept.into_iter().flat_map(|each| each.collections).collect(), excluded })
}

/// Feature: search.collections — what to send next, given every reply so far; nothing once the read is complete.
#[must_use]
pub fn next_requests(args: &Json, replies: &[Json]) -> Vec<ConnectionRequest> {
    let asked = args_of(args);
    let layout = layout_of(&asked, replies);
    if replies.len() < layout.listed_at {
        return Vec::new();
    }
    if replies.len() == layout.listed_at && asked.database.is_none() {
        return layout.databases.iter().map(|database| collections_request(&asked, database)).collect();
    }
    if replies.len() != layout.counts_at {
        return Vec::new();
    }
    match listed_collections(&asked, replies) {
        Ok(listed) => {
            listed.collections.iter().filter(|each| !each.view).map(|each| count_request(&asked, each)).collect()
        }
        Err(_) => Vec::new(),
    }
}

/// Feature: search.collections — the collections with their estimated counts and how many were left out because they
/// are excluded from searches, or the message of a listing that failed.
#[must_use]
pub fn parse_replies(replies: &[Json], args: &Json) -> CollectionsRead {
    let asked = args_of(args);
    let layout = layout_of(&asked, replies);
    let Kept { collections, excluded } = match listed_collections(&asked, replies) {
        Ok(listed) => listed,
        Err(message) => return CollectionsRead::Error { message },
    };
    let counts = slice(replies, layout.counts_at, replies.len());
    let mut next = 0;
    let counted = collections
        .into_iter()
        .map(|each| {
            if each.view {
                return each;
            }
            let reply = counts.get(next);
            let count = if failure_of_reply(reply).is_none() { reply.and_then(number_of) } else { None };
            next += 1;
            match count {
                Some(estimate) => SearchCollection { estimate: Some(estimate), ..each },
                None => each,
            }
        })
        .collect();
    CollectionsRead::Collections { collections: counted, excluded }
}

/// Feature: search.collections — [`parse_replies`] of the replies as the runner gives them.
///
/// # Errors
/// None: a listing that failed is the read's error.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&parse_replies(&replies, args)))
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

/// Feature: search.collections, as the runner starts it.
pub const COLLECTIONS: ReadFeature = ReadFeature { id: "search.collections", request: start, parse, after: None };

#[cfg(test)]
#[allow(clippy::panic, reason = "a test fails on a request of another kind")]
mod tests {
    use super::super::testing::{context_on, int, recorded};
    use super::super::types::first_input;
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use std::sync::Arc;

    fn mongo(each: &ConnectionRequest) -> MongoRequest {
        match &each.request {
            EngineRequest::Mongodb(request) => request.clone(),
            EngineRequest::Redis(_) => panic!("Expected a MongoDB request"),
        }
    }

    fn first(args: &Json) -> MongoRequest {
        match request(&context_on("search.collections"), args) {
            ReadRequest::Engine { requests, .. } => match requests.first() {
                Some(only) => mongo(only),
                None => panic!("Expected a request"),
            },
            ReadRequest::App { .. } => panic!("Expected a request"),
        }
    }

    fn listed() -> Json {
        json!([
            { "name": "fs.chunks", "type": "collection" },
            { "name": "fs.files", "type": "collection" },
            { "name": "orders", "type": "collection" },
            { "name": "system.views", "type": "collection" },
            { "name": "recent", "type": "view" },
        ])
    }

    fn shop_args(more: Json) -> Json {
        let mut args = json!({ "connection": "c-local", "database": "shop", "collections": [], "views": false, "fallback": "app" });
        if let (Json::Object(fields), Json::Object(more)) = (&mut args, more) {
            fields.extend(more);
        }
        args
    }

    fn every_database() -> Json {
        json!({ "connection": "c-local", "collections": [], "views": false, "fallback": "app" })
    }

    fn names(args: &Json, replies: &[Json]) -> Vec<String> {
        match parse_replies(replies, args) {
            CollectionsRead::Collections { collections, .. } => {
                collections.iter().map(|each| format!("{}.{}", each.database, each.collection)).collect()
            }
            CollectionsRead::Error { .. } => Vec::new(),
        }
    }

    fn sent(requests: &[ConnectionRequest], line: impl Fn(&MongoRequest) -> String) -> Vec<String> {
        requests.iter().map(mongo).map(|each| line(&each)).collect()
    }

    mod search_collections {
        use super::*;

        #[test]
        fn lists_the_databases_with_name_only_and_authorized_databases_for_every_database() {
            let sent = first(&every_database());
            assert_match(&sent, &json!({ "database": "admin", "method": "runCommand" }));
            assert_eq!(
                sent.arguments,
                [json!({ "listDatabases": int(1), "nameOnly": true, "authorizedDatabases": true })]
            );
        }

        #[test]
        fn reads_the_collections_of_crm_and_then_of_shop_and_sends_nothing_to_admin_config_and_local() {
            let databases: Vec<Json> =
                ["admin", "config", "local", "shop", "crm"].iter().map(|name| json!({ "name": name })).collect();
            let next = next_requests(&every_database(), &[json!({ "databases": databases, "ok": int(1) })]);
            assert_eq!(
                sent(&next, |each| format!("{} {}", each.method, each.database)),
                ["listCollections crm", "listCollections shop"]
            );
        }

        #[test]
        fn leaves_out_system_collections_the_chunks_of_a_bucket_and_the_views_when_views_is_off() {
            assert_eq!(names(&shop_args(json!({})), &[listed()]), ["shop.fs.files", "shop.orders"]);
        }

        #[test]
        fn reads_recent_too_with_views_on_after_orders_as_a_view_without_an_estimated_count() {
            let args = shop_args(json!({ "views": true }));
            let counts = next_requests(&args, &[listed()]);
            assert_eq!(
                sent(&counts, |each| format!("{} {}", each.method, each.collection.clone().unwrap_or_default())),
                ["estimatedDocumentCount fs.files", "estimatedDocumentCount orders"]
            );
            assert_json(
                &parse_replies(&[listed(), int(1), int(5000)], &args),
                &json!({
                    "kind": "collections",
                    "collections": [
                        { "database": "shop", "collection": "fs.files", "view": false, "estimate": 1 },
                        { "database": "shop", "collection": "orders", "view": false, "estimate": 5000 },
                        { "database": "shop", "collection": "recent", "view": true },
                    ],
                    "excluded": 0,
                }),
            );
        }

        #[test]
        fn reads_exactly_the_collections_ticked_a_view_and_the_chunks_of_a_bucket_included() {
            assert_eq!(
                names(&shop_args(json!({ "collections": ["recent", "fs.chunks"] })), &[listed()]),
                ["shop.fs.chunks", "shop.recent"]
            );
        }

        #[test]
        fn searches_the_database_of_the_connection_string_alone_when_the_user_may_not_list_the_databases() {
            let args = json!({ "connection": "c-local", "collections": [], "views": false, "fallback": "shop" });
            let refused = json!({ "kind": "error", "message": "not authorized on admin to execute command { listDatabases: 1 }" });
            assert_eq!(
                sent(&next_requests(&args, std::slice::from_ref(&refused)), |each| each.database.clone()),
                ["shop"]
            );
            assert_eq!(names(&args, &[refused, json!([{ "name": "orders", "type": "collection" }])]), ["shop.orders"]);
        }

        #[test]
        fn takes_the_database_the_connection_string_names_for_that_fallback() {
            let context = context_on("search.collections");
            let local = ConnectionId::from("c-local");
            assert_json(
                &collections_args(&context.state, &local, &first_input()),
                &json!({ "connection": "c-local", "views": false, "fallback": "app", "exclusions": [] }),
            );
            let input = SearchInput {
                database: Some("shop".to_owned()),
                collections: vec!["orders".to_owned()],
                ..first_input()
            };
            assert_match(
                &collections_args(&context.state, &local, &input),
                &json!({ "database": "shop", "collections": ["orders"] }),
            );
        }

        #[test]
        fn still_reads_a_collection_whose_estimated_document_count_fails_without_a_total() {
            let read = parse_replies(
                &[
                    json!([{ "name": "orders", "type": "collection" }]),
                    json!({ "kind": "error", "message": "timed out" }),
                ],
                &shop_args(json!({})),
            );
            assert_json(
                &read,
                &json!({
                    "kind": "collections",
                    "collections": [{ "database": "shop", "collection": "orders", "view": false }],
                    "excluded": 0,
                }),
            );
        }

        #[test]
        fn ends_with_the_server_message_when_the_collections_of_a_database_cannot_be_listed() {
            let message = "not authorized on shop to execute command { listCollections: 1 }";
            let failed = json!({ "kind": "error", "message": message });
            assert_json(
                &parse_replies(std::slice::from_ref(&failed), &shop_args(json!({}))),
                &json!({ "kind": "error", "message": message }),
            );
            assert_eq!(next_requests(&shop_args(json!({})), &[failed]), []);
        }

        #[test]
        fn reads_the_replies_recorded_from_mongodb_8_2() {
            assert_eq!(
                names(&every_database(), &recorded("listDatabases")),
                ["search-record.fs.files", "search-record.orders"]
            );
            let one = json!({
                "connection": "c-local", "database": "search-record", "collections": [], "views": true, "fallback": "app",
            });
            assert_json(
                &parse_replies(&recorded("collections"), &one),
                &json!({
                    "kind": "collections",
                    "collections": [
                        { "database": "search-record", "collection": "fs.files", "view": false, "estimate": 1 },
                        { "database": "search-record", "collection": "orders", "view": false, "estimate": 4 },
                        { "database": "search-record", "collection": "recent", "view": true },
                    ],
                    "excluded": 0,
                }),
            );
        }

        #[test]
        fn sends_nothing_more_once_the_counts_have_answered() {
            assert_eq!(next_requests(&shop_args(json!({})), &[listed(), int(1), int(2)]), []);
        }

        #[test]
        fn with_exclusions_crm_and_shop_orders_and_every_database_sends_nothing_to_crm_reads_fs_files_of_shop_alone_and_leaves_2_out()
         {
            let args = json!({
                "connection": "c-local", "collections": [], "views": false, "fallback": "app",
                "exclusions": ["crm", "shop.orders"],
            });
            let databases: Vec<Json> = ["admin", "crm", "shop"].iter().map(|name| json!({ "name": name })).collect();
            let listing = json!({ "databases": databases, "ok": int(1) });
            let next = next_requests(&args, std::slice::from_ref(&listing));
            assert_eq!(sent(&next, |each| format!("{} {}", each.method, each.database)), ["listCollections shop"]);
            assert_json(
                &parse_replies(&[listing, listed(), int(1)], &args),
                &json!({
                    "kind": "collections",
                    "collections": [{ "database": "shop", "collection": "fs.files", "view": false, "estimate": 1 }],
                    "excluded": 2,
                }),
            );
        }

        #[test]
        fn with_in_at_crm_excluded_reads_the_collections_of_crm_and_leaves_none_out() {
            let args = json!({
                "connection": "c-local", "database": "crm", "collections": [], "views": false, "fallback": "app",
                "exclusions": ["crm"],
            });
            assert_match(&first(&args), &json!({ "database": "crm", "method": "listCollections" }));
            assert_json(
                &parse_replies(&[json!([{ "name": "users", "type": "collection" }]), int(3)], &args),
                &json!({
                    "kind": "collections",
                    "collections": [{ "database": "crm", "collection": "users", "view": false, "estimate": 3 }],
                    "excluded": 0,
                }),
            );
        }

        #[test]
        fn counts_a_view_left_out_by_views_before_its_exclusion_as_not_excluded() {
            let args = shop_args(json!({ "exclusions": ["shop.fs.files", "shop.recent"] }));
            assert_json(
                &parse_replies(&[listed(), int(5)], &args),
                &json!({
                    "kind": "collections",
                    "collections": [{ "database": "shop", "collection": "orders", "view": false, "estimate": 5 }],
                    "excluded": 1,
                }),
            );
        }

        #[test]
        fn reads_a_ticked_collection_whatever_its_exclusion_and_leaves_nothing_out() {
            let args = shop_args(json!({ "collections": ["orders"], "exclusions": ["shop.orders"] }));
            assert_json(
                &parse_replies(&[listed(), int(5)], &args),
                &json!({
                    "kind": "collections",
                    "collections": [{ "database": "shop", "collection": "orders", "view": false, "estimate": 5 }],
                    "excluded": 0,
                }),
            );
        }

        #[test]
        fn takes_the_exclusions_of_the_connection_as_the_search_starts() {
            let context = context_on("search.collections");
            let mut state = (*context.state).clone();
            for each in &mut state.connections.saved {
                if each.saved.id.as_str() == "c-local" {
                    each.saved.exclusions = Some(vec!["archive".to_owned(), "shop.logs".to_owned()]);
                }
            }
            let state = Arc::new(state);
            assert_match(
                &collections_args(&state, &ConnectionId::from("c-local"), &first_input()),
                &json!({ "exclusions": ["archive", "shop.logs"] }),
            );
        }
    }
}
