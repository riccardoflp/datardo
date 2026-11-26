//! What the tests of the search area start the features from, as `test/unit/search/context.ts`: the connection Local
//! (and the read-only Production), values of every BSON type as canonical Extended JSON, the replies recorded from
//! MongoDB 8.2, and readers of what a feature returns.

use crate::connection::testing::{context_of, mongo_connection, redis_connection, state_of};
use crate::query::mongosh::ejson::JsonObject;
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::Context;
use datardo_shared::js::date_parse;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// Local, a MongoDB connection whose connection string names the database `app`.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(&json!({}))
}

/// Production, a read-only MongoDB connection.
pub(crate) fn production() -> ConnectionView {
    mongo_connection(&json!({ "id": "c-prod", "name": "Production", "readOnly": true }))
}

/// A Redis connection, which has no Search documents page.
pub(crate) fn cache() -> ConnectionView {
    redis_connection(&json!({}))
}

/// A context of the feature on the connection Local, at a fixed time.
pub(crate) fn context_on(feature: &str) -> Context {
    let mut context = context_of(
        feature,
        state_of(&[local(), production(), cache()]),
        Target::Connection { connection: local().saved.id },
    );
    // `Date.UTC(2026, 10, 19, 9)`.
    context.now = 1_795_078_800_000.0;
    context
}

/// `Int32` as canonical Extended JSON.
pub(crate) fn int(value: i64) -> Json {
    json!({ "$numberInt": value.to_string() })
}

/// `Int64` as canonical Extended JSON.
pub(crate) fn long(digits: &str) -> Json {
    json!({ "$numberLong": digits })
}

/// `Decimal128` as canonical Extended JSON.
pub(crate) fn decimal(digits: &str) -> Json {
    json!({ "$numberDecimal": digits })
}

/// An `ObjectId` as canonical Extended JSON.
pub(crate) fn object_id(hex: &str) -> Json {
    json!({ "$oid": hex })
}

/// A date as canonical Extended JSON.
pub(crate) fn date(iso: &str) -> Json {
    json!({ "$date": { "$numberLong": datardo_shared::text_units::js_number_text(date_parse(iso)) } })
}

/// A UUID (binary of subtype 4) as canonical Extended JSON.
pub(crate) fn uuid(text: &str) -> Json {
    let hex = text.replace('-', "");
    let bytes: Vec<u8> =
        (0..hex.len() / 2).filter_map(|at| u8::from_str_radix(hex.get(at * 2..at * 2 + 2)?, 16).ok()).collect();
    json!({ "$binary": { "base64": datardo_shared::js::base64_encode(&bytes), "subType": "04" } })
}

/// The replies of MongoDB 8.2 recorded by `test/integration/search/record-replies.test.ts`.
pub(crate) fn recorded(name: &str) -> Vec<Json> {
    let text = match name {
        "collections" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-search-collections.json"),
        "find-orders" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-search-find-orders.json"),
        "listDatabases" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-search-listDatabases.json"),
        _ => "[]",
    };
    serde_json::from_str(text).unwrap_or_default()
}

/// A document written as JSON.
pub(crate) fn document(value: Json) -> JsonObject {
    match value {
        Json::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}
