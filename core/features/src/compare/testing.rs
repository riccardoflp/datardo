//! What the tests of the compare area start the features from (`test/unit/compare/context.ts`): `shop.orders` of
//! Local on the left and of Production on the right, values as canonical Extended JSON, and the replies recorded from
//! MongoDB 8.2.

use crate::connection::testing::{context_of, mongo_connection, state_of};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::Context;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// Local, a MongoDB connection that writes and keeps its undo history.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(&json!({}))
}

/// Production, a MongoDB connection that writes.
pub(crate) fn production() -> ConnectionView {
    mongo_connection(&json!({ "id": "c-prod", "name": "Production" }))
}

/// The left side: `shop.orders` of Local.
pub(crate) fn left_side() -> Json {
    json!({ "connection": "c-local", "database": "shop", "collection": "orders", "view": false })
}

/// The right side: `shop.orders` of Production.
pub(crate) fn right_side() -> Json {
    json!({ "connection": "c-prod", "database": "shop", "collection": "orders", "view": false })
}

/// Production, read-only.
pub(crate) fn production_read_only() -> ConnectionView {
    mongo_connection(&json!({ "id": "c-prod", "name": "Production", "readOnly": true }))
}

/// A context of a feature with Local and Production saved, on `shop.orders` of Local, at 2026-11-18 09:00 UTC.
pub(crate) fn context_with(feature: &str) -> Context {
    context_on(feature, &[local(), production()], json!({}))
}

/// A context of a feature with these connections saved and these settings changed, on `shop.orders` of Local, at
/// 2026-11-18 09:00 UTC.
pub(crate) fn context_on(feature: &str, saved: &[ConnectionView], settings: Json) -> Context {
    let target = Target::Collection {
        connection: "c-local".into(),
        database: "shop".to_owned(),
        collection: "orders".to_owned(),
    };
    let mut state = state_of(saved);
    state.settings.stored = serde_json::from_value(settings).unwrap_or_else(|error| panic!("settings: {error}"));
    let mut context = context_of(feature, state, target);
    context.now = 1_794_992_400_000.0;
    context
}

/// An `Int32`.
pub(crate) fn int(value: i64) -> Json {
    json!({ "$numberInt": value.to_string() })
}

/// A `Double`.
pub(crate) fn double(written: &str) -> Json {
    json!({ "$numberDouble": written })
}

/// The answers of a feature started with these arguments, and the answers and reads given so far.
pub(crate) fn started(args: Json, more: Json) -> datardo_shared::feature::Answers {
    let mut answers = datardo_shared::feature::first_answers(args);
    if let Json::Object(more) = more {
        answers.extend(more);
    }
    answers
}

/// A reply of MongoDB 8.2 recorded by `test/integration/compare/record-replies.test.ts`.
pub(crate) fn recorded(name: &str) -> Json {
    let text = match name {
        "details" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-compare-details.json"),
        "find-left" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-compare-find-left.json"),
        "find-right" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-compare-find-right.json"),
        "findOne" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-compare-findOne.json"),
        "findOne-missing" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-compare-findOne-missing.json"),
        other => panic!("no recorded reply {other}"),
    };
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{name}: {error}"))
}
