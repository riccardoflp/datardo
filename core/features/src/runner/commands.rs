//! Ported from `src/features/runner/commands.ts`
//! The commands of the runner area, each on the Commands line of its card (R2.3).

use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![command("runner.log", "Show log", None), command("runner.cancel", "Cancel work in progress", None)]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[test]
    fn lists_show_log_and_cancel_work_in_progress() {
        assert_eq!(
            to_json(&commands()),
            json!([
                { "id": "runner.log", "title": "Show log" },
                { "id": "runner.cancel", "title": "Cancel work in progress" },
            ])
        );
    }
}
