//! Ported from `src/features/manage/read-options.ts`
//! Feature: manage.read-options
//!
//! What MongoDB reports about one collection or view: whether it exists, its type, and its options, among them the
//! definition of a view and the validation rules of a collection. The options keep the canonical Extended JSON the
//! engine gives, so that a date stays a date and a 32-bit integer stays one when they are written back.

use super::types::{JsonDocument, as_document, mongo_request};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_entries, json_to_number};
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How long the server may take, in ms (R9.2; Datardo's choice, as the tree's lists).
pub const READ_TIME_LIMIT_MS: u64 = 10_000;

/// The types of what `listCollections` lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollectionType {
    /// A collection.
    Collection,
    /// A view.
    View,
    /// A time series collection.
    Timeseries,
}

/// What `manage.read-options` gives: the collection or view with its options, or *not found*.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CollectionOptions {
    /// No collection or view of that name.
    NotFound,
    /// The collection or view.
    Found {
        /// Its type.
        #[serde(rename = "type")]
        type_: CollectionType,
        /// Its options.
        options: JsonDocument,
    },
}

fn text_arg<'a>(args: &'a Json, name: &str) -> &'a str {
    as_document(Some(args)).and_then(|args| args.get(name)).and_then(Json::as_str).unwrap_or("")
}

/// Feature: manage.read-options — `db.getCollectionInfos({ name: "orders" })` for `{ connection, database, collection
/// }`.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadRequest> {
    let collection = text_arg(args, "collection");
    if collection.is_empty() {
        return Err(Failure::new("manage.read-options needs { connection, database, collection }."));
    }
    let database = text_arg(args, "database");
    let mut request = mongo_request(database, None, "listCollections", vec![json!({ "name": collection })]);
    request.time_limit_ms = Some(READ_TIME_LIMIT_MS);
    Ok(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_arg(args, "connection")),
            request: EngineRequest::Mongodb(request),
        }],
        failed_requests: None,
    })
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    request(context, args).map(ReadStart::Request)
}

fn failure_of(reply: Option<&Json>) -> Option<String> {
    let reply = as_document(reply)?;
    if reply.get("kind").and_then(Json::as_str) == Some("error")
        && let Some(Json::String(message)) = reply.get("message")
    {
        return Some(message.clone());
    }
    let ok = reply.get("ok");
    let failed = ok.and_then(Json::as_f64) == Some(0.0)
        || as_document(ok).is_some_and(|ok| json_to_number(js_entries(ok).first().map(|(_, value)| *value)) == 0.0);
    failed.then(|| match reply.get("errmsg") {
        Some(Json::String(message)) => message.clone(),
        _ => "The server refused the command.".to_owned(),
    })
}

fn type_of(value: Option<&Json>) -> CollectionType {
    match value.and_then(Json::as_str) {
        Some("view") => CollectionType::View,
        Some("timeseries") => CollectionType::Timeseries,
        _ => CollectionType::Collection,
    }
}

/// Feature: manage.read-options — the first collection listed, or *not found* when none is. A request that failed
/// fails the read with the server's message, which the section shows with **Reload**.
pub fn parse(replies: &[Reply]) -> Decided<CollectionOptions> {
    let reply = replies.first().map(Reply::to_json);
    if let Some(failure) = failure_of(reply.as_ref()) {
        return Err(Failure::new(failure));
    }
    let info = match &reply {
        Some(Json::Array(listed)) => listed.iter().find_map(|each| as_document(Some(each))),
        _ => None,
    };
    let Some(info) = info else {
        return Ok(CollectionOptions::NotFound);
    };
    let options = as_document(info.get("options")).cloned().unwrap_or_default();
    Ok(CollectionOptions::Found { type_: type_of(info.get("type")), options })
}

fn parse_json(replies: &[Reply], _args: &Json) -> Decided<Json> {
    parse(replies).map(|options| to_json(&options))
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature =
    ReadFeature { id: "manage.read-options", request: start, parse: parse_json, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::manage::testing::{manage_context, recorded_options};

    fn found(options: CollectionOptions) -> JsonDocument {
        match options {
            CollectionOptions::Found { options, .. } => options,
            CollectionOptions::NotFound => panic!("Expected a collection."),
        }
    }

    fn parsed(name: &str) -> CollectionOptions {
        parse(&[Reply::Mongo(recorded_options(name))]).unwrap()
    }

    mod manage_read_options {
        use super::*;

        #[test]
        fn sends_db_get_collection_infos_name_orders() {
            let read = request(
                &manage_context("manage.read-options", vec![], None),
                &json!({ "connection": "c-local", "database": "shop", "collection": "orders" }),
            )
            .unwrap();
            assert_json(
                &read,
                &json!({
                    "kind": "engine",
                    "requests": [
                        {
                            "connection": "c-local",
                            "request": {
                                "engine": "mongodb",
                                "database": "shop",
                                "method": "listCollections",
                                "arguments": [{ "name": "orders" }],
                                "timeLimitMs": 10_000,
                            },
                        },
                    ],
                }),
            );
        }

        #[test]
        fn gives_the_options_of_a_view_on_orders_with_its_match() {
            let view = parsed("view");
            let CollectionOptions::Found { type_, options } = view else { panic!("Expected a collection.") };
            assert_eq!(type_, CollectionType::View);
            assert_eq!(options["viewOn"], json!("orders"));
            assert_json(&options["pipeline"], &json!([{ "$match": { "status": "paid" } }]));
        }

        #[test]
        fn gives_not_found_for_a_name_that_no_longer_exists() {
            assert_json(&parsed("missing"), &json!({ "kind": "not-found" }));
        }

        #[test]
        fn keeps_a_date_inside_a_validator_as_a_date() {
            let options = found(parsed("validator"));
            assert_eq!(
                options["validator"]["createdAt"],
                json!({ "$gte": { "$date": { "$numberLong": "1704067200000" } } })
            );
        }

        #[test]
        fn fails_the_read_with_the_message_of_the_server() {
            let failed = parse(&[Reply::Mongo(json!({ "kind": "error", "message": "not authorized on shop" }))]);
            assert!(failed.unwrap_err().message.contains("not authorized on shop"));
        }
    }
}
