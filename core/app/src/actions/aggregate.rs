//! Ported from `src/main/actions/aggregate.ts`
//!
//! The actions of the aggregate area the runner carries out for app steps: setting the pipeline of a collection tab
//! (`aggregate.add-stage`, `aggregate.remove-stage`, `aggregate.move-stage` and the other Operations of the editor),
//! which the tab keeps in its memory for `tab.restore`.

use super::at_once;
use crate::aggregate::set_pipeline;
use crate::services::Services;
use datardo_runner::ports::AppAction;
use std::sync::Arc;

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let setting = Arc::clone(services);
    vec![("aggregate.set-pipeline", at_once(move |args| set_pipeline(&setting, args)))]
}
