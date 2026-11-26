//! What the unit tests of the index area share (`test/unit/index/harness.ts`): a context on a collection of a saved
//! connection, the answers a feature is started with, and helpers to read a plan.

use crate::connection::testing::{context_of, mongo_connection, state_of};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{After, Answers, Context, Decided, Outcome, Plan, Step};
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// A context with the connection Local (or Production, read-only) saved.
pub(crate) fn context_on(read_only: bool, feature: &str) -> Context {
    let overrides = if read_only { json!({ "name": "Production", "readOnly": true }) } else { json!({}) };
    let mut context = context_of(feature, state_of(&[mongo_connection(&overrides)]), Target::App);
    context.now = 1_795_100_000_000.0;
    context
}

/// The answers a feature is started with: `{ connection, database, collection, … }`.
pub(crate) fn started(more: Json, collection: &str) -> Answers {
    let mut args = json!({ "connection": "c-local", "database": "shop", "collection": collection });
    if let (Some(args), Some(more)) = (args.as_object_mut(), more.as_object()) {
        args.extend(more.clone());
    }
    let mut answers = Answers::new();
    answers.insert("args".to_owned(), args);
    answers
}

/// A value read from mongosh syntax, as `ParsedText`.
pub(crate) fn value(json: Json) -> Json {
    json!({ "kind": "value", "value": json })
}

/// The plan of an outcome that runs; another outcome fails the test.
#[track_caller]
pub(crate) fn plan_of(outcome: Decided<Outcome>) -> Plan {
    match outcome {
        Ok(Outcome::Run { plan }) => *plan,
        Ok(other) => panic!("the outcome does not run: {other:?}"),
        Err(failure) => panic!("the feature failed: {}", failure.message),
    }
}

/// The requests of the engine steps of a plan (`engineSteps`), all to MongoDB in this area.
pub(crate) fn mongo_requests(plan: &Plan) -> Vec<&MongoRequest> {
    plan.steps
        .iter()
        .filter_map(|step| match step {
            Step::Engine(step) => match &step.request {
                EngineRequest::Mongodb(request) => Some(request),
                EngineRequest::Redis(_) => None,
            },
            _ => None,
        })
        .collect()
}

/// The refusal of an outcome: its code and text; another outcome fails the test.
#[track_caller]
pub(crate) fn refusal_of(outcome: Decided<Outcome>) -> (String, String) {
    match outcome {
        Ok(Outcome::Refuse { code, message }) => (code.as_str().to_owned(), message),
        Ok(other) => panic!("the outcome is not a refusal: {other:?}"),
        Err(failure) => panic!("the feature failed: {}", failure.message),
    }
}

/// The recorded replies of `index.list` (`test/integration/index/record-replies.test.ts`): `_id_`, `email_1`
/// (unique), `createdAt_1` (TTL 1 day), a text index with a weight of 3 on `body`, `status_1` (hidden), `total_-1`
/// (partial) and `name_1` (collation).
pub(crate) fn recorded_replies() -> Vec<Json> {
    let replies: Json =
        serde_json::from_str(include_str!("../../../../test/fixtures/replies/mongodb-8.2-index-list.json")).unwrap();
    replies.as_array().cloned().unwrap()
}

/// The recorded list, parsed.
pub(crate) fn recorded_list() -> crate::index::types::IndexList {
    crate::index::list::parse_list(&recorded_replies()).unwrap()
}

/// The recorded list, parsed, as the JSON of an answer.
pub(crate) fn recorded_list_json() -> Json {
    datardo_shared::json::to_json(&recorded_list())
}

/// An index of the recorded list.
#[track_caller]
pub(crate) fn recorded_index(name: &str) -> crate::index::types::IndexInfo {
    recorded_list()
        .indexes
        .into_iter()
        .find(|index| index.name == name)
        .unwrap_or_else(|| panic!("No recorded index {name}."))
}

/// The JSON of a value.
pub(crate) fn json_of<T: serde::Serialize>(value: &T) -> Json {
    datardo_shared::json::to_json(value)
}

/// The notification texts of a plan's After.
pub(crate) fn notices(plan: &Plan) -> Vec<String> {
    plan.after
        .iter()
        .filter_map(|after| match after {
            After::Notify { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}
