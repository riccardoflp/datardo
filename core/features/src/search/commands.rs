//! Ported from `src/features/search/commands.ts`
//! The commands of the search area, each on the Commands line of its card (R2.3), which the list of every command
//! gathers. **Search documents** opens the Search documents page of the current connection.

use super::text;
use crate::command::{Command, command};

/// The commands of the search area, in the order Go to lists them.
#[must_use]
pub fn area_commands() -> Vec<Command> {
    vec![command("search.show", text::commands::SHOW, None)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_search_documents() {
        assert_eq!(area_commands(), vec![command("search.show", "Search documents", None)]);
    }
}
