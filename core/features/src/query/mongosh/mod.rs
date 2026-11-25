//! Reading and writing mongosh syntax: the scanner of its pieces, the reader of its values, the helpers that make typed
//! values, the values as canonical Extended JSON, and the object of a field of the bar.

pub mod ejson;
pub mod helpers;
pub mod object_text;
pub mod reader;
pub mod scanner;
