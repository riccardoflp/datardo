//! Ported from `src/features/watch/page/plans.ts`
//! The plans of the controls of the Watch changes page: they write nothing to a deployment and cannot be undone. Those
//! that change the page carry an app step the main process carries out on the page's state (`page/state.rs`); those
//! that open the stream start `watch.stream` on the page's tab.

use crate::watch::stream::{StreamArgs, stream_args_json};
use crate::watch::text::control_text;
use datardo_shared::feature::{After, AppStep, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::ids::{FeatureId, TabId};
use datardo_shared::json::Json;
use datardo_shared::target::Target;

/// A plan of the page: its app steps, then what follows.
#[must_use]
pub fn page_plan(title: &str, steps: Vec<AppStep>, after: Vec<After>) -> Outcome {
    run(Plan {
        title: title.to_owned(),
        steps: steps.into_iter().map(Step::App).collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: control_text::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after,
    })
}

/// An app step on the page of a tab.
#[must_use]
pub fn page_step(text: &str, action: &str, args: Json) -> AppStep {
    AppStep { text: text.to_owned(), on_failure: None, group: None, action: action.to_owned(), args }
}

/// What follows that opens the stream of the page's tab with these arguments.
#[must_use]
pub fn start_stream(tab: TabId, args: &StreamArgs) -> After {
    After::Start {
        feature: FeatureId::from("watch.stream"),
        target: Target::Tab { tab },
        args: Some(stream_args_json(args)),
    }
}
