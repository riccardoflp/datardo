//! Ported from `src/features/explain/show.ts`
//! Feature: explain.show
//!
//! The Explain section of a collection tab: the summary of the explain of the query in the query bar, or of the
//! pipeline: the verdict, the numbers, the note, the suggested index, the winning plan as a tree, and the stages of the
//! pipeline after the query; or, with **Raw**, the whole output (`explain.raw`). The window draws it
//! (`src/features/explain/show.ts`); `plan` is what Go to starts: the active collection tab shows its Explain section.

use super::text;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use serde_json::json;

/// The section's tab name, as `tab.activate` takes it.
pub const EXPLAIN_SECTION: &str = "explain";

fn shown_plan(title: String, steps: Vec<Step>) -> Outcome {
    run(Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after: vec![],
    })
}

/// Feature: explain.show — Go to's **Explain**: the active collection tab shows its Explain section.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(tab) = active_tab_of(&context.state.tabs) else {
        return Ok(shown_plan(text::SECTION.to_owned(), vec![]));
    };
    let TabShows::Collection { collection, .. } = &tab.shows else {
        return Ok(shown_plan(text::SECTION.to_owned(), vec![]));
    };
    let step = Step::App(AppStep {
        text: text::show::step(collection),
        on_failure: None,
        group: None,
        action: "tab.activate".to_owned(),
        args: json!({ "tab": tab.id.as_str(), "section": EXPLAIN_SECTION }),
    });
    Ok(shown_plan(text::show::plan(collection), vec![step]))
}

/// The feature, as the runner starts it.
pub const SHOW: OperationFeature = OperationFeature { id: "explain.show", plan };

#[cfg(test)]
mod tests {
    mod explain_show {
        use super::super::*;
        use datardo_shared::feature::{Platform, StartedBy};
        use datardo_shared::ids::FeatureId;
        use datardo_shared::json::{Json, to_json};
        use datardo_shared::state::initial_state;
        use datardo_shared::target::Target;
        use serde_json::json;
        use std::sync::Arc;

        fn context_of(with_tab: bool) -> Context {
            let mut state = initial_state();
            if with_tab {
                state.tabs.tabs = vec![
                    serde_json::from_value(json!({
                        "id": "t1",
                        "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                        "lastActive": 0,
                        "loaded": true,
                    }))
                    .unwrap(),
                ];
                state.tabs.active = Some("t1".into());
            }
            Context {
                feature: FeatureId::from("explain.show"),
                now: 0.0,
                platform: Platform::Windows,
                started_by: StartedBy::User,
                place: None,
                target: Target::App,
                state: Arc::new(state),
                zone: datardo_shared::zone::LocalZone::UTC,
            }
        }

        fn steps_of(outcome: Outcome) -> Json {
            match outcome {
                Outcome::Run { plan } => to_json(&plan.steps),
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        #[test]
        fn shows_the_explain_section_of_the_active_collection_tab() {
            let outcome = plan(&context_of(true), &Answers::new()).unwrap();
            assert_eq!(
                steps_of(outcome),
                json!([{
                    "kind": "app",
                    "text": "show the Explain section of orders",
                    "action": "tab.activate",
                    "args": { "tab": "t1", "section": "explain" },
                }])
            );
            assert_eq!(steps_of(plan(&context_of(false), &Answers::new()).unwrap()), json!([]));
        }
    }
}
