//! The schema area: what a sample of documents is made of (`schema.analyze`), the ranges of its numbers and dates
//! (`schema.histogram`), and the shares the Schema section writes (`schema.share`).

pub mod analysis;
pub mod analyze;
pub mod histogram;
pub mod js;
pub mod share;
pub mod text;
pub mod types;
