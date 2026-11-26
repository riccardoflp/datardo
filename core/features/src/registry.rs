//! Ported from `src/features/registry.ts`
//! Every feature the runner can start, by its identifier: the Operations and the Reads of every area. Each area lists
//! its own in its `features()`; a new area adds one line to [`areas`].

use datardo_shared::feature::RunnableFeature;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The features of every area, as each area lists them.
fn areas() -> Vec<Vec<RunnableFeature>> {
    vec![
        crate::advisor::features(),
        crate::aggregate::features(),
        crate::backup::features(),
        crate::chart::features(),
        crate::codegen::features(),
        crate::compare::features(),
        crate::connection::features(),
        crate::console::features(),
        crate::document::features(),
        crate::explain::features(),
        crate::field::features(),
        crate::gridfs::features(),
        crate::history::features(),
        crate::home::features(),
        crate::index::features(),
        crate::key::features(),
        crate::manage::features(),
        crate::mcp::features(),
        crate::monitor::features(),
        crate::nav::features(),
        crate::oplog::features(),
        crate::palette::features(),
        crate::playground::features(),
        crate::pubsub::features(),
        crate::query::features(),
        crate::relation::features(),
        crate::runner::features(),
        crate::saved_query::features(),
        crate::schema::features(),
        crate::search::features(),
        crate::server::features(),
        crate::settings::features(),
        crate::structure::features(),
        crate::table::features(),
        crate::tab::features(),
        crate::task::features(),
        crate::transfer::features(),
        crate::tree::features(),
        crate::undo::features(),
        crate::user::features(),
        crate::value::features(),
        crate::watch::features(),
        crate::window::features(),
    ]
}

/// Every runnable feature, by its identifier.
#[must_use]
pub fn features() -> &'static HashMap<&'static str, RunnableFeature> {
    static FEATURES: OnceLock<HashMap<&'static str, RunnableFeature>> = OnceLock::new();
    FEATURES.get_or_init(|| areas().into_iter().flatten().map(|feature| (feature.id(), feature)).collect())
}

/// The feature with this identifier.
#[must_use]
pub fn feature(id: &str) -> Option<RunnableFeature> {
    features().get(id).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_features_share_an_identifier() {
        let all: Vec<_> = areas().into_iter().flatten().collect();
        assert_eq!(all.len(), features().len());
    }
}
