//! The model of the structure comparison: how values compare, what the server reports reduced to what is compared,
//! the commands of the steps, their order, the plan of `structure.apply` and the page.

pub mod apply_plan;
pub mod arguments;
pub mod commands;
pub mod index_change;
pub mod memory;
pub mod normalize;
pub mod order;
pub mod page;
pub mod replies;
pub mod values;
