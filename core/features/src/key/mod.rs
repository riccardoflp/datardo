//! Ported from `src/features/key/index.ts`
//! The keys area: the keys of a Redis database (`src/features/key`).

pub mod commands;
pub mod copy;
pub mod copy_name;
pub mod delete;
pub mod delete_by_pattern;
pub mod delete_selected;
pub mod details;
pub mod export;
pub mod export_text;
pub mod format_expiry;
pub mod import;
pub mod import_parse;
pub mod inspect;
pub mod new;
pub mod open;
pub mod parse_duration;
pub mod pattern;
pub mod persist;
pub mod refresh;
pub mod rename;
pub mod scan;
pub mod select;
pub mod set_expiry;
pub mod show;
pub mod sort;
pub mod switch_database;
pub mod text;
pub mod types;

use datardo_shared::feature::{OperationFeature, ReadFeature, RunnableFeature};

/// The Operations and the Reads of the keys area, as the runner starts them. Derivations and views are not listed; the
/// reads an Operation or a View needs of its own are registered as `<card>:<what>` (`key.open:read`).
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    let operation = |id: &'static str, plan| RunnableFeature::Operation(OperationFeature { id, plan });
    vec![
        RunnableFeature::Operation(show::OPEN),
        RunnableFeature::Operation(open::OPEN),
        operation("key.rename", rename::plan),
        operation("key.persist", persist::plan),
        operation("key.delete", delete::plan),
        operation("key.refresh", refresh::plan),
        operation("key.delete-by-pattern", delete_by_pattern::plan),
        operation("key.new", new::plan),
        RunnableFeature::Operation(copy::COPY),
        operation("key.set-expiry", set_expiry::plan),
        operation("key.delete-selected", delete_selected::plan),
        operation("key.copy-name", copy_name::plan),
        operation("key.export", export::plan),
        operation("key.import", import::plan),
        RunnableFeature::Operation(switch_database::SWITCH_DATABASE),
        RunnableFeature::Read(scan::SCAN),
        RunnableFeature::Read(scan::TYPES),
        RunnableFeature::Read(ReadFeature {
            id: "key.details",
            request: details::request,
            parse: details::parse,
            after: None,
        }),
        RunnableFeature::Read(open::READ),
        RunnableFeature::Read(rename::READ),
        RunnableFeature::Read(new::READ),
        RunnableFeature::Read(copy::READ),
        RunnableFeature::Read(inspect::READ),
        RunnableFeature::Read(delete_by_pattern::READ),
        RunnableFeature::Read(export::FILE_READ),
        RunnableFeature::Read(export::SCAN_READ),
        RunnableFeature::Read(import::FILE_READ),
        RunnableFeature::Read(import::EXISTS_READ),
    ]
}

#[cfg(test)]
pub(crate) mod testing;
