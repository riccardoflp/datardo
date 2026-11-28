//! Ported from `src/features/manage/validation.ts`
//! Feature: manage.validation
//!
//! The Validation section of a collection's tab: the validator, the validation level and the validation action in an
//! editor, where they are changed and saved (`manage.edit-validation`). For a collection without rules, a random sample
//! of 1,000 documents is read, summarized by `schema.analyze`, and turned into a `$jsonSchema` proposed in the editor
//! (`manage.generate-json-schema`). The window draws it (`src/features/manage/validation.ts`); `plan` is what **Edit
//! validation rules…** starts.

use super::definition::{open_section, other_kind};
use super::text;
use super::types::{known_place, mongo_request, namespace_of, pick_collection, place_of};
use crate::nav::types::app_plan;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Answers, Context, Decided, Failure, OperationFeature, Outcome, run};
use serde_json::json;

/// The section's name, as `tab.open` and `tab.activate` take it.
pub const VALIDATION_SECTION: &str = "validation";

/// How many documents are sampled to propose rules.
pub const SAMPLE_SIZE: u64 = 1000;

/// How long the sample may take, in ms (the card's 60 seconds).
pub const SAMPLE_TIME_LIMIT_MS: u64 = 60_000;

/// The sample read for a collection without rules: `db.orders.aggregate([{ $sample: { size: 1000 } }])`.
#[must_use]
pub fn sample_request(database: &str, collection: &str) -> MongoRequest {
    let mut request =
        mongo_request(database, Some(collection), "aggregate", vec![json!([{ "$sample": { "size": SAMPLE_SIZE } }])]);
    request.time_limit_ms = Some(SAMPLE_TIME_LIMIT_MS);
    request
}

/// Feature: manage.validation — **Edit validation rules…**: the collection's tab opens on its Validation section.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(started) = place_of(context, answers) else {
        return Err(Failure::new("manage.validation needs a connection."));
    };
    let on_collection = other_kind(started, true);
    if let Some(picking) =
        pick_collection(&on_collection, answers, text::section::PICK_COLLECTION, &["collection", "timeseries"])
    {
        return Ok(picking);
    }
    let place = known_place(on_collection)?;
    let title = text::section::validation_title(&namespace_of(&place.database, &place.collection));
    Ok(run(app_plan(&title, vec![], vec![open_section(&place, VALIDATION_SECTION, false)])))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.validation", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, decided, plan_of};
    use crate::manage::testing::{manage_context, started};
    use datardo_shared::engine_request::EngineRequest;

    mod manage_validation {
        use super::*;

        #[test]
        fn reads_a_sample_of_1_000_documents_for_a_collection_without_rules() {
            assert_json(
                &EngineRequest::Mongodb(sample_request("shop", "orders")),
                &json!({
                    "engine": "mongodb",
                    "database": "shop",
                    "collection": "orders",
                    "method": "aggregate",
                    "arguments": [[{ "$sample": { "size": 1000 } }]],
                    "timeLimitMs": 60_000,
                }),
            );
        }

        #[test]
        fn sends_nothing_to_change_the_collection_opening_the_section_only_reads() {
            let context = manage_context("manage.validation", vec![], None);
            let opened = plan_of(&decided(plan(
                &context,
                &started(json!({ "database": "shop", "collection": "orders" }), json!({})),
            )));
            assert_eq!(opened["steps"], json!([]));
            assert_eq!(
                opened["after"],
                json!([
                    {
                        "kind": "start",
                        "feature": "tab.open",
                        "target": { "kind": "connection", "connection": "c-local" },
                        "args": {
                            "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                            "section": "validation",
                        },
                    },
                ])
            );
        }
    }
}
