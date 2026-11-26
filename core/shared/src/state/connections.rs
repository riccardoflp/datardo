//! The part of the app's state about connections: the saved ones, without secrets, and what each is doing now (its
//! state, its server, its latency). The cards of the connection area (M6) say what it holds. No secret is ever here:
//! the state is sent to the window (R14.3). Ported from `src/shared/state/connections.ts`.

use super::record::Record;
use crate::connection::{ConnectionStateName, ConnectionView, ServerInfo};
use crate::ids::ConnectionId;
use crate::js::serialize_opt_js_number;
use crate::json::serialize_js_number;
use serde::{Deserialize, Serialize};

/// What a connection is doing now.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveConnection {
    /// Its state.
    pub state: ConnectionStateName,
    /// Why it failed, or why it is reconnecting: the error without secrets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What the server is, once connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerInfo>,
    /// The round trip of the last ping, for the current connection only (`nav.ping`).
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<f64>,
}

/// The saved connections and what each is doing.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionsState {
    /// Whether the connections were read from the data folder.
    pub loaded: bool,
    /// In the order they were saved.
    pub saved: Vec<ConnectionView>,
    /// By connection; a connection that is not here is not connected.
    pub live: Record<LiveConnection>,
    /// Whether the secrets are written in the secret storage; false when the system has no keychain (D26).
    pub keychain: bool,
    /// Changes to the saved connections are not saved: the file is of a newer version (data.md, "Versions").
    pub read_only_file: bool,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum ConnectionsEvent {
    /// The saved connections were read.
    Loaded {
        /// The saved connections.
        saved: Vec<ConnectionView>,
        /// Whether there is a keychain.
        keychain: bool,
        /// Whether the file is of a newer version.
        read_only_file: bool,
    },
    /// A connection was saved.
    Saved {
        /// The connection.
        connection: Box<ConnectionView>,
    },
    /// A connection was removed.
    Removed {
        /// The connection.
        connection: ConnectionId,
    },
    /// The state of a connection changed.
    State {
        /// The connection.
        connection: ConnectionId,
        /// Its state.
        state: ConnectionStateName,
        /// Why it failed or is reconnecting.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// What the server is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server: Option<Box<ServerInfo>>,
    },
    /// The latency of a connection was read.
    Latency {
        /// The connection.
        connection: ConnectionId,
        /// The round trip, in milliseconds.
        #[serde(serialize_with = "serialize_js_number")]
        ms: f64,
    },
}

/// Nothing read yet.
#[must_use]
pub fn initial_connections_state() -> ConnectionsState {
    ConnectionsState { loaded: false, saved: Vec::new(), live: Record::new(), keychain: true, read_only_file: false }
}

impl Default for ConnectionsState {
    fn default() -> Self {
        initial_connections_state()
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_connections(state: ConnectionsState, event: &ConnectionsEvent) -> ConnectionsState {
    match event {
        ConnectionsEvent::Loaded { saved, keychain, read_only_file } => ConnectionsState {
            loaded: true,
            saved: saved.clone(),
            keychain: *keychain,
            read_only_file: *read_only_file,
            ..state
        },
        ConnectionsEvent::Saved { connection } => {
            ConnectionsState { saved: with_saved(state.saved, connection), ..state }
        }
        ConnectionsEvent::Removed { connection } => ConnectionsState {
            saved: state.saved.into_iter().filter(|each| &each.saved.id != connection).collect(),
            live: state.live.without(connection.as_str()),
            ..state
        },
        ConnectionsEvent::State { connection, state: name, reason, server } => {
            let live = live_after(state.live.get(connection.as_str()), *name, reason.as_ref(), server.as_deref());
            ConnectionsState { live: state.live.with(connection.as_str(), live), ..state }
        }
        ConnectionsEvent::Latency { connection, ms } => match state.live.get(connection.as_str()) {
            Some(live) if live.state == ConnectionStateName::Connected => {
                let live = LiveConnection { latency_ms: Some(*ms), ..live.clone() };
                ConnectionsState { live: state.live.with(connection.as_str(), live), ..state }
            }
            _ => state,
        },
    }
}

fn with_saved(saved: Vec<ConnectionView>, connection: &ConnectionView) -> Vec<ConnectionView> {
    let id = &connection.saved.id;
    if saved.iter().any(|each| &each.saved.id == id) {
        saved.into_iter().map(|each| if &each.saved.id == id { connection.clone() } else { each }).collect()
    } else {
        let mut saved = saved;
        saved.push(connection.clone());
        saved
    }
}

fn live_after(
    before: Option<&LiveConnection>,
    state: ConnectionStateName,
    reason: Option<&String>,
    server: Option<&ServerInfo>,
) -> LiveConnection {
    let keeps_server = matches!(state, ConnectionStateName::Connected | ConnectionStateName::Reconnecting);
    let server =
        server.cloned().or_else(|| if keeps_server { before.and_then(|live| live.server.clone()) } else { None });
    LiveConnection { state, reason: reason.cloned(), server, latency_ms: None }
}

/// A saved connection by its id.
#[must_use]
pub fn saved_connection<'a>(state: &'a ConnectionsState, connection: &ConnectionId) -> Option<&'a ConnectionView> {
    state.saved.iter().find(|each| &each.saved.id == connection)
}

/// The state of a connection: **not connected** when nothing is known of it.
#[must_use]
pub fn connection_state(state: &ConnectionsState, connection: &ConnectionId) -> ConnectionStateName {
    state.live.get(connection.as_str()).map_or(ConnectionStateName::NotConnected, |live| live.state)
}
