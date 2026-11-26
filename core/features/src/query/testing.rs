//! What the unit tests of the query area build their contexts and values from: a collection tab on `shop.orders`
//! (`test/unit/query/context.ts`), one value of every BSON type (`test/unit/query/values.ts`), and the answers the
//! TypeScript gave to many texts and values, recorded in `tests/fixtures/query/mongosh.json`.

use datardo_shared::feature::{Context, Platform, StartedBy};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::{date_parse, js_number_text};
use datardo_shared::json::Json;
use datardo_shared::state::initial_state;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::{Arc, OnceLock};

/// The time of the tests: 2026-11-17, in ms.
pub(crate) const NOW: f64 = 1_763_400_000_000.0;

/// The collection `shop.orders` of the connection Local.
pub(crate) fn orders() -> Target {
    Target::Collection {
        connection: ConnectionId::from("c-local"),
        database: "shop".to_owned(),
        collection: "orders".to_owned(),
    }
}

/// A context of the feature on `shop.orders`.
pub(crate) fn context_of(feature: &str) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: NOW,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: orders(),
        state: Arc::new(initial_state()),
        zone: datardo_shared::zone::LocalZone::UTC,
    }
}

/// A context of the feature on `shop.orders`, with these settings changed (`stateWithSettings`).
pub(crate) fn context_with_settings(feature: &str, stored: Json) -> Context {
    let mut state = initial_state();
    state.settings.stored = serde_json::from_value(stored).unwrap_or_else(|error| panic!("settings: {error}"));
    Context { state: Arc::new(state), ..context_of(feature) }
}

/// What the TypeScript gave, recorded by running it.
pub(crate) fn recorded() -> &'static Json {
    static RECORDED: OnceLock<Json> = OnceLock::new();
    RECORDED.get_or_init(|| {
        serde_json::from_str(include_str!("../../tests/fixtures/query/mongosh.json"))
            .unwrap_or_else(|error| panic!("mongosh.json: {error}"))
    })
}

/// One value of every BSON type, by a name that says it, as the driver's BSON library writes them.
pub(crate) fn every_type() -> &'static Json {
    &recorded()["everyType"]
}

/// An `Int32` as canonical Extended JSON.
pub(crate) fn int32_value(value: i64) -> Json {
    json!({ "$numberInt": value.to_string() })
}

/// An `Int64` as canonical Extended JSON.
pub(crate) fn int64_value(digits: &str) -> Json {
    json!({ "$numberLong": digits })
}

/// A date of an ISO text as canonical Extended JSON.
pub(crate) fn canonical_date(iso: &str) -> Json {
    json!({ "$date": { "$numberLong": js_number_text(date_parse(iso)) } })
}
