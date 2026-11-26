//! What the unit tests of the aggregate area start the features from (`test/unit/aggregate/context.ts` and
//! `stages.ts`): the collection `shop.orders` on Local (or on the read-only Production), the arguments the window sends
//! with the pipeline as it is, and stages written briefly.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::mongosh::helpers::Makers;
use super::mongosh::parse::value_of;
use super::types::{EditorText, PipelineEditor, Stage, editor_json};
use crate::console::testing::mongo_connection;
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context, Decided, Outcome, Plan, Platform, StartedBy, Step};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::question::Question;
use datardo_shared::state::{AppState, initial_state};
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

/// `Date.UTC(2026, 10, 18, 9)`.
pub(crate) const NOW: f64 = 1_794_992_400_000.0;

/// Local, a MongoDB connection that writes.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(json!({}))
}

/// Production, a read-only MongoDB connection.
pub(crate) fn production() -> ConnectionView {
    mongo_connection(json!({ "name": "Production", "readOnly": true }))
}

/// The app's state with these connections saved.
pub(crate) fn state_with(saved: Vec<ConnectionView>) -> AppState {
    let mut state = initial_state();
    state.connections.loaded = true;
    state.connections.keychain = true;
    state.connections.saved = saved;
    state
}

/// A context of the feature on `shop.<collection>` of Local, or of Production when `read_only`.
pub(crate) fn context_on_collection(feature: &str, read_only: bool, collection: &str) -> Context {
    let saved = if read_only { production() } else { local() };
    Context {
        feature: FeatureId::from(feature),
        now: NOW,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Collection {
            connection: saved.saved.id.clone(),
            database: "shop".to_owned(),
            collection: collection.to_owned(),
        },
        state: Arc::new(state_with(vec![saved])),
    }
}

/// A context of the feature on `shop.orders` of Local, or of Production when `read_only`.
pub(crate) fn context_on(feature: &str, read_only: bool) -> Context {
    context_on_collection(feature, read_only, "orders")
}

/// An editor of these stages, with the stage shown (from 0) when given.
pub(crate) fn editor_of(stages: Vec<Stage>, shown: Option<i64>) -> PipelineEditor {
    PipelineEditor { stages, shown, ..PipelineEditor::default() }
}

/// The answers of a feature started with the pipeline `editor` and other arguments.
pub(crate) fn with_pipeline(editor: &PipelineEditor, more: Json) -> Answers {
    let mut args = JsonObject::new();
    args.insert("pipeline".to_owned(), editor_json(editor));
    if let Json::Object(more) = more {
        args.extend(more);
    }
    let mut answers = Answers::new();
    answers.insert("args".to_owned(), Json::Object(args));
    answers
}

/// The answers of a feature started with the pipeline as JSON and other arguments.
pub(crate) fn with_pipeline_json(pipeline: Json, more: Json) -> Answers {
    let mut args = JsonObject::new();
    args.insert("pipeline".to_owned(), pipeline);
    if let Json::Object(more) = more {
        args.extend(more);
    }
    let mut answers = Answers::new();
    answers.insert("args".to_owned(), Json::Object(args));
    answers
}

/// The plan function of an Operation.
pub(crate) type PlanFn = fn(&Context, &Answers) -> Decided<Outcome>;

/// The pipeline, as JSON, a feature sets when started on `editor` with other arguments.
pub(crate) fn after(feature: PlanFn, editor: &PipelineEditor, more: Json) -> Json {
    after_json(feature, editor_json(editor), more)
}

/// The pipeline, as JSON, a feature sets when started on the pipeline `pipeline` (JSON) with other arguments.
pub(crate) fn after_json(feature: PlanFn, pipeline: Json, more: Json) -> Json {
    editor_after(&plan_of(feature(&context_on("aggregate.test", false), &with_pipeline_json(pipeline, more))))
}

/// The names of the stages of a pipeline as JSON.
pub(crate) fn names(editor: &Json) -> Vec<String> {
    editor["stages"].as_array().unwrap().iter().map(|each| each["name"].as_str().unwrap().to_owned()).collect()
}

/// An editor of these stages while the text is shown.
pub(crate) fn with_text(stages: Vec<Stage>, value: &str) -> PipelineEditor {
    PipelineEditor {
        stages,
        text: Some(EditorText { value: value.to_owned(), invalid: None }),
        ..PipelineEditor::default()
    }
}

/// The plan of an outcome, which must be one.
pub(crate) fn plan_of(outcome: Decided<Outcome>) -> Plan {
    match outcome {
        Ok(Outcome::Run { plan }) => *plan,
        other => panic!("Expected a plan, got {other:?}"),
    }
}

/// The question of an outcome, which must be one.
#[allow(dead_code)]
pub(crate) fn question_of(outcome: Decided<Outcome>) -> Question {
    match outcome {
        Ok(Outcome::Ask { question }) => question,
        other => panic!("Expected a question, got {other:?}"),
    }
}

/// The pipeline the first app step of a plan sets, as JSON.
pub(crate) fn editor_after(plan: &Plan) -> Json {
    match plan.steps.first() {
        Some(Step::App(step)) => step.args["pipeline"].clone(),
        _ => panic!("Expected an app step"),
    }
}

/// The text of the first step of a plan.
pub(crate) fn step_text_of(plan: &Plan) -> String {
    plan.steps.first().map(|step| step.text().to_owned()).unwrap_or_default()
}

/// An enabled stage.
pub(crate) fn stage(name: &str, body: &str) -> Stage {
    Stage::new(name, body, true)
}

/// A disabled stage.
pub(crate) fn off(name: &str, body: &str) -> Stage {
    Stage::new(name, body, false)
}

/// The value of a text, which must parse.
pub(crate) fn value(text: &str) -> Json {
    let mut makers = Makers {
        now: Some(NOW),
        new_id: Some(Box::new(|| "65f1c0de65f1c0de65f1c0de".to_owned())),
        on_plain_number: None,
    };
    value_of(text, &mut makers).unwrap_or_else(|error| panic!("{}", error.message))
}

/// What `palette.find-collections` reads for these collections: in `shop`, unless the name says its database.
pub(crate) fn found_names(collections: &[&str]) -> Json {
    let names: Vec<Json> = collections
        .iter()
        .map(|name| {
            let database = name.split_once('.').map_or("shop", |(database, _)| database);
            let collection = name.rsplit('.').next().unwrap_or(name);
            json!({ "database": database, "name": collection, "kind": "collection" })
        })
        .collect();
    json!({ "names": names })
}

/// The answers of a feature started with the pipeline `editor`, with other answers (`names`, `name`) beside `args`.
pub(crate) fn answered(editor: &PipelineEditor, more: &Json) -> Answers {
    let mut answers = with_pipeline(editor, json!({}));
    if let Some(more) = more.as_object() {
        for (key, value) in more {
            answers.insert(key.clone(), value.clone());
        }
    }
    answers
}

/// An outcome as JSON, which must not be a failure.
pub(crate) fn outcome_json(outcome: Decided<Outcome>) -> Json {
    datardo_shared::json::to_json(&outcome.unwrap())
}
