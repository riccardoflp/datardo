//! Ported from `src/main/actions/monitor.ts`
//!
//! The actions of the Monitor page the runner carries out for its app steps: `monitor.open-query`, the step of
//! `monitor.open-slow-query` (which **Open** and **Explain** of the Index advisor start too), which opens the
//! collection tab of a slow operation, or makes it active, with its query in the query bar or its stages in the
//! pipeline editor, on the Documents section or on the Explain section. It waits for `openedQueryText` of
//! `src/features/monitor/open-slow-query.ts`, which is not ported yet.

use super::not_yet_ported;
use crate::services::Services;
use datardo_runner::ports::AppAction;
use std::sync::Arc;

/// The actions of the Monitor page.
pub fn actions(_services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    vec![("monitor.open-query", not_yet_ported("monitor.open-query"))]
}
