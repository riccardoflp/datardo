//! Ported from `src/features/manage/validation.ts`
//! Feature: manage.validation
//!
//! The Validation section of a collection's tab: the validator, the validation level and the validation action in an
//! editor, where they are changed and saved (`manage.edit-validation`). For a collection without rules, a random sample
//! of 1,000 documents is read, summarized by `schema.analyze`, and turned into a `$jsonSchema` proposed in the editor
//! (`manage.generate-json-schema`). `view` says what the section shows and whether the sample is to be read; `plan` is
//! what **Edit validation rules…** starts.

use super::definition::{
    EditorInput, OptionsRead, RefusedSave, SaveElements, SectionState, SectionView, editor_view, open_section,
    other_kind,
};
use super::generate_json_schema::{SampleSummary, json_schema};
use super::read_options::{CollectionOptions, is_no_rules, validation_rules};
use super::text;
use super::types::{JsonDocument, editor_text, known_place, mongo_request, namespace_of, pick_collection, place_of};
use crate::nav::types::app_plan;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Answers, Context, Decided, Failure, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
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

/// The sample of a collection without rules, as `schema.analyze` summarized it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SampleRead {
    /// Being read.
    Reading,
    /// It failed.
    Error {
        /// The server's message.
        message: String,
    },
    /// Read.
    Read {
        /// Its summary.
        summary: SampleSummary,
    },
}

/// What the Validation section is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationState {
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// What was read.
    pub read: OptionsRead,
    /// The sample; absent while it was not asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<SampleRead>,
    /// The text typed and not saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed: Option<String>,
    /// The last save that was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<RefusedSave>,
}

/// What the Validation section shows, and whether the sample is to be read now.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationView {
    /// What the section shows.
    #[serde(flatten)]
    pub section: SectionView,
    /// Whether the sample is to be read now.
    pub read_sample: bool,
}

/// Feature: manage.validation — the rules generated from a summary, as the editor shows them.
#[must_use]
pub fn generated_text(summary: &SampleSummary) -> String {
    let mut rules = JsonDocument::new();
    rules.insert("validator".to_owned(), json!({ "$jsonSchema": Json::Object(json_schema(summary)) }));
    rules.insert("validationLevel".to_owned(), Json::from("strict"));
    rules.insert("validationAction".to_owned(), Json::from("error"));
    editor_text(&rules)
}

const ELEMENTS: SaveElements =
    SaveElements { toolbar: "manage.edit-validation@toolbar", editor: "manage.edit-validation@editor" };

fn ready(state: &ValidationState, read: String, initial: String, note: Option<String>) -> ValidationView {
    let section = editor_view(&EditorInput {
        read_only: state.read_only,
        read,
        initial,
        typed: state.typed.clone(),
        refused: state.refused.clone(),
        elements: ELEMENTS,
        discard_title: text::section::discard_rules_title(&namespace_of(&state.database, &state.collection)),
    })
    .ready(note);
    ValidationView { section, read_sample: false }
}

fn without_editor(state: SectionState, message: String, read_sample: bool) -> ValidationView {
    ValidationView { section: SectionView::without_editor(state, message), read_sample }
}

#[allow(clippy::cast_precision_loss)]
fn as_number(count: u64) -> f64 {
    count as f64
}

/// The section of a collection without rules: read-only, sampling, or with the rules generated.
fn without_rules(state: &ValidationState, read: String) -> ValidationView {
    if state.read_only {
        return ready(state, read.clone(), read, Some(text::section::no_rules(&state.collection)));
    }
    let summary = match &state.sample {
        None | Some(SampleRead::Reading) => {
            let message = text::section::sampling(as_number(SAMPLE_SIZE));
            return without_editor(SectionState::Loading, message, state.sample.is_none());
        }
        Some(SampleRead::Error { .. }) => {
            return ready(state, read.clone(), read, Some(text::section::no_rules(&state.collection)));
        }
        Some(SampleRead::Read { summary }) => summary,
    };
    if summary.analyzed == 0 {
        return ready(state, read.clone(), read, None);
    }
    let note = text::section::generated(&state.collection, as_number(summary.analyzed));
    ready(state, read, generated_text(summary), Some(note))
}

/// Feature: manage.validation — what the Validation section shows.
#[must_use]
pub fn view(state: &ValidationState) -> ValidationView {
    let options = match &state.read {
        OptionsRead::Loading => {
            return without_editor(SectionState::Loading, text::section::LOADING.to_owned(), false);
        }
        OptionsRead::Error { message } => return without_editor(SectionState::Error, message.clone(), false),
        OptionsRead::Read { options } => options,
    };
    let CollectionOptions::Found { options, .. } = options else {
        let message = text::section::collection_gone(&namespace_of(&state.database, &state.collection));
        return without_editor(SectionState::Gone, message, false);
    };
    let rules = validation_rules(options);
    let mut fields = JsonDocument::new();
    let no_rules = is_no_rules(Some(&Json::Object(rules.validator.clone())));
    fields.insert("validator".to_owned(), Json::Object(rules.validator));
    fields.insert("validationLevel".to_owned(), rules.validation_level);
    fields.insert("validationAction".to_owned(), rules.validation_action);
    let read_text = editor_text(&fields);
    if no_rules { without_rules(state, read_text) } else { ready(state, read_text.clone(), read_text, None) }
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
    use crate::connection::testing::{assert_json, assert_match, decided, plan_of};
    use crate::manage::read_options::{CollectionType, parse};
    use crate::manage::testing::{manage_context, recorded_options, started, summary_of};
    use datardo_shared::engine_request::EngineRequest;
    use datardo_shared::feature::Reply;

    fn with_rules() -> ValidationState {
        ValidationState {
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            read_only: false,
            read: OptionsRead::Read { options: parse(&[Reply::Mongo(recorded_options("validator"))]).unwrap() },
            sample: None,
            typed: None,
            refused: None,
        }
    }

    fn no_rules() -> ValidationState {
        ValidationState {
            read: OptionsRead::Read {
                options: CollectionOptions::Found { type_: CollectionType::Collection, options: JsonDocument::new() },
            },
            ..with_rules()
        }
    }

    fn sampled(documents: &[Json]) -> ValidationState {
        ValidationState { sample: Some(SampleRead::Read { summary: summary_of(documents) }), ..no_rules() }
    }

    fn documents() -> Vec<Json> {
        (0..37).map(|index| json!({ "_id": index, "status": "paid" })).collect()
    }

    mod manage_validation {
        use super::*;

        #[test]
        fn shows_the_validator_strict_and_error_when_unset_and_no_note() {
            let shown = view(&with_rules());
            assert_eq!(
                shown.section.editor.as_ref().unwrap().text,
                "{\n  validator: { createdAt: { $gte: ISODate(\"2024-01-01T00:00:00.000Z\") }, status: { $type: \"string\" } },\n  validationLevel: \"strict\",\n  validationAction: \"error\"\n}"
            );
            assert!(shown.section.note.is_none());
            assert!(!shown.read_sample);
            assert_match(
                &shown.section.toolbar.save,
                &json!({ "enabled": false, "element": "manage.edit-validation@toolbar" }),
            );
        }

        #[test]
        fn reads_a_sample_of_1_000_documents_for_a_collection_without_rules() {
            let asking = view(&no_rules());
            assert_match(&asking, &json!({ "state": "loading", "readSample": true }));
            assert_eq!(asking.section.message.as_deref(), Some("Reading 1,000 documents to propose rules…"));
            assert!(!view(&ValidationState { sample: Some(SampleRead::Reading), ..no_rules() }).read_sample);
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
        fn proposes_a_generated_json_schema_strict_and_error_with_the_number_of_documents_sampled() {
            let generated = view(&sampled(&documents()));
            assert_eq!(
                generated.section.editor.as_ref().unwrap().text,
                "{\n  validator: { $jsonSchema: { bsonType: \"object\", required: [\"_id\", \"status\"], properties: { _id: { bsonType: \"int\" }, status: { bsonType: \"string\" } } } },\n  validationLevel: \"strict\",\n  validationAction: \"error\"\n}"
            );
            assert_eq!(
                generated.section.note.as_deref(),
                Some(
                    "orders has no validation rules: this $jsonSchema was generated from 37 documents. Review it, then save (Ctrl+S) to apply it. validationAction \"warn\" only logs invalid documents."
                )
            );
            assert!(generated.section.toolbar.save.as_ref().unwrap().enabled);
            assert!(!generated.section.toolbar.discard.as_ref().unwrap().enabled);
        }

        #[test]
        fn shows_validator_and_no_note_for_an_empty_collection_without_rules() {
            let empty = view(&sampled(&[]));
            assert_eq!(
                empty.section.editor.as_ref().unwrap().text,
                "{\n  validator: {},\n  validationLevel: \"strict\",\n  validationAction: \"error\"\n}"
            );
            assert!(empty.section.note.is_none());
            assert!(!empty.section.toolbar.save.as_ref().unwrap().enabled);
        }

        #[test]
        fn on_a_read_only_connection_reads_no_sample_says_there_are_no_rules_and_has_no_save() {
            let read_only = view(&ValidationState { read_only: true, ..no_rules() });
            assert!(!read_only.read_sample);
            assert_eq!(read_only.section.note.as_deref(), Some("orders has no validation rules."));
            assert!(read_only.section.editor.as_ref().unwrap().read_only);
            assert!(read_only.section.toolbar.save.is_none());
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

        #[test]
        fn shows_a_collection_that_no_longer_exists() {
            let gone = view(&ValidationState {
                read: OptionsRead::Read { options: CollectionOptions::NotFound },
                ..with_rules()
            });
            assert_match(&gone, &json!({ "state": "gone", "message": "The collection shop.orders no longer exists." }));
        }
    }
}
