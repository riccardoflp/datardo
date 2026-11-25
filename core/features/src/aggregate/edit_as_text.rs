//! Ported from `src/features/aggregate/edit-as-text.ts`
//! Feature: aggregate.edit-as-text
//!
//! Switches between the stage list and one editor with the whole pipeline. Going to the text, the editor holds the
//! text of the stages (`aggregate.to-text`); going back, the stages are those of the text (`aggregate.from-text`), all
//! enabled, and the whole pipeline is shown; when the text was not changed, the stages are left as they were, disabled
//! ones included. A text that does not parse is refused, and the text stays shown.

use super::from_text::pipeline_stages;
use super::mongosh::helpers::Makers;
use super::text;
use super::to_text::pipeline_text;
use super::types::{
    EditorText, ErrorMark, PipelineEditor, Stage, editor_of, editor_plan, editor_step, makers_of, place_of, start_arg,
    with_stages,
};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::json::Json;

/// The stages an editor holds: those of its text while the text is shown and was changed (`changed`), else its own.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EditorStages {
    /// The stages.
    pub stages: Vec<Stage>,
    /// Whether they are those of a text that was changed.
    pub changed: bool,
}

/// The stages of the editor; while the text is shown, those of the text, or why the text is not a pipeline.
///
/// # Errors
/// The message when the text does not parse.
pub fn stages_of_editor(editor: &PipelineEditor, makers: &mut Makers<'_>) -> Result<EditorStages, String> {
    match &editor.text {
        Some(text) if text.value != pipeline_text(&editor.stages) => pipeline_stages(&text.value, makers)
            .map(|stages| EditorStages { stages, changed: true })
            .map_err(|message| text::errors::invalid_pipeline(&message)),
        _ => Ok(EditorStages { stages: editor.stages.clone(), changed: false }),
    }
}

/// The editor with its text applied, as the stage list shows it: the stages of the text and the whole pipeline when
/// the text changed, the editor as it was otherwise. `None` for a text that does not parse.
#[must_use]
pub fn applied_editor(editor: &PipelineEditor, makers: &mut Makers<'_>) -> Option<PipelineEditor> {
    let read = stages_of_editor(editor, makers).ok()?;
    let rest = PipelineEditor { text: None, ..editor.clone() };
    Some(if read.changed { with_stages(&rest, read.stages, None, ErrorMark::ClearError) } else { rest })
}

/// The editor after a change made on the stages of `before`: while the text was shown, it shows the new text.
#[must_use]
pub fn with_text_kept(before: &PipelineEditor, after: PipelineEditor) -> PipelineEditor {
    if before.text.is_none() {
        return after;
    }
    let value = pipeline_text(&after.stages);
    PipelineEditor { text: Some(EditorText { value, invalid: None }), ..after }
}

/// Where the command or the button goes: the text, or the stages; the other one of what is shown when none is said.
fn wants_text(answers: &Answers, editor: &PipelineEditor) -> bool {
    let asked = match answers.get("args") {
        Some(Json::String(to)) => Some(to.as_str()),
        _ => start_arg(answers, "to").and_then(Json::as_str),
    };
    match asked {
        Some("text") => true,
        Some("stages") => false,
        _ => editor.text.is_none(),
    }
}

/// Shows the pipeline as text, or as stages again.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let editor = editor_of(context, answers);
    let to_text = wants_text(answers, &editor);
    let title = if to_text { text::plans::EDIT_AS_TEXT } else { text::plans::EDIT_AS_STAGES };
    let Some(place) = place.filter(|_| to_text != editor.text.is_some()) else {
        return Ok(run(editor_plan(title, vec![], vec![])));
    };
    if to_text {
        let value = pipeline_text(&editor.stages);
        let shown = PipelineEditor { text: Some(EditorText { value, invalid: None }), ..editor };
        let step = editor_step(text::steps::as_text(&place.collection), &place, &shown);
        return Ok(run(editor_plan(title, vec![step], vec![])));
    }
    if let Err(message) = stages_of_editor(&editor, &mut makers_of(context)) {
        return Ok(refuse("aggregate.edit-as-text/invalid-text", message));
    }
    let back = applied_editor(&editor, &mut makers_of(context)).unwrap_or(editor);
    let step = editor_step(text::steps::as_stages(&place.collection), &place, &back);
    Ok(run(editor_plan(title, vec![step], vec![])))
}

/// Feature: aggregate.edit-as-text.
pub const EDIT_AS_TEXT: OperationFeature = OperationFeature { id: "aggregate.edit-as-text", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_edit_as_text {
        use super::super::*;
        use crate::aggregate::testing::{
            after, after_json, context_on, editor_of, off, stage, with_pipeline, with_text,
        };
        use crate::aggregate::types::editor_json;
        use datardo_shared::ids::RefusalCode;
        use serde_json::json;

        fn paid_and_ten() -> Vec<Stage> {
            vec![stage("$match", "{ status: \"paid\" }"), stage("$limit", "10")]
        }

        #[test]
        fn shows_the_stages_as_a_text_of_four_lines() {
            let shown = after(plan, &editor_of(paid_and_ten(), None), json!({ "to": "text" }));
            assert_eq!(shown["text"]["value"], json!("[\n  { $match: { status: \"paid\" } },\n  { $limit: 10 }\n]"));
        }

        #[test]
        fn shows_brackets_for_an_empty_pipeline_and_the_hint() {
            assert_eq!(after(plan, &editor_of(vec![], None), json!({ "to": "text" }))["text"]["value"], json!("[]"));
            assert_eq!(
                text::editor::TEXT_HINT,
                "[ { $match: { field: \"value\" } }, { $group: { _id: \"$field\", n: { $sum: 1 } } } ]"
            );
        }

        #[test]
        fn reads_a_pasted_text_into_enabled_cards() {
            let editor = with_text(vec![], "[ { $match: { a: 1 } }, { $sort: { a: -1 } } ]");
            let stages = after(plan, &editor, json!({ "to": "stages" }));
            assert!(stages.get("text").is_none());
            let expected =
                editor_json(&editor_of(vec![stage("$match", "{ a: 1 }"), stage("$sort", "{ a: -1 }")], None));
            assert_eq!(stages["stages"], expected["stages"]);
        }

        #[test]
        fn keeps_a_disabled_stage_when_the_text_is_not_changed_and_drops_it_otherwise() {
            let with_off = vec![stage("$match", "{ a: 1 }"), off("$limit", "5")];
            let shown = after(plan, &editor_of(with_off.clone(), None), json!({ "to": "text" }));
            let back = after_json(plan, shown.clone(), json!({ "to": "stages" }));
            assert_eq!(back["stages"], editor_json(&editor_of(with_off, None))["stages"]);
            let mut changed = shown;
            changed["text"] = json!({ "value": "[ { $match: { a: 2 } } ]" });
            let back = after_json(plan, changed, json!({ "to": "stages" }));
            assert_eq!(back["stages"], editor_json(&editor_of(vec![stage("$match", "{ a: 2 }")], None))["stages"]);
        }

        #[test]
        fn stays_on_a_text_whose_item_is_not_a_stage() {
            let answers = with_pipeline(&with_text(vec![], "[ { a: 1 } ]"), json!({ "to": "stages" }));
            assert_eq!(
                plan(&context_on("aggregate.edit-as-text", false), &answers),
                Ok(Outcome::Refuse {
                    code: RefusalCode::from("aggregate.edit-as-text/invalid-text"),
                    message: "Invalid pipeline: Stage 1 must be an object with a single $operator key".to_owned(),
                })
            );
        }
    }
}
