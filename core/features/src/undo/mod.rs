//! The undo history (`src/features/undo`).
//!
//! What the runner calls around a plan that keeps something (`runner.run`, step 3): [`plans::record_args`] turns the
//! plan into the arguments of `undo.record` ([`record::RECORD`]), whose reads are [`reads::keep::KEEP`]; the
//! confirmation's line on undo is [`note::undo_note`]; the notification's **Undo** is [`notification::view`].

pub mod changed_since;
pub mod clear;
pub mod commands;
pub mod files;
pub mod forget_connection;
pub mod kept;
pub mod limits;
pub mod note;
pub mod notification;
pub mod per_connection;
pub mod plans;
pub mod prune_order;
pub mod reads;
pub mod record;
pub mod state;
pub mod text;
pub mod types;
pub mod writes_of;

#[cfg(test)]
pub(crate) mod testing;
