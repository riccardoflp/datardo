//! Ported from `src/features/table/toggle-formatting.ts`
//! Feature: table.toggle-formatting
//!
//! Shows every table without its colors, and back, without changing a rule. The choice is for every tab and is
//! remembered across starts, in `formatting.json`.

use super::text;
use super::types::{start_args, table_plan};
use datardo_shared::feature::{Answers, AppStep, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use serde_json::json;

/// Whether formatting is hidden now.
#[must_use]
pub fn is_formatting_hidden(state: &AppState) -> bool {
    state.table.formatting.hidden
}

/// The title of the command and of the button now: **Hide formatting** while it is shown, **Show formatting** else.
#[must_use]
pub fn toggle_title(hidden: bool) -> &'static str {
    if hidden { text::formatting::SHOW } else { text::formatting::HIDE }
}

/// Feature: table.toggle-formatting
///
/// One app step, `hide formatting` or `show formatting`: the other of what is now, or what `args.hidden` asks.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let hidden = match start_args(answers).get("hidden") {
        Some(Json::Bool(asked)) => *asked,
        _ => !is_formatting_hidden(&context.state),
    };
    let step = AppStep {
        text: (if hidden { text::formatting::HIDE_STEP } else { text::formatting::SHOW_STEP }).to_owned(),
        on_failure: None,
        group: None,
        action: "table.set-formatting-hidden".to_owned(),
        args: json!({ "hidden": hidden }),
    };
    let title = if hidden { text::formatting::HIDE } else { text::formatting::SHOW };
    Ok(run(table_plan(title, vec![step], vec![])))
}

/// Feature: table.toggle-formatting.
pub const TOGGLE_FORMATTING: OperationFeature = OperationFeature { id: "table.toggle-formatting", plan };

#[cfg(test)]
mod tests {
    mod table_toggle_formatting {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::query::testing::context_of;
        use datardo_shared::feature::Answers;
        use std::sync::Arc;

        fn failed() -> datardo_shared::formatting_rules::FormatRule {
            datardo_shared::formatting_rules::FormatRule::Condition(crate::table::testing::condition(
                "r1",
                "{ status: \"failed\" }",
                "red",
                None,
            ))
        }

        #[test]
        fn hide_formatting_takes_every_color_off_the_table_the_head_then_reads_show_formatting() {
            let outcome = plan(&context_of("table.toggle-formatting"), &Answers::new()).unwrap();
            assert_match(
                &outcome,
                &json!({ "plan": { "steps": [
                    { "text": "hide formatting", "action": "table.set-formatting-hidden", "args": { "hidden": true } },
                ] } }),
            );
            assert_eq!(toggle_title(true), "Show formatting");
            let page = crate::table::testing::documents(&["{ status: \"failed\" }"]);
            let format = crate::table::format_table::table_format(&[failed()], &page, true, 0.0);
            assert_eq!(format.documents[0].row, None);
        }

        #[test]
        fn a_rule_added_while_formatting_is_hidden_colors_nothing_until_show_formatting() {
            use crate::table::format_table::table_format;
            let page = crate::table::testing::documents(&["{ status: \"failed\" }"]);
            assert_eq!(table_format(&[failed()], &page, true, 0.0).documents[0].row, None);
            assert!(table_format(&[failed()], &page, false, 0.0).documents[0].row.is_some());
        }

        #[test]
        fn shows_formatting_again_when_it_is_hidden_or_does_what_args_hidden_asks() {
            let mut context = context_of("table.toggle-formatting");
            let mut state = (*context.state).clone();
            state.table.formatting.hidden = true;
            context.state = Arc::new(state);
            let outcome = plan(&context, &Answers::new()).unwrap();
            assert_match(
                &outcome,
                &json!({ "plan": { "title": "Show formatting", "steps": [{ "text": "show formatting",
                    "args": { "hidden": false } }] } }),
            );
            let asked = plan(&context, &datardo_shared::feature::first_answers(json!({ "hidden": true }))).unwrap();
            assert_match(&asked, &json!({ "plan": { "steps": [{ "args": { "hidden": true } }] } }));
            assert_eq!(toggle_title(false), "Hide formatting");
        }
    }
}
