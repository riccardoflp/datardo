//! Ported from `src/features/aggregate/move-stage.ts`
//! Feature: aggregate.move-stage
//!
//! Changes the place of a stage among the others: **Move left** and **Move right** on a card, and the commands
//! `aggregate.move-stage:left` and `aggregate.move-stage:right` for the stage whose body has the focus. The window
//! sends the stage in `args.stage` and the direction in `args.to` (`left`, `right`, or a place from 0). The whole
//! pipeline is shown after, the mark of error goes, a disabled stage stays disabled, and nothing runs.

use super::text;
use super::types::{
    ErrorMark, PipelineEditor, editor_of, editor_plan, editor_step, integer_of, place_of, stage_arg, stage_name,
    start_arg, with_stages,
};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;

/// A direction a stage moves in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    /// To the left, before the stage before it.
    Left,
    /// To the right, after the stage after it.
    Right,
}

/// Whether **Move left** or **Move right** is enabled for the stage at `index`.
#[must_use]
pub fn can_move(editor: &PipelineEditor, index: i64, direction: Direction) -> bool {
    match direction {
        Direction::Left => index > 0,
        Direction::Right => index < editor.count() - 1,
    }
}

/// The place, from 0, the stage goes to; `None` when it cannot move there.
fn place_to(answers: &Answers, editor: &PipelineEditor, index: i64) -> Option<i64> {
    let to = match answers.get("args") {
        Some(Json::String(to)) => Some(Json::String(to.clone())),
        _ => start_arg(answers, "to").cloned(),
    };
    let direction = match to.as_ref().and_then(Json::as_str) {
        Some("left") => Some(Direction::Left),
        Some("right") => Some(Direction::Right),
        _ => None,
    };
    if let Some(direction) = direction {
        let step = if direction == Direction::Left { -1 } else { 1 };
        return can_move(editor, index, direction).then_some(index + step);
    }
    integer_of(to.as_ref()).filter(|to| *to >= 0 && *to < editor.count() && *to != index)
}

/// The editor with the stage at `index` moved to `to`, the whole pipeline shown and no mark of error.
#[must_use]
pub fn with_stage_moved(editor: &PipelineEditor, index: usize, to: usize) -> PipelineEditor {
    let mut stages = editor.stages.clone();
    if index < stages.len() {
        let moved = stages.remove(index);
        stages.insert(to.min(stages.len()), moved);
    }
    with_stages(editor, stages, None, ErrorMark::ClearError)
}

/// Moves the stage named by `args.stage` left, right or to a place.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let editor = editor_of(context, answers);
    let index = stage_arg(answers, &editor);
    let moved = index.and_then(|index| editor.stage_at(index));
    let to = index.and_then(|index| place_to(answers, &editor, index));
    let (Some(place), Some(index), Some(moved), Some(to)) = (place, index, moved, to) else {
        return Ok(run(editor_plan(text::plans::MOVE_STAGE, vec![], vec![])));
    };
    let (index, to) = (usize::try_from(index).unwrap_or(0), usize::try_from(to).unwrap_or(0));
    let step = text::steps::move_(index + 1, stage_name(moved), &place.collection, to + 1);
    let step = editor_step(step, &place, &with_stage_moved(&editor, index, to));
    Ok(run(editor_plan(text::plans::MOVE_STAGE, vec![step], vec![])))
}

/// Feature: aggregate.move-stage.
pub const MOVE_STAGE: OperationFeature = OperationFeature { id: "aggregate.move-stage", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_move_stage {
        use super::super::*;
        use crate::aggregate::testing::{
            after, context_on, editor_of, names, off, plan_of, stage, step_text_of, with_pipeline,
        };
        use crate::aggregate::types::Stage;
        use serde_json::json;

        fn list() -> Vec<Stage> {
            vec![stage("$match", "{}"), stage("$sort", "{ a: 1 }"), stage("$limit", "10")]
        }

        #[test]
        fn moves_stage_1_to_the_right() {
            let moved = after(plan, &editor_of(list(), None), json!({ "stage": 0, "to": "right" }));
            assert_eq!(names(&moved), ["$sort", "$match", "$limit"]);
        }

        #[test]
        fn cannot_move_the_first_stage_left_nor_the_last_right() {
            assert!(!can_move(&editor_of(list(), None), 0, Direction::Left));
            assert!(!can_move(&editor_of(list(), None), 2, Direction::Right));
            assert!(can_move(&editor_of(list(), None), 1, Direction::Left));
        }

        #[test]
        fn ends_the_stage_shown() {
            let moved = after(plan, &editor_of(list(), Some(1)), json!({ "stage": 0, "to": "right" }));
            assert!(moved.get("shown").is_none());
        }

        #[test]
        fn keeps_a_disabled_stage_disabled() {
            let editor = editor_of(vec![off("$match", "{}"), stage("$limit", "1")], None);
            let moved = after(plan, &editor, json!({ "stage": 0, "to": "right" }));
            assert_eq!(moved["stages"][1]["enabled"], json!(false));
        }

        #[test]
        fn says_the_move_in_its_step() {
            let three = vec![
                stage("$match", "{ status: \"paid\" }"),
                stage("$group", "{ _id: \"$customer\" }"),
                stage("$sort", "{ _id: 1 }"),
            ];
            let answers = with_pipeline(&editor_of(three, None), json!({ "stage": 1, "to": "left" }));
            let plan = plan_of(plan(&context_on("aggregate.move-stage", false), &answers));
            assert_eq!(step_text_of(&plan), "move stage 2 ($group) of the pipeline of orders to place 1");
        }
    }
}
