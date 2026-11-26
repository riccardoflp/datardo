//! What the tests of the saved-query area start the features from (`test/unit/saved-query/harness.ts`): `shop.orders`
//! on Local, whose queries folder is `C:\repo\.mongoster\queries`, on Production, and on Bare, which has no queries
//! folder; the queries of the collection; and the arguments the window sends.

use super::types::{FindText, FolderSavedQuery, MySavedQuery, PipelineText, QueryText, Stage};
use crate::connection::testing::{mongo_connection, state_of};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context, Outcome, Plan, Platform, StartedBy, Step};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::date_utc;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

/// The queries folder of Local.
pub(crate) const REPO_FOLDER: &str = "C:\\repo\\.mongoster\\queries";

/// Local, with its queries folder.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(&json!({ "queriesFolder": REPO_FOLDER }))
}

/// Production, with the same queries folder.
pub(crate) fn production() -> ConnectionView {
    mongo_connection(&json!({ "id": "c-prod", "name": "Production", "queriesFolder": REPO_FOLDER }))
}

/// Bare, with no queries folder.
pub(crate) fn bare() -> ConnectionView {
    mongo_connection(&json!({ "id": "c-bare", "name": "Bare" }))
}

/// 18 November 2026, 09:00 UTC.
pub(crate) fn now() -> f64 {
    date_utc(2026, 10, 18, 9)
}

/// The app's state with the three connections.
pub(crate) fn app_state() -> AppState {
    state_of(&[local(), production(), bare()])
}

/// A context of the feature on `shop.orders` of a connection.
pub(crate) fn context_on(feature: &str, connection: &str, state: AppState) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: now(),
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Collection {
            connection: ConnectionId::from(connection),
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
        },
        state: Arc::new(state),
        zone: datardo_shared::zone::LocalZone::UTC,
    }
}

/// A context of the feature on `shop.orders` of Local, with the three connections.
pub(crate) fn context_on_local(feature: &str) -> Context {
    context_on(feature, "c-local", app_state())
}

/// A find.
pub(crate) fn find(filter: &str, sort: &str, projection: &str) -> QueryText {
    QueryText::Find(FindText::new(filter, sort, projection))
}

/// A pipeline of stages `(name, body, enabled)`.
pub(crate) fn pipeline(stages: &[(&str, &str, bool)]) -> QueryText {
    QueryText::Pipeline(PipelineText {
        stages: stages.iter().map(|(name, body, enabled)| Stage::new(name, body, *enabled)).collect(),
    })
}

/// A saved query for me of `shop.orders`.
pub(crate) fn mine(name: &str, query: QueryText) -> MySavedQuery {
    MySavedQuery {
        name: name.to_owned(),
        description: None,
        database: "shop".to_owned(),
        collection: "orders".to_owned(),
        query,
        at: now() - 60_000.0,
    }
}

/// A saved query in the folder of `shop.orders`, in the file `shop/orders/<file>`.
pub(crate) fn in_folder(name: &str, file: &str, query: QueryText) -> FolderSavedQuery {
    FolderSavedQuery {
        name: name.to_owned(),
        description: None,
        connection: None,
        database: "shop".to_owned(),
        collection: "orders".to_owned(),
        query,
        file: format!("shop/orders/{file}"),
    }
}

/// The answers of a feature started on `shop.orders` of Local with `args`.
pub(crate) fn answers_with(args: &Json) -> Answers {
    let mut all = json!({ "connection": "c-local", "database": "shop", "collection": "orders" });
    if let (Some(fields), Some(more)) = (all.as_object_mut(), args.as_object()) {
        for (key, value) in more {
            fields.insert(key.clone(), value.clone());
        }
    }
    let mut answers = Answers::new();
    answers.insert("args".to_owned(), all);
    answers
}

/// Answers from JSON.
pub(crate) fn answers(value: Json) -> Answers {
    value.as_object().cloned().unwrap_or_default()
}

/// The plan of an outcome, which must be one.
#[track_caller]
pub(crate) fn plan_of(outcome: &Outcome) -> &Plan {
    match outcome {
        Outcome::Run { plan } => plan,
        other => panic!("Expected a plan, got {other:?}"),
    }
}

/// The texts of the steps of a plan.
#[track_caller]
pub(crate) fn step_texts(outcome: &Outcome) -> Vec<String> {
    plan_of(outcome).steps.iter().map(|step| step.text().to_owned()).collect()
}

/// The arguments of the app step of a plan with this action.
#[track_caller]
pub(crate) fn app_args(outcome: &Outcome, action: &str) -> Json {
    plan_of(outcome)
        .steps
        .iter()
        .find_map(|step| match step {
            Step::App(step) if step.action == action => Some(step.args.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Expected the app step {action}"))
}
