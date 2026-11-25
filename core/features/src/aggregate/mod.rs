//! The aggregation pipeline editor: its stages, its text, its run, and the completion of its editor.

pub mod add_stage;
pub mod build;
pub mod clear;
pub mod complete;
pub mod copy;
pub mod drop_condition;
pub mod edit_as_text;
pub mod from_text;
pub mod mongosh;
pub mod move_stage;
pub mod remove_stage;
pub mod run;
pub mod show_stage;
pub mod sort_column;
pub mod stage_template;
pub mod text;
pub mod to_text;
pub mod toggle_stage;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
