//! Ported from `src/features/mcp/tool/server-state.ts`
//! The state of the MCP server as the area's operations and views read it: the part `mcp` of the app's state
//! (`datardo_shared::state::mcp`), and the settings that turn the server on and give its port.

use crate::mcp::read_data::mcp_settings;
use crate::mcp::types::server_url;
use datardo_shared::state::AppState;
use datardo_shared::state::mcp::{McpServerState, McpState};

/// The part `mcp` of the app's state. (In TypeScript a state made before the part existed, a test's, is taken as the
/// server off; in Rust the part is always there.)
#[must_use]
pub fn mcp_state_of(state: &AppState) -> &McpState {
    &state.mcp
}

/// The server's state, `off` whenever `datardo.mcp.enabled` is off.
#[must_use]
pub fn server_state_of(state: &AppState) -> McpServerState {
    if mcp_settings(&state.settings).enabled { mcp_state_of(state).server.clone() } else { McpServerState::Off }
}

/// The address of the server on the port of the settings.
#[must_use]
pub fn url_of(state: &AppState) -> String {
    server_url(mcp_settings(&state.settings).port)
}
