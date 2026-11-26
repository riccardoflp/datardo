//! Ported from `src/features/structure/copy-script.ts`
//! Feature: structure.copy-script
//!
//! Copies the script of the last comparison (`structure.script`), with the drops commented out or not as **Include
//! drops in the script** says, or the steps of one difference alone (`args.difference`), to paste them in a shell, a
//! migration or a review. It changes only the clipboard, so it works on a read-only right connection. Started with
//! the arguments of the page (`model/arguments.rs`).

use super::model::arguments::{page_args, where_text};
use super::model::order::difference_name;
use super::script::{ScriptOptions, difference_script, structure_script};
use super::text;
use crate::nav::types::{app_plan, app_step};
use datardo_shared::feature::{After, Answers, Context, Decided, Level, OperationFeature, Outcome, run};
use serde_json::json;

/// The app action that puts a text on the clipboard.
pub const COPY_ACTION: &str = "nav.copy";

/// Feature: structure.copy-script — the script, or the steps of one difference, to the clipboard.
///
/// # Errors
/// Never: without a comparison, nothing is copied.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = page_args(answers);
    let Some(comparison) = &args.comparison else {
        return Ok(run(app_plan(text::copy::TITLE, Vec::new(), Vec::new())));
    };
    let right = where_text(context, &comparison.right);
    let left = where_text(context, &comparison.left);
    let one = comparison.differences.iter().find(|difference| args.difference.as_ref() == Some(&difference.id));
    let step = match one {
        None => {
            let options = ScriptOptions {
                database: comparison.right.database.clone(),
                left: left.clone(),
                right: right.clone(),
                drops: args.drops,
            };
            app_step(
                &text::copy::whole(&right, &left),
                COPY_ACTION,
                json!({ "text": structure_script(&comparison.differences, &options) }),
            )
        }
        Some(one) => app_step(
            &text::copy::one(&difference_name(one)),
            COPY_ACTION,
            json!({ "text": difference_script(one, &comparison.right.database, args.drops) }),
        ),
    };
    let notified = After::Notify {
        level: Level::Success,
        text: text::copy::COPIED.to_owned(),
        actions: None,
        details: None,
        element: None,
    };
    Ok(run(app_plan(text::copy::TITLE, vec![step], vec![notified])))
}

/// The feature, as the runner starts it.
pub const COPY_SCRIPT: OperationFeature = OperationFeature { id: "structure.copy-script", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::structure::testing::{checked_call, plan_of, worked_example};
    use datardo_shared::feature::{AppStep, Step};
    use datardo_shared::json::to_json;

    fn options(drops: bool) -> ScriptOptions {
        ScriptOptions {
            database: "shop".to_owned(),
            left: "Dev › shop".to_owned(),
            right: "Production › shop".to_owned(),
            drops,
        }
    }

    fn copied(outcome: &Outcome) -> (AppStep, String) {
        match plan_of(outcome).steps.first() {
            Some(Step::App(step)) => (step.clone(), step.args["text"].as_str().unwrap_or_default().to_owned()),
            other => panic!("Expected an app step, got {other:?}"),
        }
    }

    mod structure_copy_script {
        use super::*;

        #[test]
        fn copies_the_whole_script_drops_commented_out_or_not_as_include_drops_in_the_script_says() {
            let differences = worked_example();
            let (step, text) = copied(&checked_call("copy.whole", plan));
            assert_eq!(step.action, "nav.copy");
            assert_eq!(step.text, "copy the script that makes Production › shop like Dev › shop to the clipboard");
            assert_eq!(text, structure_script(&differences, &options(false)));
            assert!(text.contains("// db.getCollection(\"legacy\").drop();"));
            let (_, including) = copied(&checked_call("copy.whole-drops", plan));
            assert_eq!(including, structure_script(&differences, &options(true)));
            assert!(including.contains("\ndb.getCollection(\"legacy\").drop();"));
        }

        #[test]
        fn copies_the_steps_of_every_difference_also_of_the_rows_the_list_hides() {
            let (_, text) = copied(&checked_call("copy.chosen-none", plan));
            for command in
                ["createIndex({ status: 1 })", "collMod: \"users\"", "createView(\"big\"", "dropIndex(\"old_1\")"]
            {
                assert!(text.contains(command), "{command}");
            }
        }

        #[test]
        fn copies_the_lines_of_one_difference_alone_ending_with_a_new_line() {
            let (step, text) = copied(&checked_call("copy.one", plan));
            assert_eq!(step.text, "copy the steps of orders index status_1 to the clipboard");
            assert_eq!(text, "db.getCollection(\"orders\").createIndex({ status: 1 });\n");
        }

        #[test]
        fn copies_the_script_that_says_nothing_is_to_change_when_the_structures_are_the_same() {
            let (_, text) = copied(&checked_call("copy.same", plan));
            assert!(text.contains("// Nothing to change: the structures are the same."));
        }

        #[test]
        fn works_on_a_read_only_right_connection_with_no_danger_and_says_it_copied() {
            let outcome = checked_call("copy.read-only", plan);
            let planned = plan_of(&outcome);
            assert_eq!(to_json(&planned.danger), json!({ "kind": "none" }));
            assert_eq!(planned.steps.len(), 1);
            assert_eq!(
                to_json(&planned.after),
                json!([{ "kind": "notify", "level": "success", "text": "Copied to the clipboard" }])
            );
        }

        #[test]
        fn copies_nothing_without_a_comparison() {
            assert!(plan_of(&checked_call("copy.no-args", plan)).steps.is_empty());
        }
    }
}
