//! The part of the app's state that the MCP server shares with the window (mcp.md): whether it runs, on which port,
//! and why it does not, for the top bar (`mcp.status`), the setup (`mcp.setup`) and the port (`mcp.change-port`).
//! Never the access token: it stays in the secret storage of the main process. Ported from
//! `src/shared/state/mcp.ts`.

use serde::{Deserialize, Serialize};

/// The state of the server.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum McpServerState {
    /// It is off.
    Off,
    /// It is starting.
    Starting {
        /// Its port.
        port: u16,
    },
    /// It listens.
    Running {
        /// Its port.
        port: u16,
    },
    /// It could not listen.
    NotRunning {
        /// Its port.
        port: u16,
        /// Why it could not listen: `Port 37018 is used by another program.`, or the system's message.
        why: String,
        /// Whether another program uses the port.
        taken: bool,
        /// The first port from the next one, up to 50 further, that nothing listens on, when the port is taken.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        free_port: Option<u16>,
    },
}

/// This part of the state.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpState {
    /// The state of the server.
    pub server: McpServerState,
    /// The ports whose warning was shown, once each until Datardo quits (`mcp.server`).
    pub warned_ports: Vec<u16>,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum McpEvent {
    /// The server's state changed.
    Server {
        /// Its state.
        server: McpServerState,
    },
    /// The warning of a port was shown.
    Warned {
        /// The port.
        port: u16,
    },
}

/// The server off, no warning shown.
#[must_use]
pub fn initial_mcp_state() -> McpState {
    McpState { server: McpServerState::Off, warned_ports: Vec::new() }
}

impl Default for McpState {
    fn default() -> Self {
        initial_mcp_state()
    }
}

/// The reducer of this part.
#[must_use]
pub fn reduce_mcp(state: McpState, event: &McpEvent) -> McpState {
    match event {
        McpEvent::Server { server } => McpState { server: server.clone(), ..state },
        McpEvent::Warned { port } => {
            if state.warned_ports.contains(port) {
                state
            } else {
                let mut warned_ports = state.warned_ports;
                warned_ports.push(*port);
                McpState { warned_ports, ..state }
            }
        }
    }
}
