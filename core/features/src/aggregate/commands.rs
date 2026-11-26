//! Ported from `src/features/aggregate/commands.ts`
//! The commands of the aggregate area, each on the Commands line of its card (R2.3), which the list of every command
//! gathers. Those that act on a stage act on the stage whose body has the focus.

use super::text;
use crate::command::{Command, command};

/// The commands of the aggregate area.
#[must_use]
pub fn area_commands() -> Vec<Command> {
    vec![
        command("aggregate.add-stage", text::commands::ADD_STAGE, None),
        command("aggregate.move-stage:left", text::commands::MOVE_LEFT, None),
        command("aggregate.move-stage:right", text::commands::MOVE_RIGHT, None),
        command("aggregate.clear", text::commands::CLEAR, None),
        command("aggregate.edit-as-text:text", text::commands::EDIT_AS_TEXT, None),
        command("aggregate.edit-as-text:stages", text::commands::EDIT_AS_STAGES, None),
        command("aggregate.copy", text::commands::COPY, None),
        command("aggregate.run", text::commands::RUN, None),
        command("aggregate.save-as-view", text::commands::SAVE_AS_VIEW, None),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[test]
    fn lists_the_commands_of_the_pipeline_editor_without_keys() {
        let listed = to_json(&area_commands());
        assert_eq!(listed[0], json!({ "id": "aggregate.add-stage", "title": "Add stage" }));
        assert_eq!(listed[8], json!({ "id": "aggregate.save-as-view", "title": "Save pipeline as view…" }));
        assert_eq!(area_commands().len(), 9);
    }
}
