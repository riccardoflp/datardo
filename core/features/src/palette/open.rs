//! Ported from `src/features/palette/open.ts`
//! Feature: palette.open
//!
//! One field that finds the open tabs, collections, keys, pages, connections, saved queries and commands. With nothing
//! typed it lists the recent places and names the prefixes; with something typed, what `palette.sources` finds in the
//! order of `palette.rank`, then the keys of `palette.find-keys` under their own heading. Opening Go to connects
//! nothing and, until something is typed, sends nothing to a deployment. The window draws it
//! (`src/features/palette/open.ts`); [`plan`] opens it.

use super::text;
use crate::nav::types::{app_plan, app_step, start_args};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use serde_json::json;

/// The prefix Go to opens with: `>` for **Show all commands**, `=` for **Show open tabs**, or `args.prefix`.
#[must_use]
pub fn prefix_asked(answers: &Answers) -> String {
    match answers.get("args").and_then(Json::as_str) {
        Some("commands") => return ">".to_owned(),
        Some("tabs") => return "=".to_owned(),
        _ => {}
    }
    start_args(answers).get("prefix").and_then(Json::as_str).unwrap_or_default().to_owned()
}

/// Opens Go to from the main process, with a prefix typed when asked: the menu bar on macOS. The window opens it by
/// itself for its own keys and controls.
///
/// # Errors
///
/// Never: it always gives a plan.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let prefix = prefix_asked(answers);
    Ok(run(app_plan(
        text::plans::OPEN,
        vec![app_step(text::steps::OPEN_GO_TO, "palette.show", json!({ "prefix": prefix }))],
        vec![],
    )))
}

/// `palette.open`: opening Go to from the main process, as the runner starts it.
pub const OPEN: OperationFeature = OperationFeature { id: "palette.open", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_match;
    use crate::palette::testing::{PaletteHarness, assert_written};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::Json;
    use serde_json::json;

    mod palette_open {
        use super::*;

        #[test]
        fn ctrl_shift_p_opens_go_to_with_typed() {
            assert_eq!(prefix_asked(&first_answers(json!("commands"))), ">");
            assert_eq!(prefix_asked(&first_answers(json!("tabs"))), "=");
            assert_eq!(prefix_asked(&first_answers(json!({ "prefix": "=" }))), "=");
            let h = PaletteHarness::new();
            let outcome = plan(&h.tabs.context("palette.open"), &first_answers(json!("commands"))).unwrap();
            assert_match(
                &outcome,
                &json!({ "kind": "run", "plan": { "steps": [{ "action": "palette.show", "args": { "prefix": ">" } }] } }),
            );
        }

        /// Datardo's own check: what opening Go to plans is the JSON the TypeScript gives
        /// (`scripts/fixtures/palette.ts`).
        #[test]
        fn plans_as_the_typescript_does() {
            let h = PaletteHarness::new();
            let context = h.tabs.context("palette.open");
            assert_written(&plan(&context, &first_answers(json!("commands"))).unwrap(), "openCommands");
            assert_written(&plan(&context, &first_answers(json!("tabs"))).unwrap(), "openTabs");
            assert_written(&plan(&context, &first_answers(json!({ "prefix": "#" }))).unwrap(), "openPrefix");
            assert_written(&plan(&context, &first_answers(Json::Null)).unwrap(), "openNothing");
        }
    }
}
