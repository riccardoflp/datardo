//! Ported from `src/features/aggregate/index.ts`
//! The aggregation pipeline editor: its stages, its text, its run, and the completion of its editor. The Operations
//! and the Reads of the area are listed in [`features`], as the runner starts them; Derivations and views are not.

pub mod add_stage;
pub mod build;
pub mod clear;
pub mod commands;
pub mod complete;
pub mod copy;
pub mod drop_condition;
pub mod edit_as_text;
pub mod from_text;
pub mod mongosh;
pub mod move_stage;
pub mod remove_stage;
pub mod run;
pub mod save_as_view;
pub mod show_stage;
pub mod sort_column;
pub mod stage_template;
pub mod text;
pub mod to_text;
pub mod toggle_stage;
pub mod types;
pub mod write_output;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(add_stage::ADD_STAGE),
        RunnableFeature::Operation(remove_stage::REMOVE_STAGE),
        RunnableFeature::Operation(move_stage::MOVE_STAGE),
        RunnableFeature::Operation(toggle_stage::TOGGLE_STAGE),
        RunnableFeature::Operation(clear::CLEAR),
        RunnableFeature::Operation(show_stage::SHOW_STAGE),
        RunnableFeature::Operation(edit_as_text::EDIT_AS_TEXT),
        RunnableFeature::Operation(copy::COPY),
        RunnableFeature::Read(run::RUN),
        RunnableFeature::Operation(write_output::WRITE_OUTPUT),
        RunnableFeature::Operation(drop_condition::DROP_CONDITION),
        RunnableFeature::Operation(sort_column::SORT_COLUMN),
        RunnableFeature::Operation(save_as_view::SAVE_AS_VIEW),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_thirteen_features_of_the_area_by_their_identifiers() {
        let ids: Vec<&str> = features().iter().map(RunnableFeature::id).collect();
        assert_eq!(
            ids,
            [
                "aggregate.add-stage",
                "aggregate.remove-stage",
                "aggregate.move-stage",
                "aggregate.toggle-stage",
                "aggregate.clear",
                "aggregate.show-stage",
                "aggregate.edit-as-text",
                "aggregate.copy",
                "aggregate.run",
                "aggregate.write-output",
                "aggregate.drop-condition",
                "aggregate.sort-column",
                "aggregate.save-as-view",
            ]
        );
    }
}
