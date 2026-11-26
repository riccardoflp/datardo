//! Ported from `src/features/mcp/commands.ts`
//! The commands of the MCP server's area, each on the Commands line of its card (R2.3).

use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("mcp.setup", "Set up the MCP server for AI assistants…", None),
        command("mcp.access-token", "Generate a new MCP access token", None),
        command("mcp.change-port", "Change MCP server port…", None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_setup_the_access_token_and_the_port() {
        let ids: Vec<String> = commands().into_iter().map(|each| each.id).collect();
        assert_eq!(ids, ["mcp.setup", "mcp.access-token", "mcp.change-port"]);
    }
}
