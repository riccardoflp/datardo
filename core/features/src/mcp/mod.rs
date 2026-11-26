//! Ported from `src/features/mcp/index.ts`
//! The MCP server's area as the runner and the main process use it: the Operations the runner starts, every tool of
//! the server with the group that answers it, and the one function that steps a call ([`tool_step`]). The tools are
//! not features the runner starts: the app's server calls [`tool_step`] round after round, sending what each step asks
//! and adding the replies to `call.rounds`, until the step is an answer or a failure.

pub mod access_token;
pub mod arguments;
pub mod change_port;
pub mod commands;
pub mod data_model_tools;
pub mod data_tools;
pub mod debugging_tools;
pub mod deployment_tools;
pub mod log;
pub mod output_limits;
pub mod performance_tools;
pub mod protocol;
pub mod read_data;
pub mod redis_key_tools;
pub mod redis_server_tools;
pub mod refuse_write_stages;
pub mod server;
pub mod setup;
pub mod tab_tools;
pub mod text;
pub mod tool;
pub mod types;

use datardo_shared::feature::{Context, Failure, RunnableFeature};
use datardo_shared::state::settings::SettingsState;
use read_data::{mcp_settings, offered_tools};
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;
use tool::schemas::ToolGroupOf;
use types::{ToolCall, ToolDefinition, ToolStep};

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(server::SERVER),
        RunnableFeature::Operation(access_token::ACCESS_TOKEN),
        RunnableFeature::Operation(setup::SETUP),
        RunnableFeature::Operation(change_port::CHANGE_PORT),
    ]
}

/// The groups of tools, in the order `tools/list` gives them.
#[must_use]
pub fn tool_groups() -> &'static [ToolGroupOf] {
    static GROUPS: LazyLock<Vec<ToolGroupOf>> = LazyLock::new(|| {
        vec![
            data_tools::group(),
            data_model_tools::group(),
            debugging_tools::group(),
            performance_tools::group(),
            deployment_tools::group(),
            redis_key_tools::group(),
            redis_server_tools::group(),
            tab_tools::group(),
        ]
    });
    &GROUPS
}

/// Every tool of the server.
#[must_use]
pub fn all_tools() -> Vec<ToolDefinition> {
    tool_groups().iter().flat_map(|group| group.tools.iter().cloned()).collect()
}

/// The tools that wait for the card whose page or read they use, by the card: a tool is offered only once its feature
/// is built (the roadmap, M29, "Beyond the cards"). Every card is built, so none waits now; a new tool whose card is
/// not built yet is named here until its milestone.
#[must_use]
pub fn waiting_tools() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::new()
}

/// The tools whose cards are built.
#[must_use]
pub fn built_tools() -> Vec<ToolDefinition> {
    let waiting = waiting_tools();
    all_tools().into_iter().filter(|tool| !waiting.contains_key(tool.name.as_str())).collect()
}

/// The tools offered now: those that read data are left out while `datardo.mcp.readData` is off (`mcp.read-data`).
#[must_use]
pub fn tools_offered(settings: &SettingsState) -> Vec<ToolDefinition> {
    offered_tools(&built_tools(), mcp_settings(settings).read_data)
}

/// The instructions of `initialize`: they name only the tools offered with `datardo.mcp.readData` on.
#[must_use]
pub fn server_instructions() -> String {
    let offered: HashSet<String> = offered_tools(&built_tools(), true).into_iter().map(|tool| tool.name).collect();
    text::instructions(|names| {
        names.iter().copied().filter(|name| offered.contains(*name)).collect::<Vec<_>>().join(", ")
    })
}

/// What the tool of a call needs next, given the replies of its rounds so far, or how it ended.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence (what TypeScript threw as any other error).
pub fn tool_step(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    match tool_groups().iter().find(|group| group.tools.iter().any(|tool| tool.name == call.tool)) {
        None => Ok(ToolStep::Fail { message: format!("Unknown tool: {}", call.tool) }),
        Some(group) => (group.step)(context, call),
    }
}

#[cfg(test)]
pub(crate) mod testing;
