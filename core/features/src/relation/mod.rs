//! Ported from `src/features/relation/index.ts`
//! The relation area: the references between collections, found from samples, and the Relationship diagram. The
//! modules are ported from `src/features/relation` as the rounds of the port reach them (rust-port.md).

pub mod candidates;
pub mod commands;
pub mod detect;
pub mod diagram;
pub mod export_mermaid;
pub mod export_svg;
pub mod fields;
pub mod kept;
pub mod layout;
pub mod model;
pub mod name_match;
pub mod open_referenced;
pub mod open_referencing;
pub mod read;
pub mod referrers;
pub mod svg;
pub mod targets;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start. Derivations and views are not listed.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Read(read::FEATURE),
        RunnableFeature::Operation(diagram::FEATURE),
        RunnableFeature::Operation(export_mermaid::FEATURE),
        RunnableFeature::Operation(export_svg::FEATURE),
        RunnableFeature::Read(export_svg::FILE_READ),
        RunnableFeature::Operation(open_referenced::FEATURE),
        RunnableFeature::Operation(open_referencing::FEATURE),
    ]
}
