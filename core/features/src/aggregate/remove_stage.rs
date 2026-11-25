//! Ported from `src/features/aggregate/remove-stage.ts`
//! Feature: aggregate.remove-stage
//!
//! Takes one stage (`args.stage`, from 0) out of the pipeline. The cards after it are numbered again, and the stage
//! shown follows: removing the stage shown or one before it shows the stage before, and when that leaves no stage
//! before or the last one, the whole pipeline is shown. The mark of error goes. Nothing runs.

use super::text;
use super::types::{
    ErrorMark, PipelineEditor, editor_of, editor_plan, editor_step, place_of, stage_arg, stage_name, with_stages,
};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};

/// The editor without the stage at `index`, with the stage shown that follows.
#[must_use]
pub fn without_stage(editor: &PipelineEditor, index: i64) -> PipelineEditor {
    let stages = editor
        .stages
        .iter()
        .enumerate()
        .filter(|(place, _)| i64::try_from(*place).ok() != Some(index))
        .map(|(_, stage)| stage.clone())
        .collect();
    let shown = match editor.shown {
        Some(shown) if index <= shown => Some(shown - 1),
        other => other,
    };
    with_stages(editor, stages, shown.filter(|shown| *shown >= 0), ErrorMark::ClearError)
}

/// Removes the stage named by `args.stage`.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let editor = editor_of(context, answers);
    let index = stage_arg(answers, &editor);
    let removed = index.and_then(|index| editor.stage_at(index));
    let (Some(place), Some(index), Some(removed)) = (place, index, removed) else {
        return Ok(run(editor_plan(text::plans::REMOVE_STAGE, vec![], vec![])));
    };
    let number = usize::try_from(index).unwrap_or(0) + 1;
    let step = text::steps::remove(number, stage_name(removed), &place.collection);
    let step = editor_step(step, &place, &without_stage(&editor, index));
    Ok(run(editor_plan(text::plans::REMOVE_STAGE, vec![step], vec![])))
}

/// Feature: aggregate.remove-stage.
pub const REMOVE_STAGE: OperationFeature = OperationFeature { id: "aggregate.remove-stage", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_remove_stage {
        use super::super::*;
        use crate::aggregate::testing::{after, context_on, editor_of, names, plan_of, stage, with_pipeline};
        use crate::aggregate::types::{Stage, StageError};
        use datardo_shared::feature::Danger;
        use serde_json::json;

        fn three() -> Vec<Stage> {
            vec![
                stage("$match", "{ status: \"paid\" }"),
                stage("$group", "{ _id: \"$customer\" }"),
                stage("$sort", "{ _id: 1 }"),
            ]
        }

        #[test]
        fn renumbers_the_stages_after_the_one_removed() {
            assert_eq!(names(&after(plan, &editor_of(three(), None), json!({ "stage": 1 }))), ["$match", "$sort"]);
        }

        #[test]
        fn keeps_the_same_stage_shown_when_a_stage_before_it_is_removed() {
            let mut four = three();
            four.push(stage("$limit", "5"));
            let removed = after(plan, &editor_of(four, Some(1)), json!({ "stage": 0 }));
            assert_eq!(removed["shown"], json!(0));
            assert_eq!(removed["stages"][0]["name"], json!("$group"));
        }

        #[test]
        fn shows_the_whole_pipeline_when_the_stage_shown_is_removed() {
            let removed = after(plan, &editor_of(three()[..2].to_vec(), Some(0)), json!({ "stage": 0 }));
            assert!(removed.get("shown").is_none());
            assert_eq!(names(&removed), ["$group"]);
        }

        #[test]
        fn removes_the_mark_of_error_with_the_stage() {
            let editor = PipelineEditor {
                error: Some(StageError { stage: 1.0, message: "bad".to_owned() }),
                ..editor_of(three(), None)
            };
            assert!(after(plan, &editor, json!({ "stage": 1 })).get("error").is_none());
        }

        #[test]
        fn asks_nothing_and_runs_nothing() {
            let plan = plan_of(plan(
                &context_on("aggregate.remove-stage", false),
                &with_pipeline(&editor_of(three(), None), json!({ "stage": 1 })),
            ));
            assert_eq!(plan.danger, Danger::None);
            assert!(plan.after.is_empty());
        }
    }
}
