//! Ported from `src/main/watch.ts`
//!
//! The Watch changes pages in the core (watch.md).

use crate::services::Services;
use std::sync::Arc;

/// Follows the tabs and the plans for the run.
pub fn start(_services: &Arc<Services>) {}

/// Closes every stream: when Datardo quits.
pub async fn close_all(_services: &Services) {}
