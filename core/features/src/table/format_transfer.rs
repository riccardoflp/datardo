//! What the tests of formatting beyond one collection share (`test/unit/table/format-transfer.test.ts`): the rules
//! kept in each scope of `shop.orders` on Local, the app's state and a context with them, the steps of a plan, and
//! the rules after the steps of `table.save-formatting` are carried out.

#![allow(clippy::panic, reason = "what a test does not expect fails it")]
#![allow(dead_code, reason = "the helpers of every test of formatting, some used by few")]

use super::format_scopes::{ScopePlace, with_place_rules, with_scopes_off};
use super::types::TableCollection;
use crate::connection::testing::{from_json, mongo_connection};
use datardo_shared::feature::{AppStep, Context, Decided, Outcome, Platform, StartedBy, Step};
use datardo_shared::formatting_rules::{FormatRule, FormatScope, KeptFormatting, StoredFormatting};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::{AppState, initial_state};
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

/// The time of the tests (`test/unit/query/context.ts`).
pub(crate) const NOW: f64 = 1_763_400_000_000.0;

/// `shop.orders` on Local.
pub(crate) fn place() -> TableCollection {
    TableCollection { connection: "c-local".into(), database: "shop".into(), collection: "orders".into() }
}

/// The rules of each scope of `shop.orders` on Local.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scopes {
    pub(crate) collection: Vec<FormatRule>,
    pub(crate) database: Vec<FormatRule>,
    pub(crate) connection: Vec<FormatRule>,
    pub(crate) global: Vec<FormatRule>,
}

/// The rules kept, with these rules in each scope of `shop.orders` on Local, and the scopes it leaves out.
pub(crate) fn kept_with(scopes: Scopes, off: &[FormatScope]) -> KeptFormatting {
    let mut kept = with_place_rules(&KeptFormatting::default(), &ScopePlace::Global, scopes.global);
    kept = with_place_rules(&kept, &ScopePlace::Connection { connection: "c-local".into() }, scopes.connection);
    kept = with_place_rules(
        &kept,
        &ScopePlace::Database { connection: "c-local".into(), database: "shop".into() },
        scopes.database,
    );
    kept = with_place_rules(
        &kept,
        &ScopePlace::Collection { connection: "c-local".into(), database: "shop".into(), collection: "orders".into() },
        scopes.collection,
    );
    if off.is_empty() { kept } else { with_scopes_off(&kept, &place(), off) }
}

/// The app's state with Local saved and these rules kept.
pub(crate) fn state_of(kept: KeptFormatting) -> AppState {
    let mut state = initial_state();
    state.connections.saved = vec![mongo_connection(&json!({}))];
    state.table.formatting = StoredFormatting { hidden: false, kept };
    state
}

/// A context of the feature on `shop.orders` of Local.
pub(crate) fn context_of(feature: &str, state: AppState) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: NOW,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Collection {
            connection: ConnectionId::from("c-local"),
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
        },
        state: Arc::new(state),
    }
}

/// The answers of a feature, from JSON.
pub(crate) fn answers(value: Json) -> datardo_shared::feature::Answers {
    match value {
        Json::Object(answers) => answers,
        _ => panic!("answers are an object"),
    }
}

/// The outcome, or a failure of the test.
#[track_caller]
pub(crate) fn decided(outcome: Decided<Outcome>) -> Outcome {
    match outcome {
        Ok(outcome) => outcome,
        Err(failure) => panic!("the feature failed: {}", failure.message),
    }
}

/// The app steps of a plan, or a failure of the test.
#[track_caller]
pub(crate) fn steps_of(outcome: &Outcome) -> Vec<AppStep> {
    match outcome {
        Outcome::Run { plan } => plan
            .steps
            .iter()
            .map(|step| match step {
                Step::App(step) => step.clone(),
                other => panic!("expected an app step, got {}", to_json(other)),
            })
            .collect(),
        other => panic!("expected a plan, got {}", to_json(other)),
    }
}

/// The rules of each scope after the steps of `table.save-formatting` are carried out on the rules kept.
pub(crate) fn after_steps(kept: &KeptFormatting, steps: &[AppStep]) -> KeptFormatting {
    let mut after = kept.clone();
    for step in steps {
        for save in step.args.get("saves").and_then(Json::as_array).into_iter().flatten() {
            let mut merged = to_json(&place());
            if let (Some(merged), Some(save)) = (merged.as_object_mut(), save.as_object()) {
                merged.extend(save.clone());
            }
            let rules: Vec<FormatRule> = from_json(merged.get("rules").cloned().unwrap_or(json!([])));
            let scope_place: ScopePlace = from_json(merged);
            after = with_place_rules(&after, &scope_place, rules);
        }
    }
    after
}

/// The ids of rules.
pub(crate) fn ids(rules: &[FormatRule]) -> Vec<&str> {
    rules.iter().map(FormatRule::id).collect()
}
