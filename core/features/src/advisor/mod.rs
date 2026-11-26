//! Ported from `src/features/advisor/index.ts`
//! The Index advisor: the indexes to create, the redundant and the unused ones, from the indexes and the slow
//! operations of a deployment.

pub mod analyze;
pub mod commands;
pub mod indexes_to_create;
pub mod parts;
pub mod prefix;
pub mod read_indexes;
pub mod read_slow_operations;
pub mod redundant_indexes;
pub mod show;
pub mod text;
pub mod turn_on_profiler;
pub mod types;
pub mod unused_indexes;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::RunnableFeature;

/// The Operations and the Reads of the Index advisor, as the runner starts them. The derivations and the view are not
/// listed; `advisor.show` is, for the tree and Go to, which open the page.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::FEATURE),
        RunnableFeature::Read(read_indexes::READ_INDEXES),
        RunnableFeature::Read(read_slow_operations::READ_SLOW_OPERATIONS),
        RunnableFeature::Operation(turn_on_profiler::TURN_ON_PROFILER),
    ]
}
