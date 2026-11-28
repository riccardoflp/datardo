//! What the tests of the saved-query area start the features from (`test/unit/saved-query/harness.ts`): `shop.orders`
//! on Local, whose queries folder is `C:\repo\.mongoster\queries`, on Production, and on Bare, which has no queries
//! folder; the queries of the collection; and the arguments the window sends.

use super::list::CollectionQueries;
use super::types::{
    FindText, FolderSavedQuery, MySavedQuery, PipelineText, QueryText, RecentQuery, SavedQuery, Stage, pin_of_saved,
    query_json,
};
use crate::connection::testing::{mongo_connection, state_of};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context, FileStep, Outcome, Plan, Platform, StartedBy, Step};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::date_utc;
use datardo_shared::json::{Json, to_json};
use datardo_shared::question::Question;
use datardo_shared::state::AppState;
use datardo_shared::state::record::Record;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

/// A saved query as `args.saved` names it, as the controls of the window send it.
pub(crate) fn saved_ref(query: &SavedQuery) -> Json {
    match query {
        SavedQuery::Me(query) => json!({ "place": "me", "name": query.name }),
        SavedQuery::Folder(query) => json!({ "place": "folder", "name": query.name, "file": query.file }),
    }
}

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

/// The query `mine` and `in_folder` take when the test names none: `{ status: "paid" }`.
pub(crate) fn paid() -> QueryText {
    find("{ status: \"paid\" }", "", "")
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

/// The queries of `shop.orders` on Local, as `saved-query.list` reads them.
pub(crate) fn list_of(saved: Vec<SavedQuery>, recent: Vec<RecentQuery>) -> CollectionQueries {
    let files = saved
        .iter()
        .filter_map(|each| match each {
            SavedQuery::Folder(query) => Some(query.file.clone()),
            SavedQuery::Me(_) => None,
        })
        .collect();
    CollectionQueries {
        connection_name: "Local".to_owned(),
        database: "shop".to_owned(),
        collection: "orders".to_owned(),
        queries_folder: Some(REPO_FOLDER.to_owned()),
        saved,
        recent,
        files,
        skipped: Vec::new(),
    }
}

/// [`list_of`] as JSON, as the answers hold it under `list`.
pub(crate) fn list_json(saved: Vec<SavedQuery>, recent: Vec<RecentQuery>) -> Json {
    to_json(&list_of(saved, recent))
}

/// The answers of a feature started on `shop.orders` of Local with `args`, and the other answers of `more`.
pub(crate) fn answers_with_more(args: &Json, more: &Json) -> Answers {
    let mut all = answers_with(args);
    if let Some(more) = more.as_object() {
        for (key, value) in more {
            all.insert(key.clone(), value.clone());
        }
    }
    all
}

/// The answers of a feature started on a saved query of `shop.orders` of Local, once `saved` is listed, with the
/// answers of `more` (`on` of `change.test.ts` and `wiring.test.ts`).
pub(crate) fn on(query: &SavedQuery, saved: Vec<SavedQuery>, more: &Json) -> Answers {
    let mut answers =
        answers_with_more(&json!({ "saved": saved_ref(query) }), &json!({ "list": list_json(saved, vec![]) }));
    if let Some(more) = more.as_object() {
        for (key, value) in more {
            answers.insert(key.clone(), value.clone());
        }
    }
    answers
}

/// The names of the saved queries for me a plan sets.
#[track_caller]
pub(crate) fn names_of_mine(outcome: &Outcome) -> Vec<String> {
    match app_args(outcome, "saved-query.set-mine").get("queries") {
        Some(Json::Array(queries)) => {
            queries.iter().filter_map(|each| each.get("name").and_then(Json::as_str)).map(str::to_owned).collect()
        }
        _ => Vec::new(),
    }
}

/// The app's state with these saved queries pinned on Local.
pub(crate) fn with_pins(state: AppState, pins: &[SavedQuery]) -> AppState {
    let mut state = state;
    state.nav.pins = Record::new().with("c-local", pins.iter().map(pin_of_saved).collect());
    state
}

/// The arguments of a query.
pub(crate) fn query_args(query: &QueryText) -> Json {
    serde_json::json!({ "query": query_json(query) })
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

/// The question of an outcome, which must be one.
#[track_caller]
pub(crate) fn question_of(outcome: &Outcome) -> &Question {
    match outcome {
        Outcome::Ask { question } => question,
        other => panic!("Expected a question, got {other:?}"),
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

/// The file steps of a plan.
#[track_caller]
pub(crate) fn file_steps(outcome: &Outcome) -> Vec<&FileStep> {
    plan_of(outcome)
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::File(step) => Some(step),
            _ => None,
        })
        .collect()
}

/// The text a file step writes.
pub(crate) fn written_text(step: Option<&FileStep>) -> String {
    step.and_then(|step| step.content.as_ref())
        .and_then(|content| content.args.get("text"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_owned()
}
