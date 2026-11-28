//! Ported from `src/features/schema/show.ts`
//! Feature: schema.show
//!
//! The Schema section of a collection tab: the line of the analysis and **Sample** in its toolbar, then the fields of
//! the sample in a table, one row per field, with the nested fields under the field they belong to. The window draws
//! the section (`src/features/schema/show.ts`); `plan` is what Go to starts: the active collection tab shows its Schema
//! section.

use crate::schema::text;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::json::Json;
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use serde_json::json;

/// The section's tab name, as `tab.activate` takes it.
pub const SCHEMA_SECTION: &str = "schema";

/// Feature: schema.show — Go to's **Schema**: the active collection tab shows its Schema section.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let empty = |title: String, steps: Vec<Step>| Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after: vec![],
    };
    let Some(tab) = active_tab_of(&context.state.tabs) else {
        return Ok(run(empty(text::SECTION.to_owned(), vec![])));
    };
    let TabShows::Collection { collection, .. } = &tab.shows else {
        return Ok(run(empty(text::SECTION.to_owned(), vec![])));
    };
    Ok(run(empty(
        text::show::plan(collection),
        vec![Step::App(AppStep {
            text: text::show::step(collection),
            on_failure: None,
            group: None,
            action: "tab.activate".to_owned(),
            args: json!({ "tab": tab.id, "section": Json::String(SCHEMA_SECTION.to_owned()) }),
        })],
    )))
}

/// The feature, as the runner starts it.
pub const SHOW: OperationFeature = OperationFeature { id: "schema.show", plan };

#[cfg(test)]
mod tests {
    mod schema_show {
        use super::super::*;
        use crate::schema::testing::{context_in_tab, context_on};
        use datardo_shared::json::to_json;

        #[test]
        fn shows_the_schema_section_of_the_active_collection_tab() {
            let Outcome::Run { plan: shown } = plan(&context_in_tab("schema.show", false), &Answers::new()).unwrap()
            else {
                panic!("Expected a plan")
            };
            assert_eq!(
                to_json(&shown.steps),
                json!([{
                    "kind": "app",
                    "text": "show the Schema section of orders",
                    "action": "tab.activate",
                    "args": { "tab": "t1", "section": "schema" },
                }])
            );
            let Outcome::Run { plan: none } = plan(&context_on("schema.show", false), &Answers::new()).unwrap() else {
                panic!("Expected a plan")
            };
            assert!(none.steps.is_empty());
        }
    }
}
