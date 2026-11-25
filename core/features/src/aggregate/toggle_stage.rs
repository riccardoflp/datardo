//! Ported from `src/features/aggregate/toggle-stage.ts`
//! Feature: aggregate.toggle-stage
//!
//! Skips a stage without losing it, or takes it back: the checkbox **Enabled (uncheck to skip this stage)** on a card,
//! **Disable stage** and **Enable stage** in its menu. `args.stage` is the stage, from 0; `args.enabled` what it
//! becomes, the other of what it is when absent. A disabled stage is never sent nor parsed (`aggregate.build`); the
//! marks of the cards are worked out again from the stages. Nothing runs.

use super::text;
use super::types::{
    ErrorMark, Stage, editor_of, editor_plan, editor_step, place_of, stage_arg, stage_name, start_arg, with_stages,
};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;

/// Disables or enables the stage named by `args.stage`.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let editor = editor_of(context, answers);
    let index = stage_arg(answers, &editor);
    let stage = index.and_then(|index| editor.stage_at(index));
    let (Some(place), Some(index), Some(stage)) = (place, index, stage) else {
        return Ok(run(editor_plan(text::plans::DISABLE_STAGE, vec![], vec![])));
    };
    let enabled = start_arg(answers, "enabled").and_then(Json::as_bool).unwrap_or(!stage.enabled);
    let title = if enabled { text::plans::ENABLE_STAGE } else { text::plans::DISABLE_STAGE };
    if enabled == stage.enabled {
        return Ok(run(editor_plan(title, vec![], vec![])));
    }
    let position = usize::try_from(index).unwrap_or(0);
    let stages: Vec<Stage> = editor
        .stages
        .iter()
        .enumerate()
        .map(|(place, each)| if place == position { Stage { enabled, ..each.clone() } } else { each.clone() })
        .collect();
    let words = if enabled { text::steps::enable } else { text::steps::disable };
    let step = words(position + 1, stage_name(stage), &place.collection);
    let after = with_stages(&editor, stages, editor.shown, ErrorMark::KeepError);
    Ok(run(editor_plan(title, vec![editor_step(step, &place, &after)], vec![])))
}

/// Feature: aggregate.toggle-stage.
pub const TOGGLE_STAGE: OperationFeature = OperationFeature { id: "aggregate.toggle-stage", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_toggle_stage {
        use super::super::*;
        use crate::aggregate::testing::{after, editor_of, stage};
        use serde_json::json;

        #[test]
        fn changes_the_line_from_3_of_3_to_2_of_3_stages_enabled() {
            let three = vec![
                stage("$match", "{ status: \"paid\" }"),
                stage("$group", "{ _id: \"$customer\" }"),
                stage("$sort", "{ _id: 1 }"),
            ];
            let toggled = after(plan, &editor_of(three, None), json!({ "stage": 1 }));
            let enabled: Vec<bool> =
                toggled["stages"].as_array().unwrap().iter().map(|each| each["enabled"].as_bool().unwrap()).collect();
            assert_eq!(enabled, [true, false, true]);
        }
    }
}
