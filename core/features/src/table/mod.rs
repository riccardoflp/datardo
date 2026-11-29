//! Ported from `src/features/table/index.ts`
//! The table area: how a collection's documents are shown, paged, formatted and copied (`src/features/table`). The
//! Operations and the Reads of the area, as the runner starts them, are [`features`]; its Derivations and Views are
//! not listed: the window calls them.

pub mod add_format_rule;
pub mod arrange_columns;
pub mod collapse;
pub mod color_by_field;
pub mod commands;
pub mod copy;
pub mod copy_as;
pub mod copy_path;
pub mod copy_text;
pub mod copy_value;
pub mod detect_columns;
pub mod edit_field_rule;
pub mod edit_format_rule;
pub mod expand;
pub mod export_formatting;
pub mod format_copy;
pub mod format_field;
pub mod format_scopes;
pub mod format_table;
pub mod formatting_file;
pub mod import_formatting;
pub mod layout;
pub mod match_;
pub mod matching;
pub mod move_format_rule;
pub mod page_window;
pub mod parts;
pub mod refresh;
pub mod rows;
pub mod text;
pub mod toggle_formatting;
pub mod types;

#[cfg(test)]
pub(crate) mod format_transfer;
#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(expand::EXPAND),
        RunnableFeature::Operation(collapse::COLLAPSE),
        RunnableFeature::Operation(arrange_columns::ARRANGE_COLUMNS),
        RunnableFeature::Operation(copy_as::COPY_AS),
        RunnableFeature::Operation(copy_value::COPY_VALUE),
        RunnableFeature::Operation(copy_path::COPY_PATH),
        RunnableFeature::Continuing(refresh::READ),
        RunnableFeature::Operation(add_format_rule::ADD_FORMAT_RULE),
        RunnableFeature::Operation(edit_format_rule::EDIT_FORMAT_RULE),
        RunnableFeature::Operation(toggle_formatting::TOGGLE_FORMATTING),
        RunnableFeature::Operation(color_by_field::COLOR_BY_FIELD),
        RunnableFeature::Operation(edit_field_rule::EDIT_FIELD_RULE),
        RunnableFeature::Operation(move_format_rule::MOVE_FORMAT_RULE),
        RunnableFeature::Operation(export_formatting::EXPORT_FORMATTING),
        RunnableFeature::Read(export_formatting::FILE_READ),
        RunnableFeature::Operation(import_formatting::IMPORT_FORMATTING),
        RunnableFeature::Read(import_formatting::FILE_READ),
    ]
}
