//! Ported from `src/features/aggregate/add-stage.ts`
//! Feature: aggregate.add-stage
//!
//! Adds a `$match` stage at the end of the pipeline, with the template of `$match`, ready to be typed over. The stage
//! shown becomes the whole pipeline, and nothing runs. While the text is shown, the text is applied first and the
//! stage list comes back with the stages of the text and the new one after them.

use super::edit_as_text::{applied_editor, stages_of_editor};
use super::stage_template::stage_template;
use super::text;
use super::types::{ErrorMark, Stage, editor_of, editor_plan, editor_step, makers_of, place_of, with_stages};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};

/// The name of the stage added.
pub const ADDED_NAME: &str = "$match";

/// The stage added: `$match` with its template.
#[must_use]
pub fn added_stage() -> Stage {
    Stage { name: ADDED_NAME.to_owned(), body: stage_template(ADDED_NAME).unwrap_or("{}").to_owned(), enabled: true }
}

/// Adds a `$match` stage at the end.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Ok(run(editor_plan(text::plans::ADD_STAGE, vec![], vec![])));
    };
    let mut makers = makers_of(context);
    let editor = editor_of(context, answers);
    if let Err(message) = stages_of_editor(&editor, &mut makers) {
        return Ok(refuse("aggregate.add-stage/invalid-text", message));
    }
    let applied = applied_editor(&editor, &mut makers).unwrap_or(editor);
    let mut stages = applied.stages.clone();
    stages.push(added_stage());
    let added = with_stages(&applied, stages, None, ErrorMark::KeepError);
    let step = editor_step(text::steps::add(ADDED_NAME, &place.collection), &place, &added);
    Ok(run(editor_plan(text::plans::ADD_STAGE, vec![step], vec![])))
}

/// Feature: aggregate.add-stage.
pub const ADD_STAGE: OperationFeature = OperationFeature { id: "aggregate.add-stage", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_add_stage {
        use super::super::*;
        use crate::aggregate::testing::{
            after, context_on, editor_after, editor_of, names, plan_of, stage, step_text_of, with_pipeline, with_text,
        };
        use datardo_shared::feature::Danger;
        use serde_json::json;

        fn two() -> Vec<Stage> {
            vec![stage("$match", "{ status: \"paid\" }"), stage("$group", "{ _id: \"$customer\" }")]
        }

        #[test]
        fn adds_a_third_card_named_match_with_the_template_of_match() {
            let plan = plan_of(plan(
                &context_on("aggregate.add-stage", false),
                &with_pipeline(&editor_of(two(), None), json!({})),
            ));
            let added = editor_after(&plan);
            assert_eq!(added["stages"][2], json!({ "name": "$match", "body": "{\n  \n}", "enabled": true }));
            assert_eq!(added["stages"].as_array().unwrap().len(), 3);
            assert_eq!(step_text_of(&plan), "add the stage $match to the pipeline of orders");
            assert_eq!(plan.danger, Danger::None);
            assert!(plan.after.is_empty());
        }

        #[test]
        fn ends_the_stage_shown() {
            assert!(after(plan, &editor_of(two(), Some(0)), json!({})).get("shown").is_none());
        }

        #[test]
        fn goes_back_to_the_stages_of_a_valid_text_with_the_new_one_after_them() {
            let added = after(plan, &with_text(vec![], "[ { $match: { a: 1 } } ]"), json!({}));
            assert!(added.get("text").is_none());
            assert_eq!(names(&added), ["$match", "$match"]);
        }

        #[test]
        fn adds_nothing_to_a_text_that_does_not_parse() {
            let outcome = plan(
                &context_on("aggregate.add-stage", false),
                &with_pipeline(&with_text(vec![], "[ { $match: "), json!({})),
            );
            let Ok(Outcome::Refuse { code, message }) = outcome else { panic!("Expected a refusal") };
            assert_eq!(code.as_str(), "aggregate.add-stage/invalid-text");
            assert!(message.starts_with("Invalid pipeline: "));
        }
    }
}
