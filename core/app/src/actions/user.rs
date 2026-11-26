//! Ported from `src/main/actions/user.ts`
//!
//! The action of the user area the runner carries out for **Save in the connection** of `user.change-password` (D49):
//! the new password of the user a connection signs in as goes into that connection's secrets, in the secret storage
//! only (R14.1), so that the next connect signs in with it. It waits for the feature `user.change-password`
//! (`connectionStringWithPassword`), which is not ported yet: until then it fails with *Not yet ported*.

use super::not_yet_ported;
use crate::services::Services;
use datardo_runner::ports::AppAction;
use std::sync::Arc;

/// The actions of this area, by name.
pub fn actions(_services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    vec![("connection.save-password", not_yet_ported("connection.save-password"))]
}
