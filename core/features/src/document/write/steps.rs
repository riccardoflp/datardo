//! Ported from `src/features/document/write/steps.ts`
//! The calls the document area sends to MongoDB, and the steps of its writes, written as `runner.step-text` writes them
//! (`db.people.deleteOne({ _id: 7 })`), so that the confirmation shows them exactly as they are sent.

use super::super::types::{DocumentPlace, collection_target};
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{EngineStep, Step};
use datardo_shared::js::json_text;
use datardo_shared::json::Json;
use serde_json::json;
use std::collections::HashSet;

/// How long a write of one document may take on the server, in milliseconds (Datardo's choice, R9.2).
pub const ONE_WRITE_TIME_LIMIT_MS: u64 = 30_000;

/// How long a write of many documents may take on the server, in milliseconds (Datardo's choice, R9.2).
pub const MANY_WRITE_TIME_LIMIT_MS: u64 = 600_000;

/// A call to a method of the collection of a place: `db.orders.updateOne(…)`.
#[must_use]
pub fn collection_request(place: &DocumentPlace, method: &str, args: Vec<Json>, time_limit_ms: u64) -> MongoRequest {
    MongoRequest {
        database: place.database.clone(),
        collection: Some(place.collection.clone()),
        method: method.to_owned(),
        arguments: args,
        limit: None,
        time_limit_ms: Some(time_limit_ms),
        session: None,
    }
}

/// The step that sends a write to the collection of a place, with its text as the confirmation and the Log show it.
#[must_use]
pub fn write_step(place: &DocumentPlace, request: MongoRequest) -> Step {
    let request = EngineRequest::Mongodb(request);
    let text = step_text(StepToWrite::Engine(&request), Some(&collection_target(place)));
    Step::Engine(EngineStep {
        text,
        on_failure: None,
        group: None,
        connection: place.connection.clone(),
        request,
        writes: true,
        fed: None,
    })
}

/// The filter of one document by its `_id`.
#[must_use]
pub fn id_filter(id: &Json) -> Json {
    json!({ "_id": id })
}

/// The filter of the documents with these `_id`s: `{ _id: { $in: [1, 2, 3] } }`.
#[must_use]
pub fn ids_filter(ids: &[Json]) -> Json {
    json!({ "_id": { "$in": ids } })
}

/// The `_id`s once each, in their first order: two sub-rows of one document name it once.
#[must_use]
pub fn distinct_ids(ids: &[Json]) -> Vec<Json> {
    let mut seen = HashSet::new();
    ids.iter().filter(|id| seen.insert(json_text(id))).cloned().collect()
}
