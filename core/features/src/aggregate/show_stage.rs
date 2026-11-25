//! Ported from `src/features/aggregate/show-stage.ts`
//! Feature: aggregate.show-stage
//!
//! Shows in the table what the pipeline returns up to one stage (`args.stage`, from 0), or the whole pipeline (no
//! stage: **show full pipeline**). The number of the stage already shown, and the number of the last stage, show the
//! whole pipeline. The window that started it then runs the pipeline up to the stage shown from its first page
//! (`aggregate.run`), since the output of a read goes back to the control that started it; the stages after it are not
//! sent.

use super::text;
use super::types::{
    ErrorMark, PipelineEditor, editor_of, editor_plan, editor_step, place_of, stage_arg, stage_name, with_stages,
};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};

/// The stage shown after a click on the number of the stage at `index`, or on **show full pipeline** (`None`).
#[must_use]
pub fn shown_after(editor: &PipelineEditor, index: Option<i64>) -> Option<i64> {
    index.filter(|index| Some(*index) != editor.shown && *index < editor.count() - 1)
}

/// The name the number of a stage has for a screen reader.
#[must_use]
pub fn number_label(editor: &PipelineEditor, index: i64) -> &'static str {
    if editor.shown == Some(index) { text::editor::PREVIEWING } else { text::editor::SHOW_UP_TO }
}

/// Shows the output of a stage, or of the whole pipeline; the window runs it once it is done.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Ok(run(editor_plan(text::plans::SHOW_STAGE, vec![], vec![])));
    };
    let editor = editor_of(context, answers);
    let shown = shown_after(&editor, stage_arg(answers, &editor));
    let after = with_stages(&editor, editor.stages.clone(), shown, ErrorMark::KeepError);
    let stage = shown.and_then(|shown| editor.stage_at(shown).map(|stage| (shown, stage)));
    let step = match stage {
        Some((shown, stage)) => {
            text::steps::show(usize::try_from(shown).unwrap_or(0) + 1, stage_name(stage), &place.collection)
        }
        None => text::steps::show_whole(&place.collection),
    };
    Ok(run(editor_plan(text::plans::SHOW_STAGE, vec![editor_step(step, &place, &after)], vec![])))
}

/// Feature: aggregate.show-stage.
pub const SHOW_STAGE: OperationFeature = OperationFeature { id: "aggregate.show-stage", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_show_stage {
        use super::super::*;
        use crate::aggregate::testing::{after, after_json, context_on, editor_of, plan_of, stage, with_pipeline};
        use crate::aggregate::types::Stage;
        use serde_json::json;

        fn three() -> Vec<Stage> {
            vec![
                stage("$match", "{ status: \"paid\" }"),
                stage("$group", "{ _id: \"$customer\" }"),
                stage("$sort", "{ _id: 1 }"),
            ]
        }

        #[test]
        fn shows_stage_1_and_the_whole_pipeline_when_clicked_again() {
            let shown = after(plan, &editor_of(three(), None), json!({ "stage": 0 }));
            assert_eq!(shown["shown"], json!(0));
            let again = after_json(plan, shown, json!({ "stage": 0 }));
            assert!(again.get("shown").is_none());
        }

        #[test]
        fn shows_the_whole_pipeline_for_the_last_stage() {
            assert!(after(plan, &editor_of(three(), None), json!({ "stage": 2 })).get("shown").is_none());
        }

        #[test]
        fn leaves_the_run_to_the_window_that_started_it() {
            let answers = with_pipeline(&editor_of(three(), None), json!({ "stage": 0 }));
            let plan = plan_of(plan(&context_on("aggregate.show-stage", false), &answers));
            assert!(plan.after.is_empty());
            assert_eq!(plan.steps[0].text(), "show the output of stage 1 ($match) of the pipeline of orders");
        }
    }
}
