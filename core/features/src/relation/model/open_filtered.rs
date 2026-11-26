//! Ported from `src/features/relation/model/open-filtered.ts`
//! The plan that opens a collection of the database filtered on the documents a reference names: one app step, `open
//! shop.users with the filter { _id: ObjectId("…") }`, with an empty sort and projection; then the window runs
//! the query (`query.run`). Nothing is written, so it works on a read-only connection, where the tab opens read-only.

use super::args::DatabasePlace;
use crate::nav::types::{app_plan, app_step};
use crate::relation::text;
use crate::relation::types::ReferenceTarget;
use datardo_shared::feature::{NO_DANGER, Outcome, Plan, Undo, run};
use serde_json::json;

/// The app action that opens the collection tab (or makes it active) on its Documents section with a filter.
pub const OPEN_FILTERED_ACTION: &str = "query.open-filtered";

/// The plan that opens the collection of `target` with its filter, under `title`.
#[must_use]
pub fn open_filtered_plan(place: &DatabasePlace, target: &ReferenceTarget, title: &str) -> Outcome {
    let step = app_step(
        &text::open::step(&place.database, &target.collection, &target.filter_text),
        OPEN_FILTERED_ACTION,
        json!({
            "connection": place.connection.as_str(),
            "database": place.database,
            "collection": target.collection,
            "filter": target.filter_text,
            "filterJson": target.filter,
            "sort": "",
            "projection": "",
        }),
    );
    run(Plan {
        danger: NO_DANGER,
        undo: Undo::Cannot { cannot: text::open::NOTHING_WRITTEN.to_owned() },
        ..app_plan(title, vec![step], Vec::new())
    })
}
