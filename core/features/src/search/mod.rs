//! Ported from `src/features/search/index.ts`
//! The search area: the Search documents page (`src/features/search`). [`features`] lists the Operations and the Reads
//! of the search area, as the runner starts them. Derivations and the view are not listed; the page's `plan` is, as
//! the command `search.show` starts it.

pub mod collections;
pub mod commands;
pub mod copy_id;
pub mod match_;
pub mod model;
pub mod open_in_collection;
pub mod scan;
pub mod show;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::FEATURE),
        RunnableFeature::Read(collections::COLLECTIONS),
        RunnableFeature::Read(scan::SCAN),
        RunnableFeature::Operation(open_in_collection::OPEN_IN_COLLECTION),
        RunnableFeature::Operation(copy_id::COPY_ID),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_operations_and_the_reads_of_the_area_as_the_runner_starts_them() {
        let ids: Vec<&str> = features().iter().map(RunnableFeature::id).collect();
        assert_eq!(
            ids,
            ["search.show", "search.collections", "search.scan", "search.open-in-collection", "search.copy-id"]
        );
    }
}
