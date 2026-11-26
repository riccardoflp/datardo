//! Ported from `src/features/structure/open-in-playground.ts`
//! Feature: structure.open-in-playground
//!
//! Opens the script of the last comparison in a new playground on the right connection and database, where it can be
//! read, changed and run: one app step, `playground.open`, with what the playground is opened on. Nothing runs until
//! the user runs the playground (`playground.run`), which has its own rules for writes, so it works on a read-only
//! right connection. Pressing it twice opens two playgrounds.
//!
//! The request is the one of `playground.open` (M28): `{ connection, database, title, text, caret }`, a new playground
//! every time, titled as **New playground** titles it, with the caret at the first line of the script.

use super::model::arguments::{page_args, where_text};
use super::script::{ScriptOptions, structure_script};
use super::text;
use crate::nav::types::{app_plan, app_step};
use crate::playground::open::new_title;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::to_json;
use serde::{Deserialize, Serialize};

/// The app action that opens a new playground tab with a text.
pub const OPEN_PLAYGROUND_ACTION: &str = "playground.open";

/// Where the caret of a new playground is: at the first line of its text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaygroundCaret {
    /// At the first line.
    Start,
}

/// What a new playground is opened with: its connection, its default database, its title, its text and its caret.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PlaygroundOpening {
    /// The connection.
    pub connection: String,
    /// Its default database.
    pub database: String,
    /// Its title.
    pub title: String,
    /// Its text.
    pub text: String,
    /// Its caret.
    pub caret: PlaygroundCaret,
}

/// Feature: structure.open-in-playground — a new playground on the right side with the script.
///
/// # Errors
/// Never: without a comparison, nothing is opened.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = page_args(answers);
    let Some(comparison) = &args.comparison else {
        return Ok(run(app_plan(text::playground::TITLE, Vec::new(), Vec::new())));
    };
    let right = where_text(context, &comparison.right);
    let left = where_text(context, &comparison.left);
    let options = ScriptOptions {
        database: comparison.right.database.clone(),
        left: left.clone(),
        right: right.clone(),
        drops: args.drops,
    };
    let opening = PlaygroundOpening {
        connection: comparison.right.connection.clone(),
        database: comparison.right.database.clone(),
        title: new_title(&context.state, &comparison.right.connection),
        text: structure_script(&comparison.differences, &options),
        caret: PlaygroundCaret::Start,
    };
    let step = app_step(&text::playground::step(&right, &left), OPEN_PLAYGROUND_ACTION, to_json(&opening));
    Ok(run(app_plan(text::playground::TITLE, vec![step], Vec::new())))
}

/// The feature, as the runner starts it.
pub const OPEN_IN_PLAYGROUND: OperationFeature = OperationFeature { id: "structure.open-in-playground", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::structure::testing::{checked_call, plan_of, worked_example};
    use datardo_shared::feature::Step;
    use serde_json::json;

    fn options(drops: bool) -> ScriptOptions {
        ScriptOptions {
            database: "shop".to_owned(),
            left: "Dev › shop".to_owned(),
            right: "Production › shop".to_owned(),
            drops,
        }
    }

    mod structure_open_in_playground {
        use super::*;

        #[test]
        fn opens_a_new_playground_on_production_and_shop_whose_text_is_exactly_the_script() {
            let outcome = checked_call("playground.drops", plan);
            assert_eq!(
                to_json(&plan_of(&outcome).steps),
                json!([{
                    "kind": "app",
                    "text": "open a playground on Production › shop with the script that makes it like Dev › shop",
                    "action": "playground.open",
                    "args": {
                        "connection": "c-prod",
                        "database": "shop",
                        "title": "Playground 1",
                        "text": structure_script(&worked_example(), &options(true)),
                        "caret": "start",
                    },
                }])
            );
        }

        #[test]
        fn sends_nothing_to_the_right_database_and_opens_a_playground_each_time() {
            let first = checked_call("playground.whole", plan);
            let second = checked_call("playground.whole", plan);
            let (first, second) = (plan_of(&first), plan_of(&second));
            assert!(first.steps.iter().chain(&second.steps).all(|step| matches!(step, Step::App(_))));
            assert_eq!(second.steps, first.steps);
            assert_eq!(to_json(&first.danger), json!({ "kind": "none" }));
        }

        #[test]
        fn opens_on_a_read_only_right_connection_with_the_drops_commented_out() {
            let outcome = checked_call("playground.read-only", plan);
            let Some(Step::App(step)) = plan_of(&outcome).steps.first() else { panic!("Expected an app step.") };
            assert!(step.args["text"].as_str().unwrap().contains("// db.getCollection(\"legacy\").drop();"));
            assert!(plan_of(&checked_call("playground.no-args", plan)).steps.is_empty());
        }
    }
}
