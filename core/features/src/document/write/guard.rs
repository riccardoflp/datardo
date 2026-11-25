//! Ported from `src/features/document/write/guard.ts`
//! The guard every write of the document area starts with: a write through a read-only connection, or to a view, is
//! refused before anything is asked, with the codes of the card that raises it, written whole at the call (R4.2).

use super::super::text;
use super::super::types::DocumentPlace;
use datardo_shared::feature::{Outcome, refuse};

/// The refusal of a write to `place` when its connection is read-only or it is a view; `None` when it may write.
#[must_use]
pub fn refused_write(place: &DocumentPlace, read_only_code: &str, view_code: &str) -> Option<Outcome> {
    if place.read_only {
        return Some(refuse(read_only_code, text::refusals::read_only(&place.connection_name)));
    }
    place.view.then(|| refuse(view_code, text::refusals::VIEW))
}
