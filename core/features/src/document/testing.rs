//! What the tests of the document area start the features from (`test/unit/document/context.ts`): the collections
//! `shop.people` and `shop.orders` on Local (or on the read-only Production), the settings of the undo history, and
//! readers of what a feature returns.

#![allow(clippy::panic, reason = "what a test does not expect fails it")]

use crate::aggregate::mongosh::helpers::Makers;
use crate::connection::testing::{from_json, mongo_connection, state_with};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context, Decided, Platform, StartedBy};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::settings::SettingsState;
use datardo_shared::target::Target;
use serde::Serialize;
use serde_json::json;
use std::sync::Arc;

pub(crate) use crate::connection::testing::{assert_json, assert_match};

/// Local, a MongoDB connection that writes and keeps its undo history.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(&json!({}))
}

/// Production, a read-only MongoDB connection.
pub(crate) fn production() -> ConnectionView {
    mongo_connection(&json!({ "name": "Production", "readOnly": true }))
}

/// How a context differs from Local with the default settings.
#[derive(Default)]
pub(crate) struct ContextOptions {
    pub(crate) connection: Option<ConnectionView>,
    pub(crate) collection: Option<&'static str>,
    /// The settings the user changed: `{ "datardo.undo.enabled": false }`.
    pub(crate) settings: Option<Json>,
}

/// `Date.UTC(2026, 10, 18, 9)`, the time of the contexts.
pub(crate) const NOW: f64 = 1_794_992_400_000.0;

/// The makers of the tests of the derivations: the time of the contexts and one new id.
pub(crate) fn makers() -> Makers<'static> {
    Makers { now: Some(NOW), new_id: Some(Box::new(|| "6afe48bc6ece4e0d19cc4293".to_owned())), on_plain_number: None }
}

/// A context of the feature on a collection of `shop` (`people` unless named), at a fixed time.
pub(crate) fn context_on(feature: &str, options: ContextOptions) -> Context {
    let saved = options.connection.unwrap_or_else(local);
    let mut state = state_with(std::slice::from_ref(&saved), &[], true);
    state.settings = from_json::<SettingsState>(json!({
        "stored": options.settings.unwrap_or_else(|| json!({})),
        "writable": true,
    }));
    Context {
        feature: FeatureId::from(feature),
        now: NOW,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Collection {
            connection: saved.saved.id.clone(),
            database: "shop".to_owned(),
            collection: options.collection.unwrap_or("people").to_owned(),
        },
        state: Arc::new(state),
    }
}

/// A context of the feature on `shop.people` of Local.
pub(crate) fn context(feature: &str) -> Context {
    context_on(feature, ContextOptions::default())
}

/// A context of the feature on `shop.orders` of Local.
pub(crate) fn on_orders(feature: &str) -> Context {
    context_on(feature, ContextOptions { collection: Some("orders"), ..ContextOptions::default() })
}

/// The answers of a feature started with these arguments, and the answers and reads given so far.
pub(crate) fn started(args: Json, more: Json) -> Answers {
    let mut answers = Answers::new();
    answers.insert("args".to_owned(), args);
    if let Json::Object(more) = more {
        answers.extend(more);
    }
    answers
}

/// `Int32` as canonical Extended JSON.
pub(crate) fn int(value: i64) -> Json {
    json!({ "$numberInt": value.to_string() })
}

/// `Double` as canonical Extended JSON.
pub(crate) fn double(text: &str) -> Json {
    json!({ "$numberDouble": text })
}

/// `Int64` as canonical Extended JSON.
pub(crate) fn long(text: &str) -> Json {
    json!({ "$numberLong": text })
}

/// An `ObjectId` as canonical Extended JSON.
pub(crate) fn object_id(hex: &str) -> Json {
    json!({ "$oid": hex })
}

/// What a feature returned, as JSON; a failure fails the test.
#[track_caller]
pub(crate) fn outcome<T: Serialize>(result: Decided<T>) -> Json {
    match result {
        Ok(outcome) => to_json(&outcome),
        Err(failure) => panic!("failed: {failure}"),
    }
}

/// The plan of an outcome, which must be one.
#[track_caller]
pub(crate) fn plan_of<T: Serialize>(result: Decided<T>) -> Json {
    let outcome = outcome(result);
    if outcome["kind"] != "run" {
        panic!("Expected a plan, got {outcome}");
    }
    outcome["plan"].clone()
}

/// The question of an outcome, which must be one.
#[track_caller]
pub(crate) fn question_of<T: Serialize>(result: Decided<T>) -> Json {
    let outcome = outcome(result);
    if outcome["kind"] != "ask" {
        panic!("Expected a question, got {outcome}");
    }
    outcome["question"].clone()
}

/// The code and message of a refusal, which the outcome must be.
#[track_caller]
pub(crate) fn refusal_of<T: Serialize>(result: Decided<T>) -> Json {
    let outcome = outcome(result);
    if outcome["kind"] != "refuse" {
        panic!("Expected a refusal, got {outcome}");
    }
    json!({ "code": outcome["code"], "message": outcome["message"] })
}

/// The texts of the steps of a plan.
pub(crate) fn step_texts(plan: &Json) -> Vec<String> {
    plan["steps"]
        .as_array()
        .map(|steps| steps.iter().map(|step| step["text"].as_str().unwrap_or_default().to_owned()).collect())
        .unwrap_or_default()
}

/// The arguments of the first step of a plan, as they are sent.
#[track_caller]
pub(crate) fn sent_arguments(plan: &Json) -> Json {
    let step = &plan["steps"][0];
    if step["kind"] != "engine" || step["request"]["engine"] != "mongodb" {
        panic!("Expected a MongoDB step");
    }
    step["request"]["arguments"].clone()
}

/// A reply of MongoDB 8.2 recorded in `test/fixtures/replies` by `test/integration/document/record-replies.test.ts`.
#[track_caller]
pub(crate) fn recorded(name: &str) -> Json {
    let text = match name {
        "deleteMany-selected" => {
            include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-deleteMany-selected.json")
        }
        "deleteOne" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-deleteOne.json"),
        "deleteOne-none" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-deleteOne-none.json"),
        "find-after-edit" => {
            include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-find-after-edit.json")
        }
        "find-double-id" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-find-double-id.json"),
        "find-missing" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-find-missing.json"),
        "find-projection" => {
            include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-find-projection.json")
        }
        "find-types" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-find-types.json"),
        "insertMany" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-insertMany.json"),
        "insertOne" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-insertOne.json"),
        "replaceOne" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-replaceOne.json"),
        "updateMany" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-updateMany.json"),
        "updateOne-changed-again" => {
            include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-updateOne-changed-again.json")
        }
        "updateOne" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-document-updateOne.json"),
        _ => panic!("no reply recorded as {name}"),
    };
    match serde_json::from_str(text) {
        Ok(reply) => reply,
        Err(error) => panic!("the reply {name} is not JSON: {error}"),
    }
}
