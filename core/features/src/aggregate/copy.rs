//! Ported from `src/features/aggregate/copy.ts`
//! Feature: aggregate.copy
//!
//! Copies the whole pipeline as mongosh text (`aggregate.to-text`), even while a stage is shown, without its disabled
//! stages. While the text is shown, the text is read first: one that does not parse is refused and nothing is copied.

use super::edit_as_text::stages_of_editor;
use super::text;
use super::to_text::pipeline_text;
use super::types::{editor_of, editor_plan, makers_of, place_of};
use datardo_shared::feature::{Answers, AppStep, Context, Decided, OperationFeature, Outcome, Step, refuse, run};
use serde_json::json;

/// The app action that puts a text on the clipboard (`nav.copy-path` uses it too).
pub const COPY_ACTION: &str = "nav.copy";

/// Copies the pipeline to the clipboard.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Ok(run(editor_plan(text::plans::COPY, vec![], vec![])));
    };
    let read = match stages_of_editor(&editor_of(context, answers), &mut makers_of(context)) {
        Ok(read) => read,
        Err(message) => return Ok(refuse("aggregate.copy/invalid-text", message)),
    };
    let step = Step::App(AppStep {
        text: text::steps::copy(&place.collection),
        on_failure: None,
        group: None,
        action: COPY_ACTION.to_owned(),
        args: json!({ "text": pipeline_text(&read.stages) }),
    });
    // The status line says *Copied to the clipboard* once the window learns that the copy is done.
    Ok(run(editor_plan(text::plans::COPY, vec![step], vec![])))
}

/// Feature: aggregate.copy.
pub const COPY: OperationFeature = OperationFeature { id: "aggregate.copy", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_copy {
        use super::super::*;
        use crate::aggregate::testing::{context_on, editor_of, off, plan_of, stage, with_pipeline, with_text};
        use crate::aggregate::types::{PipelineEditor, Stage};
        use datardo_shared::json::Json;

        fn copied(editor: &PipelineEditor) -> Json {
            let plan = plan_of(plan(&context_on("aggregate.copy", false), &with_pipeline(editor, json!({}))));
            match plan.steps.first() {
                Some(Step::App(step)) => {
                    assert_eq!(step.action, COPY_ACTION);
                    step.args.clone()
                }
                other => panic!("Expected an app step, got {other:?}"),
            }
        }

        fn paid_and_ten() -> Vec<Stage> {
            vec![stage("$match", "{ status: \"paid\" }"), stage("$limit", "10")]
        }

        #[test]
        fn copies_the_four_lines_of_the_pipeline() {
            assert_eq!(
                copied(&editor_of(paid_and_ten(), None)),
                json!({ "text": "[\n  { $match: { status: \"paid\" } },\n  { $limit: 10 }\n]" })
            );
        }

        #[test]
        fn copies_the_whole_pipeline_while_a_stage_is_shown_without_its_disabled_stages() {
            let mut stages = paid_and_ten();
            stages.push(off("$sort", "{ a: 1 }"));
            assert_eq!(
                copied(&editor_of(stages, Some(0))),
                json!({ "text": "[\n  { $match: { status: \"paid\" } },\n  { $limit: 10 }\n]" })
            );
        }

        #[test]
        fn copies_brackets_for_an_empty_pipeline() {
            assert_eq!(copied(&editor_of(vec![], None)), json!({ "text": "[]" }));
        }

        #[test]
        fn copies_nothing_from_a_text_that_does_not_parse() {
            let outcome = plan(
                &context_on("aggregate.copy", false),
                &with_pipeline(&with_text(vec![], "[ { $match: "), json!({})),
            );
            let Ok(Outcome::Refuse { code, .. }) = outcome else { panic!("Expected a refusal") };
            assert_eq!(code.as_str(), "aggregate.copy/invalid-text");
        }
    }
}
