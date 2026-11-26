//! Ported from `src/main/actions/schema.ts`
//!
//! The actions of the schema area: the read of a sample (`schema.sample`, the app action `schema.read-sample`), made in
//! `schema.rs` through the connections' clients with its analysis on a blocking thread; and `query.set-filter`, the
//! app step of `schema.filter-from-value` that puts a filter in the query bar of a tab.

use super::{action, at_once};
use crate::schema::{read_sample, set_filter};
use crate::services::Services;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use std::sync::Arc;

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let sampling = Arc::clone(services);
    let filtering = Arc::clone(services);
    vec![
        (
            "schema.read-sample",
            action(move |args, cancel, _| {
                let services = Arc::clone(&sampling);
                async move { read_sample(&services, &args, &cancel).await }
            }),
        ),
        (
            "query.set-filter",
            at_once(move |args| {
                set_filter(&filtering, args);
                Ok(Json::Null)
            }),
        ),
    ]
}
