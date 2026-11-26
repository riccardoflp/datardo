//! Ported from `src/features/watch/pipeline.ts`
//! Feature: watch.pipeline
//!
//! Turns the text of **Filter**, in mongosh syntax, into the pipeline of the change stream: no stage for an empty text,
//! one `$match` for a document, the stages themselves for a list of the stages a change stream accepts. Values keep
//! their types, as canonical Extended JSON.

use super::text::pipeline_text;
use crate::aggregate::mongosh::format::is_typed_value;
use crate::aggregate::mongosh::parse::parsed_value;
use crate::js_like::js_entries;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_trim;

/// The stages a change stream accepts.
pub const STREAM_STAGES: [&str; 8] =
    ["$match", "$project", "$addFields", "$set", "$unset", "$replaceRoot", "$replaceWith", "$redact"];

/// The pipeline, or the message of why the text is not one.
pub type WatchPipeline = Result<Vec<JsonObject>, String>;

/// The value as a document: an object that is not a value of a BSON type.
fn document_of(value: &Json) -> Option<&JsonObject> {
    value.as_object().filter(|_| !is_typed_value(value))
}

fn stages_of(list: &[Json]) -> WatchPipeline {
    let mut stages = Vec::with_capacity(list.len());
    for stage in list {
        let Some(document) = document_of(stage).filter(|document| !document.is_empty()) else {
            return Err(pipeline_text::NOT_DOCUMENT.to_owned());
        };
        let keys: Vec<&str> = js_entries(document).into_iter().map(|(key, _)| key.as_str()).collect();
        match keys.as_slice() {
            [name] if STREAM_STAGES.contains(name) => stages.push(document.clone()),
            _ => return Err(pipeline_text::stage(&keys.join(", "))),
        }
    }
    Ok(stages)
}

/// Feature: watch.pipeline — the stages of the text of **Filter**.
///
/// # Errors
/// The message of its refusal.
pub fn watch_pipeline(text: &str) -> WatchPipeline {
    if js_trim(text).is_empty() {
        return Ok(Vec::new());
    }
    let value = parsed_value(text, None, None).map_err(|error| pipeline_text::invalid(&error.message))?;
    if let Json::Array(list) = &value {
        return stages_of(list);
    }
    let Some(document) = document_of(&value) else {
        return Err(pipeline_text::NOT_DOCUMENT.to_owned());
    };
    let mut stage = JsonObject::new();
    stage.insert("$match".to_owned(), Json::Object(document.clone()));
    Ok(vec![stage])
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod watch_pipeline {
        use super::super::*;
        use serde_json::json;

        /// The pipeline as the TypeScript `WatchPipeline` writes it: `{ ok: true, stages }` or `{ ok: false, message }`.
        fn pipeline_json(text: &str) -> Json {
            match watch_pipeline(text) {
                Ok(stages) => json!({ "ok": true, "stages": stages }),
                Err(message) => json!({ "ok": false, "message": message }),
            }
        }

        #[test]
        fn gives_the_pipeline_of_each_row_of_the_card() {
            assert_eq!(pipeline_json(""), json!({ "ok": true, "stages": [] }));
            assert_eq!(pipeline_json("   "), json!({ "ok": true, "stages": [] }));
            assert_eq!(
                pipeline_json("{ \"fullDocument.status\": \"active\" }"),
                json!({ "ok": true, "stages": [{ "$match": { "fullDocument.status": "active" } }] })
            );
            assert_eq!(
                pipeline_json("{ operationType: { $in: [\"insert\", \"delete\"] } }"),
                json!({ "ok": true, "stages": [{ "$match": { "operationType": { "$in": ["insert", "delete"] } } }] })
            );
            assert_eq!(
                pipeline_json("{ \"documentKey._id\": ObjectId(\"65f0c1a2b3c4d5e6f7a8b9c0\") }"),
                json!({
                    "ok": true,
                    "stages": [{ "$match": { "documentKey._id": { "$oid": "65f0c1a2b3c4d5e6f7a8b9c0" } } }],
                })
            );
            assert_eq!(
                pipeline_json(
                    "[ { $match: { operationType: \"update\" } }, { $project: { \"fullDocument.card\": 0 } } ]"
                ),
                json!({
                    "ok": true,
                    "stages": [
                        { "$match": { "operationType": "update" } },
                        { "$project": { "fullDocument.card": { "$numberInt": "0" } } },
                    ],
                })
            );
            assert_eq!(
                pipeline_json("[ { $group: { _id: \"$operationType\" } } ]"),
                json!({ "ok": false, "message": "A change stream doesn't accept the stage $group." })
            );
            assert_eq!(
                pipeline_json("\"active\""),
                json!({ "ok": false, "message": "The filter must be a document { … } or a list of stages [ … ]." })
            );
            let invalid = watch_pipeline("{ status: ");
            assert!(invalid.as_ref().is_err_and(|message| message.starts_with("Invalid filter: ")), "{invalid:?}");
        }

        #[test]
        fn refuses_a_stage_that_is_a_document_of_two_keys() {
            assert_eq!(
                pipeline_json("[ { $match: {}, $project: {} } ]"),
                json!({ "ok": false, "message": "A change stream doesn't accept the stage $match, $project." })
            );
        }
    }
}
