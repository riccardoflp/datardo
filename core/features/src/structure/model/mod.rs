//! The model of the structure comparison: how values compare, what the server reports reduced to what is compared,
//! the commands of the steps, their order and the plan of `structure.apply`.

pub mod apply_plan;
pub mod arguments;
pub mod commands;
pub mod index_change;
pub mod memory;
pub mod normalize;
pub mod order;
pub mod replies;
pub mod values;
