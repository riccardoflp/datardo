//! Ported from `src/features/gridfs/show.ts`
//! Feature: gridfs.show
//!
//! The page of a bucket, in a tab of its own, one per bucket: the toolbar (the filter, the summary of the files that
//! match, **Upload…**, **Refresh**), the table of a page of 100 files sorted by the server, and the pager. The window
//! draws it (`src/features/gridfs/show.ts`); the page reads `gridfs.list` when it opens, 300 ms after the filter was
//! last typed in, when the sort or the page changes, on **Refresh** and after every change, and drops a reply older
//! than its last request. `plan` is what the tree, **Open** of an upload's notification and Go to start: the tab of the
//! bucket. Ported from Mongoster's `GridFSPanel` and its view.

use super::text;
use super::types::bucket_place;
use crate::nav::types::app_plan;
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::state::tabs::TabShows;

/// Feature: gridfs.show — the tab of the bucket: made active when it is open, opened otherwise.
///
/// # Errors
/// When the feature is started on no bucket.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = bucket_place(context, answers)?;
    let is_mongodb = context
        .state
        .connections
        .saved
        .iter()
        .any(|each| each.saved.id == place.at.connection && each.saved.engine == EngineName::Mongodb);
    if !is_mongodb {
        return Ok(run(app_plan(text::page::OPEN_PLAN, Vec::new(), Vec::new())));
    }
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: TabShows::Page {
                connection: place.at.connection,
                title: place.at.bucket.clone(),
                page: "gridfs".to_owned(),
                database: Some(place.at.database),
                of: Some(vec![place.at.bucket]),
            },
            background: false,
            section: None,
            memory: None,
            draft: None,
        },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{assert_match, context, on_fs, plan_of};
    use serde_json::json;

    mod gridfs_show {
        use super::*;

        #[test]
        fn opens_the_tab_of_the_bucket() {
            let plan = plan_of(plan(&context("gridfs.show"), &on_fs(json!({}), json!({}))));
            assert_match(
                &plan["steps"][0],
                &json!({
                    "action": "tab.open",
                    "args": {
                        "shows": { "kind": "page", "connection": "c-local", "page": "gridfs", "title": "fs", "database": "shop", "of": ["fs"] },
                    },
                }),
            );
        }
    }
}
