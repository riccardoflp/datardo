//! Ported from `src/features/compare/commands.ts`
//! The commands of the compare area, each on the Commands line of its card (R2.3), which the list of every command
//! gathers. **Compare with…** compares the collection of the active tab.

use super::text;
use crate::command::{Command, command};

/// The commands of the compare area, in the order Go to lists them.
#[must_use]
pub fn area_commands() -> Vec<Command> {
    vec![command("compare.show", text::commands::SHOW, None)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[test]
    fn lists_compare_with() {
        assert_eq!(to_json(&area_commands()), json!([{ "id": "compare.show", "title": "Compare with…" }]));
    }
}
