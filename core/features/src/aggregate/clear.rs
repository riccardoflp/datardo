//! Ported from `src/features/aggregate/clear.ts`
//! Feature: aggregate.clear
//!
//! Empties the pipeline and shows the documents of the collection again: the empty pipeline is run, so the table shows
//! the first page of the documents. While the text is shown, the text becomes `[]`. No confirmation is asked. The
//! window that started it then runs the empty pipeline from its first page (`aggregate.run`): the output of a read
//! goes back to the control that started it, so the plan does not start the read itself.

use super::text;
use super::types::{EditorText, PipelineEditor, editor_of, editor_plan, editor_step, place_of};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};

/// Removes every stage; the window runs the empty pipeline once it is done.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Ok(run(editor_plan(text::plans::CLEAR, vec![], vec![])));
    };
    let editor = editor_of(context, answers);
    let text = editor.text.as_ref().map(|_| EditorText { value: "[]".to_owned(), invalid: None });
    let cleared = PipelineEditor { text, ..PipelineEditor::default() };
    let step = editor_step(text::steps::clear(&place.collection), &place, &cleared);
    Ok(run(editor_plan(text::plans::CLEAR, vec![step], vec![])))
}

/// Feature: aggregate.clear.
pub const CLEAR: OperationFeature = OperationFeature { id: "aggregate.clear", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_clear {
        use super::super::*;
        use crate::aggregate::testing::{
            after, context_on, editor_after, editor_of, plan_of, stage, with_pipeline, with_text,
        };
        use datardo_shared::feature::Danger;
        use serde_json::json;

        fn three() -> Vec<crate::aggregate::types::Stage> {
            vec![
                stage("$match", "{ status: \"paid\" }"),
                stage("$group", "{ _id: \"$customer\" }"),
                stage("$sort", "{ _id: 1 }"),
            ]
        }

        #[test]
        fn leaves_no_card_and_runs_the_empty_pipeline() {
            let plan = plan_of(plan(
                &context_on("aggregate.clear", false),
                &with_pipeline(&editor_of(three(), None), json!({})),
            ));
            assert_eq!(editor_after(&plan)["stages"], json!([]));
            assert_eq!(plan.danger, Danger::None);
            // The window that started it runs the empty pipeline (aggregate.run) once the plan is done.
            assert!(plan.after.is_empty());
        }

        #[test]
        fn empties_the_text_to_brackets() {
            let cleared = after(plan, &with_text(three(), "[ { $limit: 1 } ]"), json!({}));
            assert_eq!(cleared["text"]["value"], json!("[]"));
        }
    }
}
