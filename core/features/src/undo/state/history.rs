//! Ported from `src/features/undo/state/history.ts`
//! The part of the app's state about the undo history, as the cards of this area read it. The state itself, its
//! events and its reducer are in the shared state, one of the parts of `AppState`; they are named again here for the
//! features and their tests.

use datardo_shared::state::AppState;
use datardo_shared::state::undo::{OperationId, UndoEntry};

pub use datardo_shared::state::undo::{PageMessage, UndoEvent, UndoState, initial_undo_state, reduce_undo};

/// The undo history part of the app's state.
#[must_use]
pub fn undo_of(state: &AppState) -> &UndoState {
    &state.undo
}

/// An operation by its id.
#[must_use]
pub fn entry_by_id<'a>(undo: &'a UndoState, id: &OperationId) -> Option<&'a UndoEntry> {
    undo.entries.iter().find(|each| each.id == *id)
}
