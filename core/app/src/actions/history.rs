//! Ported from `src/main/actions/history.ts`
//!
//! The actions of the document history area: the read of the page (`history.read-writes`), made in
//! `history_reads.rs` through the connections' clients.

use super::action;
use crate::history_reads::read_history;
use crate::services::Services;
use datardo_features::history::read_writes::READ_HISTORY_ACTION;
use datardo_runner::ports::AppAction;
use std::sync::Arc;

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let reading = Arc::clone(services);
    debug_assert_eq!(READ_HISTORY_ACTION, "history.read");
    vec![(
        "history.read",
        action(move |args, cancel, _| {
            let services = Arc::clone(&reading);
            async move { read_history(&services, &args, &cancel).await }
        }),
    )]
}
