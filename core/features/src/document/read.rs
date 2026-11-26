//! Ported from `src/features/document/read.ts`
//! Feature: document.read. Reads one document by its `_id` exactly as it is stored, for the features that edit it,
//! compare it or write it back: `db.orders.find({ _id: ObjectId("…") })`, at most one document, or with a projection
//! of one top-level field when only one value is wanted. The engine reads values without promoting them, so an
//! `Int32`, a `Double` and a `Long` stay apart and a regular expression stays a BSON one. An `_id` that is a number is
//! matched by value, as the server compares numbers: `1` finds the document whose `_id` is `Double(1)`.
//!
//! Started with `{ connection, database, collection, id, field? }`, the `_id` as canonical Extended JSON; the
//! collection is the target's when the arguments do not name one.

use super::types::{DocumentPlace, JsonRecord, text_arg};
use super::write::steps::id_filter;
use super::write::values::reply_documents;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Answers, Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How long the read may take on the server, in milliseconds (Datardo's choice, R9.2).
pub const READ_TIME_LIMIT_MS: u64 = 30_000;

/// What `document.read` is started with.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ReadArgs {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The `_id`, as canonical Extended JSON.
    pub id: Json,
    /// The top-level field to read alone, besides `_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

/// The arguments that read the document with `_id` `id` of a place, or only its top-level field `field`.
#[must_use]
pub fn read_args(place: &DocumentPlace, id: &Json, field: Option<&str>) -> Json {
    let mut args = json!({
        "connection": place.connection,
        "database": place.database,
        "collection": place.collection,
        "id": id,
    });
    if let (Some(field), Json::Object(fields)) = (field, &mut args) {
        fields.insert("field".to_owned(), Json::from(field));
    }
    args
}

/// The top-level field of a field path: `items` of `items.2.qty`.
#[must_use]
pub fn top_field(path: &str) -> &str {
    path.split('.').next().unwrap_or(path)
}

fn args_of(args: &Json, context: &Context) -> Result<ReadArgs, Failure> {
    let empty = JsonRecord::new();
    let fields = args.as_object().unwrap_or(&empty);
    let target = match &context.target {
        Target::Collection { connection, database, collection } => Some((connection, database, collection)),
        _ => None,
    };
    let id = fields.get("id").ok_or_else(|| Failure::new("document.read is started with the _id of a document."))?;
    let named =
        |name: &str, of_target: Option<&str>| text_arg(fields, name).or(of_target).unwrap_or_default().to_owned();
    Ok(ReadArgs {
        connection: named("connection", target.map(|(connection, _, _)| connection.as_str())),
        database: named("database", target.map(|(_, database, _)| database.as_str())),
        collection: named("collection", target.map(|(_, _, collection)| collection.as_str())),
        id: id.clone(),
        field: text_arg(fields, "field").map(str::to_owned),
    })
}

/// Feature: document.read — the `find` of one document by `_id`.
///
/// # Errors
/// When the arguments hold no `_id`.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = args_of(args, context)?;
    let mut arguments = vec![id_filter(&asked.id)];
    if let Some(field) = &asked.field {
        let mut projection = serde_json::Map::new();
        projection.insert(field.clone(), json!({ "$numberInt": "1" }));
        arguments.push(json!({ "projection": projection }));
    }
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(asked.connection.as_str()),
            request: EngineRequest::Mongodb(MongoRequest {
                database: asked.database,
                collection: Some(asked.collection),
                method: "find".to_owned(),
                arguments,
                limit: Some(1),
                time_limit_ms: Some(READ_TIME_LIMIT_MS),
                session: None,
            }),
        }],
        failed_requests: None,
    }))
}

/// The document of the reply of the `find`, as canonical Extended JSON, or `null` when no document has that `_id`.
#[must_use]
pub fn document_of_reply(reply: Option<&Json>) -> Json {
    reply_documents(reply).first().map_or(Json::Null, |document| Json::Object((*document).clone()))
}

/// Feature: document.read — the document as canonical Extended JSON, or `null` when no document has that `_id`.
///
/// # Errors
/// Never: a reply that holds no document is `null`.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(document_of_reply(replies.first().map(Reply::to_json).as_ref()))
}

/// The document a feature asked `document.read` for, under `key` of its answers: `None` when there was none.
#[must_use]
pub fn read_document<'a>(answers: &'a Answers, key: &str) -> Option<&'a JsonRecord> {
    answers.get(key).and_then(Json::as_object)
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "document.read", request, parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{assert_match, double, int, local, long, object_id, on_orders, recorded};
    use serde_json::json;

    fn parsed(name: &str) -> Json {
        parse(&[Reply::Mongo(recorded(name))], &Json::Null).unwrap_or_default()
    }

    fn requested(args: Json) -> Json {
        match request(&on_orders("document.read"), &args) {
            Ok(ReadStart::Request(ReadRequest::Engine { requests, .. })) => datardo_shared::json::to_json(&requests),
            other => json!(format!("{other:?}")),
        }
    }

    mod document_read {
        use super::*;

        #[test]
        fn returns_a_document_with_int32_double_and_long_apart_and_every_other_type_as_stored() {
            let stored = parsed("find-types");
            assert_eq!(stored["qty"], int(3));
            assert_eq!(stored["price"], double("5.5"));
            assert_eq!(stored["big"], long("9007199254740993"));
            assert_eq!(stored["amount"], json!({ "$numberDecimal": "1.10" }));
            assert_eq!(stored["pattern"], json!({ "$regularExpression": { "pattern": "^a", "options": "i" } }));
        }

        #[test]
        fn matches_an_id_that_is_a_number_by_value_1_finds_the_document_whose_id_is_double_1() {
            assert_eq!(parsed("find-double-id"), json!({ "_id": double("1.0"), "name": "Double id" }));
        }

        #[test]
        fn gives_nothing_not_an_error_for_an_id_no_document_has() {
            assert_eq!(parsed("find-missing"), Json::Null);
        }

        #[test]
        fn reads_only_id_and_qty_with_the_projection_qty_1() {
            let args = json!({
                "connection": local().saved.id,
                "database": "shop",
                "collection": "orders",
                "id": int(7),
                "field": "qty",
            });
            assert_match(
                &requested(args)[0]["request"],
                &json!({
                    "method": "find",
                    "arguments": [{ "_id": int(7) }, { "projection": { "qty": int(1) } }],
                    "limit": 1,
                }),
            );
            assert_eq!(parsed("find-projection"), json!({ "_id": int(7), "qty": int(3) }));
        }

        #[test]
        fn reads_the_whole_document_by_its_id_at_most_one_from_the_target_when_the_arguments_name_no_collection() {
            let id = object_id("65f1c0de9a7b4e00012f3a2c");
            assert_match(
                &requested(json!({ "id": id }))[0],
                &json!({
                    "connection": local().saved.id,
                    "request": { "database": "shop", "collection": "orders", "arguments": [{ "_id": id }] },
                }),
            );
        }
    }
}
