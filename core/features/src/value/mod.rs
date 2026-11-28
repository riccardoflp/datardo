//! Ported from `src/features/value/index.ts`
//! The Operations and the Reads of the value area, as the runner starts them. Derivations and views are not listed,
//! except `value.stream-groups`, a View whose section has reads of its own.

pub mod add_entry;
pub mod add_field;
pub mod add_member;
pub mod add_scored_member;
pub mod change_score;
pub mod check;
pub mod commands;
pub mod copy;
pub mod count;
pub mod delete_entries;
pub mod edit_element;
pub mod edit_field;
pub mod format;
pub mod item_editor;
pub mod pages;
pub mod push_element;
pub mod quote;
pub mod read_hash;
pub mod read_list;
pub mod read_set;
pub mod read_sorted_set;
pub mod read_stream;
pub mod read_string;
pub mod refresh;
pub mod remove_elements;
pub mod remove_fields;
pub mod remove_members;
pub mod remove_scored_members;
pub mod rename_field;
pub mod save_string;
pub mod stream_groups;
pub mod text;
pub mod trim_list;
pub mod trim_stream;
pub mod typed_bytes;
pub mod types;

use datardo_shared::feature::{ContinuingRead, OperationFeature, ReadFeature, RunnableFeature};

/// An Operation of this area, given the arguments it was started with as answers (`with_args`).
macro_rules! operation {
    ($id:literal, $plan:path) => {{
        fn planned(
            context: &datardo_shared::feature::Context,
            answers: &datardo_shared::feature::Answers,
        ) -> datardo_shared::feature::Decided<datardo_shared::feature::Outcome> {
            $plan(context, &types::with_args(answers))
        }
        RunnableFeature::Operation(OperationFeature { id: $id, plan: planned })
    }};
}

fn read(feature: ReadFeature) -> RunnableFeature {
    RunnableFeature::Read(feature)
}

fn continuing(feature: ContinuingRead) -> RunnableFeature {
    RunnableFeature::Continuing(feature)
}

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        read(check::CHECK),
        read(count::COUNT),
        continuing(read_string::READ_STRING),
        continuing(read_hash::READ_HASH),
        continuing(read_list::READ_LIST),
        continuing(read_set::READ_SET),
        continuing(read_sorted_set::READ_SORTED_SET),
        continuing(read_stream::READ_STREAM),
        continuing(stream_groups::STREAM_GROUPS),
        operation!("value.refresh", refresh::plan),
        operation!("value.copy", copy::plan),
        operation!("value.save-string", save_string::plan),
        operation!("value.add-field", add_field::plan),
        operation!("value.edit-field", edit_field::plan),
        operation!("value.rename-field", rename_field::plan),
        operation!("value.remove-fields", remove_fields::plan),
        operation!("value.push-element", push_element::plan),
        operation!("value.edit-element", edit_element::plan),
        operation!("value.remove-elements", remove_elements::plan),
        operation!("value.trim-list", trim_list::plan),
        operation!("value.add-member", add_member::plan),
        operation!("value.remove-members", remove_members::plan),
        operation!("value.add-scored-member", add_scored_member::plan),
        operation!("value.change-score", change_score::plan),
        operation!("value.remove-scored-members", remove_scored_members::plan),
        operation!("value.add-entry", add_entry::plan),
        operation!("value.delete-entries", delete_entries::plan),
        operation!("value.trim-stream", trim_stream::plan),
    ]
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) mod testing;
