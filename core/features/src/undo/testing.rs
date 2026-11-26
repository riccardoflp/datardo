//! What the tests of the undo history start from (`test/unit/undo/harness.ts`): the saved connections Local (MongoDB)
//! and Cache local (Redis), operations of the undo history, and the app's state that holds them. The times of the
//! cards' examples are local times of Europe/Rome, written here as the milliseconds they are.

use crate::connection::testing::{from_json, merged, mongo_connection, redis_connection, state_with};
use crate::undo::types::{MEGABYTE, UndoEntry, UndoSettings};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::Step;
use datardo_shared::feature::{Answers, Context, Decided, Outcome, Plan, Platform, StartedBy};
use datardo_shared::ids::{FeatureId, Place};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::settings::SettingsState;
use datardo_shared::state::undo::{UndoState, initial_undo_state};
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

pub(crate) use crate::connection::testing::{assert_json, assert_match};

/// Noon of 19 November 2026 in Europe/Rome, `at(2026, 11, 19, 12)`.
pub(crate) const NOON: f64 = 1_795_086_000_000.0;

/// Two in the afternoon of 19 November 2026 in Europe/Rome, `at(2026, 11, 19, 14)`: the time of the contexts.
pub(crate) const NOW: f64 = 1_795_093_200_000.0;

/// Local, a MongoDB connection that keeps its undo history.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(&json!({}))
}

/// Cache local, a Redis connection that keeps its undo history.
pub(crate) fn cache() -> ConnectionView {
    redis_connection(&json!({}))
}

/// A connection with some of its fields changed: `{ "readOnly": true }`.
pub(crate) fn changed(connection: &ConnectionView, overrides: &Json) -> ConnectionView {
    from_json(merged(to_json(connection), overrides))
}

/// The `datardo.undo` settings with their defaults.
pub(crate) fn default_undo() -> UndoSettings {
    UndoSettings {
        enabled: true,
        max_documents_per_operation: 10_000.0,
        max_operation_bytes: 20.0 * MEGABYTE,
        max_bytes: 100.0 * MEGABYTE,
        max_days: 7.0,
        max_entries: 200.0,
    }
}

/// An operation of the undo history on `shop.orders` of Local, recorded at noon on 19 November 2026.
pub(crate) fn entry(overrides: &Json) -> UndoEntry {
    from_json(merged(
        json!({
            "id": "op-1",
            "time": NOON,
            "connection": "c-local",
            "connectionName": "Local",
            "title": "Update many in shop.orders",
            "inserted": 0,
            "updated": 3,
            "deleted": 0,
            "size": 2048,
            "engine": "mongodb",
            "database": "shop",
            "collection": "orders",
        }),
        overrides,
    ))
}

/// An operation on the keys of `db0` of Cache local.
pub(crate) fn key_entry(overrides: &Json) -> UndoEntry {
    from_json(merged(
        json!({
            "id": "op-k",
            "time": NOON,
            "connection": "c-cache",
            "connectionName": "Cache local",
            "title": "Delete the key orders:42",
            "inserted": 0,
            "updated": 0,
            "deleted": 1,
            "size": 512,
            "engine": "redis",
            "database": 0,
        }),
        overrides,
    ))
}

/// The undo part of the state with these operations, newest first.
pub(crate) fn undo_with(entries: Vec<UndoEntry>) -> UndoState {
    UndoState { entries, ..initial_undo_state() }
}

/// The app's state with the undo part and the saved connections.
pub(crate) fn app_state_with(undo: UndoState, connections: &[ConnectionView]) -> AppState {
    let mut state = state_with(connections, &[], true);
    state.undo = undo;
    state
}

/// The app's state with these stored settings.
pub(crate) fn with_settings(mut state: AppState, stored: &Json) -> AppState {
    state.settings = from_json::<SettingsState>(json!({ "stored": stored, "writable": true }));
    state
}

/// A context of the feature at `now`, on a target.
pub(crate) fn context_of(feature: &str, state: AppState, now: f64, target: Target) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target,
        state: Arc::new(state),
        zone: datardo_shared::zone::LocalZone::UTC,
    }
}

/// The target `shop.orders` of Local.
pub(crate) fn orders_target() -> Target {
    Target::Collection { connection: "c-local".into(), database: "shop".into(), collection: "orders".into() }
}

/// The target `db0` of Cache local.
pub(crate) fn keys_target() -> Target {
    Target::RedisDatabase { connection: "c-cache".into(), database: 0 }
}

/// The plan of an outcome; fails when it is not one.
#[track_caller]
pub(crate) fn plan_of(outcome: Decided<Outcome>) -> Plan {
    match outcome {
        Ok(Outcome::Run { plan }) => *plan,
        other => panic!("Expected a plan, got {other:?}"),
    }
}

/// The outcome; fails when the feature failed.
#[track_caller]
pub(crate) fn outcome_of(outcome: Decided<Outcome>) -> Outcome {
    match outcome {
        Ok(outcome) => outcome,
        Err(failure) => panic!("the feature failed: {failure}"),
    }
}

/// The texts of the steps of a plan, or none when the outcome is not a plan.
pub(crate) fn step_texts(outcome: &Decided<Outcome>) -> Vec<String> {
    match outcome {
        Ok(Outcome::Run { plan }) => plan.steps.iter().map(|step| step.text().to_owned()).collect(),
        _ => vec![],
    }
}

/// Answers with these arguments, and more answers.
pub(crate) fn with_args(args: Json, more: &Json) -> Answers {
    let mut answers = Answers::new();
    answers.insert("args".to_owned(), args);
    if let Json::Object(more) = more {
        for (key, value) in more {
            answers.insert(key.clone(), value.clone());
        }
    }
    answers
}

/// The steps of a plan, or none when the outcome is not a plan.
pub(crate) fn steps_of(outcome: &Decided<Outcome>) -> Vec<Step> {
    match outcome {
        Ok(Outcome::Run { plan }) => plan.steps.clone(),
        _ => vec![],
    }
}

/// `undo.revert` started on an operation (none: one removed in the meantime), with the history holding it and the
/// answers given, from a place, with the saved connections (Local and Cache local when none) and the stored settings.
pub(crate) fn revert(
    operation: Option<&UndoEntry>,
    answers: &Json,
    place: Option<Place>,
    connections: Option<&[ConnectionView]>,
    stored: &Json,
) -> Decided<Outcome> {
    let connections = connections.map_or_else(|| vec![local(), cache()], <[ConnectionView]>::to_vec);
    let undo = undo_with(operation.into_iter().cloned().collect());
    let state = with_settings(app_state_with(undo, &connections), stored);
    let mut context = context_of("undo.revert", state, NOW, Target::App);
    context.place = place;
    let id = operation.map_or_else(|| "op-gone".to_owned(), |operation| operation.id.as_str().to_owned());
    crate::undo::revert::plan(&context, &with_args(json!({ "operation": id }), answers))
}
