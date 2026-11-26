//! Ported from `src/main/actions/undo.ts`
//!
//! The actions of the undo history (`undo.*`, `connection.set-keeps-undo`), given the core's pieces: the clients of
//! the connections, `undo/index.json`, and `connection.connect` for an undo on a connection that is not connected.
//! What each does is in `crate::undo_actions`.

use crate::services::Services;
use datardo_runner::ports::AppAction;
use std::sync::Arc;

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    crate::undo_actions::undo_actions(services)
}
