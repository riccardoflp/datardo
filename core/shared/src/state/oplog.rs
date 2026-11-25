//! The part of the app's state about publishing for redis-oplog (oplog.md): for each MongoDB connection, the last
//! error publishing its writes (which the tool `redis_oplog_status` reports) and when the warning of
//! `oplog.publish-error` was last shown. Ported from `src/shared/state/oplog.ts`.

use super::js::JsNumber;
use super::record::Record;
use crate::ids::ConnectionId;
use crate::json::serialize_js_number;
use serde::{Deserialize, Serialize};

/// The last error publishing the writes of a connection.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PublishFailure {
    /// When it failed, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// The error.
    pub message: String,
}

/// The part of the app's state about publishing: by MongoDB connection, its last error and its last warning.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OplogState {
    /// The last error of each connection.
    pub last_errors: Record<PublishFailure>,
    /// When the warning of `oplog.publish-error` was last shown.
    pub warned_at: Record<JsNumber>,
}

/// Nothing failed yet.
#[must_use]
pub fn initial_oplog_state() -> OplogState {
    OplogState::default()
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum OplogStateEvent {
    /// Publishing the writes of a connection failed.
    Failed {
        /// The connection.
        connection: ConnectionId,
        /// The failure.
        failure: PublishFailure,
        /// Whether the warning was shown for this failure.
        warned: bool,
    },
    /// The connection was removed.
    Forgotten {
        /// The connection.
        connection: ConnectionId,
    },
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_oplog(state: OplogState, event: &OplogStateEvent) -> OplogState {
    match event {
        OplogStateEvent::Failed { connection, failure, warned } => OplogState {
            last_errors: state.last_errors.with(connection.as_str(), failure.clone()),
            warned_at: if *warned {
                state.warned_at.with(connection.as_str(), JsNumber(failure.time))
            } else {
                state.warned_at
            },
        },
        OplogStateEvent::Forgotten { connection } => OplogState {
            last_errors: state.last_errors.without(connection.as_str()),
            warned_at: state.warned_at.without(connection.as_str()),
        },
    }
}
