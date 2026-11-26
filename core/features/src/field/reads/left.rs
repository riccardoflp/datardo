//! Ported from `src/features/field/reads/left.ts`
//! The count after a conversion of the values still not converted (`field.convert-type`, **Reads**): the filter of
//! `field.convert-plan` counted again. Started by what follows the conversion, it adds *`<j>` values couldn't be
//! converted and kept their type.* when some are left, and nothing otherwise. A read of its own, named as a variant of
//! the feature that starts it.

use crate::field::text;
use crate::field::types::{COUNT_TIME_LIMIT_MS, FieldPlace, JsonDocument, document_of, number_of};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{After, Context, Decided, Level, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, js_number};
use datardo_shared::target::Target;
use serde_json::json;

/// The identifier the runner knows this read by.
pub const LEFT_READ: &str = "field.convert-type:left";

/// What follows a conversion: the count of the values left, with the filter of `field.convert-plan`.
#[must_use]
pub fn left_after(place: &FieldPlace, filter: &JsonDocument) -> After {
    After::Start {
        feature: FeatureId::from(LEFT_READ),
        target: Target::Collection {
            connection: place.connection.saved.id.clone(),
            database: place.database.clone(),
            collection: place.collection.clone(),
        },
        args: Some(json!({
            "connection": place.connection.saved.id,
            "database": place.database,
            "collection": place.collection,
            "filter": filter,
        })),
    }
}

fn text_of(args: &Json, name: &str) -> String {
    document_of(args).and_then(|fields| fields.get(name)).and_then(Json::as_str).unwrap_or_default().to_owned()
}

/// `db.people.countDocuments(<filter>)`, for `{ connection, database, collection, filter }`.
///
/// # Errors
/// Never: the request is always made.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let filter = document_of(args).and_then(|fields| fields.get("filter")).and_then(document_of).cloned();
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_of(args, "connection")),
            request: EngineRequest::Mongodb(MongoRequest {
                database: text_of(args, "database"),
                collection: Some(text_of(args, "collection")),
                method: "countDocuments".to_owned(),
                arguments: vec![Json::Object(filter.unwrap_or_default())],
                limit: None,
                time_limit_ms: Some(COUNT_TIME_LIMIT_MS),
                session: None,
            }),
        }],
        failed_requests: None,
    }))
}

/// The number of values left; 0 when the reply is not a number.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let first = replies.first().map(Reply::to_json);
    Ok(js_number(number_of(first.as_ref()).unwrap_or(0.0)))
}

/// The notification of the values left, when there are some.
#[must_use]
pub fn after(result: &Json, _context: &Context) -> Vec<After> {
    let left = result.as_f64().unwrap_or(0.0);
    if left > 0.0 {
        vec![After::Notify {
            level: Level::Warning,
            text: text::convert::not_converted(left),
            actions: None,
            details: None,
            element: None,
        }]
    } else {
        Vec::new()
    }
}

/// The read, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: LEFT_READ, request, parse, after: Some(after) };
