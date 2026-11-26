//! Ported from `src/features/nav/toggle-explorer.ts`
//! Feature: nav.toggle-explorer. Shows or hides the explorer, giving the main island its room, and back. The choice is
//! the user's and is remembered; an explorer hidden by `nav.layout` in a narrow window is not.

use super::types::{app_plan, app_step, start_args};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use serde_json::json;

/// Hides the explorer when it is shown, shows it when it is hidden; `args.hidden` asks for one of the two.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let hidden =
        start_args(answers).get("hidden").and_then(Json::as_bool).unwrap_or(!context.state.nav.explorer_hidden);
    let words = if hidden { "hide the explorer" } else { "show the explorer" };
    let title = if hidden { "Hide the explorer" } else { "Show the explorer" };
    Ok(run(app_plan(title, vec![app_step(words, "nav.set-explorer", json!({ "hidden": hidden }))], Vec::new())))
}

/// The feature, as the runner starts it.
pub const TOGGLE_EXPLORER: OperationFeature = OperationFeature { id: "nav.toggle-explorer", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_toggle_explorer {
        use super::super::*;
        use crate::nav::testing::{context, nav_with, outcome_json};
        use datardo_shared::feature::first_answers;
        use datardo_shared::state::nav::NavState;

        fn planned(explorer_hidden: bool, args: Json) -> Json {
            let context = context(NavState { explorer_hidden, ..nav_with() }, "nav.toggle-explorer");
            outcome_json(&plan(&context, &first_answers(args)).unwrap())
        }

        #[test]
        fn hides_the_explorer_while_it_is_shown_in_one_app_step() {
            let outcome = planned(false, Json::Null);
            assert_eq!(outcome["kind"], "run");
            assert_eq!(outcome["plan"]["danger"], json!({ "kind": "none" }));
            assert_eq!(
                outcome["plan"]["steps"],
                json!([{ "kind": "app", "text": "hide the explorer", "action": "nav.set-explorer", "args": { "hidden": true } }])
            );
        }

        #[test]
        fn shows_the_explorer_while_it_is_hidden() {
            let outcome = planned(true, Json::Null);
            assert_eq!(outcome["plan"]["steps"][0]["text"], "show the explorer");
            assert_eq!(outcome["plan"]["steps"][0]["args"], json!({ "hidden": false }));
        }

        #[test]
        fn shows_it_when_a_feature_asks_for_it_whatever_it_was() {
            let outcome = planned(true, json!({ "hidden": false }));
            assert_eq!(outcome["plan"]["steps"][0]["args"], json!({ "hidden": false }));
        }

        #[test]
        fn cannot_be_undone_and_writes_nothing_to_a_deployment() {
            let outcome = planned(false, Json::Null);
            assert_eq!(
                outcome["plan"]["undo"],
                json!({ "cannot": "Nothing is written to a deployment, so nothing is recorded." })
            );
        }

        #[test]
        fn is_started_with_ctrl_b() {
            let commands = crate::nav::commands::commands();
            let found = commands.iter().find(|each| each.id == "nav.toggle-explorer").unwrap();
            assert_eq!(found.key.as_deref(), Some("Ctrl+B"));
        }
    }
}
