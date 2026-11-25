//! The completion of a stage of the pipeline editor: the text read up to the cursor, the context of the cursor, the
//! words of the pipeline, the fields of the documents, and the suggestions ranked against what was typed.

pub mod contexts;
pub mod fields;
pub mod items;
pub mod scan;
pub mod vocabulary;
