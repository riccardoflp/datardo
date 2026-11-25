//! Ported from `src/features/tree/list-databases.ts`
//! Feature: tree.list-databases
//!
//! Reads the databases of a MongoDB connection with their sizes on disk, sorted by name. A user who may not list the
//! databases gets the database named in the connection string, or `test`, with no size, and no error.

use super::types::{MongoDatabase, compare_names, failure_of, is_object, number_of, text_arg};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::{AppState, JsNumber};
use serde_json::json;

/// How long the server may take, in ms (R9.2; Datardo's choice).
pub const LIST_TIME_LIMIT_MS: u64 = 10_000;

/// Feature: tree.list-databases, as the runner starts it.
pub const LIST_DATABASES: ReadFeature =
    ReadFeature { id: "tree.list-databases", request: start, parse: parse_json, after: None };

/// A text with its `%XX` escapes read as UTF-8, as JavaScript's `decodeURIComponent` reads it; `None` where it throws
/// (an escape that is not one, or bytes that are not UTF-8).
fn decode_uri_component(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte == b'%' {
            let digits = after.get(..2)?;
            let hex = std::str::from_utf8(digits).ok()?;
            if !hex.bytes().all(|digit| digit.is_ascii_hexdigit()) {
                return None;
            }
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = after.get(2..).unwrap_or_default();
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    String::from_utf8(bytes).ok()
}

/// The database a connection string names, as the driver reads it: `app` in `mongodb://ada@db1:27017/app?tls=true`.
#[must_use]
pub fn database_of_address(address: &str) -> Option<String> {
    let rest = address.strip_prefix("mongodb://").or_else(|| address.strip_prefix("mongodb+srv://")).unwrap_or(address);
    let (_, after) = rest.split_once('/')?;
    let path = after.split('?').next().unwrap_or_default();
    // A path that is not valid percent-encoding is the name as written: the driver would refuse it before this.
    let Some(name) = decode_uri_component(path) else {
        return Some(path.to_owned());
    };
    if name.is_empty() { None } else { Some(name) }
}

/// The arguments of this read for a saved connection: `{ connection, fallback }`, the database to show when listing
/// is refused.
#[must_use]
pub fn list_databases_args(state: &AppState, connection: &ConnectionId) -> Json {
    let address = saved_connection(&state.connections, connection).and_then(|view| view.address.as_deref());
    let fallback = database_of_address(address.unwrap_or_default()).unwrap_or_else(|| "test".to_owned());
    json!({ "connection": connection, "fallback": fallback })
}

/// `db.adminCommand({ listDatabases: 1, authorizedDatabases: true })`.
#[must_use]
pub fn list_databases_request() -> MongoRequest {
    MongoRequest {
        database: "admin".to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![json!({ "listDatabases": { "$numberInt": "1" }, "authorizedDatabases": true })],
        limit: None,
        time_limit_ms: Some(LIST_TIME_LIMIT_MS),
        session: None,
    }
}

/// Feature: tree.list-databases — the request, for `args.connection`.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_arg(args, "connection", "")),
            request: EngineRequest::Mongodb(list_databases_request()),
        }],
        // A user who may not list the databases gets the fallback, with no error shown (`parse`).
        failed_requests: Some(FailedRequests::AreReplies),
    }
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

/// The databases of a `listDatabases` reply, sorted by name.
#[must_use]
pub fn databases_of(reply: &Json) -> Vec<MongoDatabase> {
    let list = if is_object(reply) { reply.get("databases").and_then(Json::as_array) } else { None };
    let mut databases: Vec<MongoDatabase> = list
        .into_iter()
        .flatten()
        .filter(|each| is_object(each))
        .filter_map(|each| {
            let name = each.get("name")?.as_str()?.to_owned();
            let size_on_disk = each.get("sizeOnDisk").and_then(number_of).map(JsNumber);
            Some(MongoDatabase { name, size_on_disk })
        })
        .collect();
    databases.sort_by(|one, other| compare_names(&one.name, &other.name));
    databases
}

/// Feature: tree.list-databases — the databases with their `sizeOnDisk`, sorted by name; when the request was
/// refused, the database `args.fallback` (or `test`) alone, with no size.
#[must_use]
pub fn parse(replies: &[Reply], args: &Json) -> Vec<MongoDatabase> {
    let reply = replies.first().map_or(Json::Null, Reply::to_json);
    if failure_of(&reply).is_some() || !is_object(&reply) {
        let fallback = text_arg(args, "fallback", "test");
        let name = if fallback.is_empty() { "test".to_owned() } else { fallback };
        return vec![MongoDatabase { name, size_on_disk: None }];
    }
    databases_of(&reply)
}

#[allow(clippy::unnecessary_wraps)]
fn parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&parse(replies, args)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::testing::{context_of, default_state, failed, mongo_connection, recorded, state_of};

    fn names(databases: &[MongoDatabase]) -> Vec<&str> {
        databases.iter().map(|each| each.name.as_str()).collect()
    }

    fn local() -> ConnectionId {
        ConnectionId::from("c-local")
    }

    mod tree_list_databases {
        use super::*;

        #[test]
        fn asks_db_admin_command_list_databases_1_authorized_databases_true_on_admin() {
            let read =
                request(&context_of("tree.list-databases", default_state()), &json!({ "connection": "c-local" }));
            let requests = match read {
                ReadRequest::Engine { requests, .. } => requests,
                ReadRequest::App { .. } => Vec::new(),
            };
            assert_eq!(
                to_json(&requests.first().map(|each| &each.request)),
                json!({ "engine": "mongodb", "database": "admin", "method": "runCommand",
                        "arguments": [{ "listDatabases": { "$numberInt": "1" }, "authorizedDatabases": true }],
                        "timeLimitMs": 10_000 })
            );
        }

        #[test]
        fn gives_each_database_with_its_name_and_its_size_on_disk_sorted_by_name_recorded_from_mongodb_8_2() {
            let databases = parse(
                &[recorded(include_str!("../../../../test/fixtures/replies/mongodb-8.2-listDatabases-sizes.json"))],
                &Json::Null,
            );
            assert_eq!(names(&databases), ["admin", "config", "local", "tree_shop"]);
            assert_eq!(databases.get(3).map(to_json), Some(json!({ "name": "tree_shop", "sizeOnDisk": 53_248 })));
        }

        #[test]
        fn sorts_the_names_it_is_given_admin_config_and_local_among_the_others() {
            let reply = json!({ "databases": [{ "name": "shop" }, { "name": "admin" }, { "name": "local" }, { "name": "app" }] });
            assert_eq!(names(&parse(&[Reply::Mongo(reply)], &Json::Null)), ["admin", "app", "local", "shop"]);
        }

        #[test]
        fn a_user_who_may_not_list_the_databases_gets_the_database_of_the_connection_string_with_no_size_and_no_error()
        {
            let args = list_databases_args(&default_state(), &local());
            assert_eq!(args, json!({ "connection": "c-local", "fallback": "app" }));
            let refused = failed("not authorized on admin to execute command { listDatabases: 1 }");
            assert_eq!(to_json(&parse(&[refused], &args)), json!([{ "name": "app" }]));
        }

        #[test]
        fn with_no_database_in_the_connection_string_the_database_test() {
            let state =
                state_of(&[mongo_connection(json!({ "address": "mongodb://db1:27017/?tls=true" }))], "connected");
            let args = list_databases_args(&state, &local());
            assert_eq!(to_json(&parse(&[failed("Unauthorized")], &args)), json!([{ "name": "test" }]));
            assert_eq!(
                database_of_address("mongodb+srv://ada@cluster0.example.net/shop%2Dprod?retryWrites=true"),
                Some("shop-prod".to_owned())
            );
            assert_eq!(database_of_address("mongodb://db1/sh%ZZop"), Some("sh%ZZop".to_owned()));
            assert_eq!(database_of_address("mongodb://db1/%C3%A9t%C3%A9"), Some("été".to_owned()));
            assert_eq!(database_of_address("mongodb://db1/%C3"), Some("%C3".to_owned()));
            assert_eq!(database_of_address("mongodb://db1"), None);
        }

        #[test]
        fn a_user_with_roles_on_some_databases_only_gets_those_the_server_lists() {
            let reply = json!({ "databases": [{ "name": "shop", "sizeOnDisk": 4096 }], "ok": 1 });
            assert_eq!(names(&parse(&[Reply::Mongo(reply)], &Json::Null)), ["shop"]);
        }

        #[test]
        fn a_deployment_with_no_database_gives_an_empty_list_which_the_tree_shows_as_no_databases() {
            // The view of the tree (`tree.mongodb`) is ported with its own file.
            assert!(parse(&[Reply::Mongo(json!({ "databases": [], "ok": 1 }))], &Json::Null).is_empty());
        }

        #[test]
        fn on_a_sharded_cluster_the_sizes_are_the_totals_list_databases_gives() {
            let reply = json!({ "databases": [{ "name": "shop", "sizeOnDisk": { "$numberLong": "3221225472" },
                                               "shards": { "a": 1, "b": 2 } }] });
            assert_eq!(
                to_json(&parse(&[Reply::Mongo(reply)], &Json::Null)),
                json!([{ "name": "shop", "sizeOnDisk": 3_221_225_472_u64 }])
            );
        }

        #[test]
        fn a_refused_list_databases_is_given_to_parse_which_falls_back_to_the_database_of_the_address() {
            let read =
                request(&context_of("tree.list-databases", default_state()), &json!({ "connection": "c-local" }));
            assert!(matches!(read, ReadRequest::Engine { failed_requests: Some(FailedRequests::AreReplies), .. }));
        }
    }
}
