//! Ported from `src/features/structure/commands.ts`
//! The commands of the structure area, each on the Commands line of its card (R2.3), which the list of every command
//! gathers: **Compare structure with…**, for the database of the active tab.

use super::text::show;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn area_commands() -> Vec<Command> {
    vec![command("structure.show", show::COMMAND_TITLE, None)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[test]
    fn lists_compare_structure_with() {
        assert_eq!(to_json(&area_commands()), json!([{ "id": "structure.show", "title": "Compare structure with…" }]));
    }
}
