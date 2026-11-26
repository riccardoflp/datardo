//! Ported from `src/features/playground/results/value.ts`
//! The value of a run, as the result shows it (`playground.results`), from the value of the script's last expression
//! as the process of the run has it: a cursor, of which it read at most 201 documents, or a value as canonical
//! Extended JSON, or a value that cannot be BSON, as text.

use super::table::is_document;
#[cfg(doc)]
use super::table::is_documents;
use crate::playground::runtime::calls::RESULT_DOCUMENTS;
use datardo_shared::json::Json;
use datardo_shared::state::playgrounds::RunValue;
use serde::{Deserialize, Serialize};

/// The value of the last expression, as the process has it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LastValue {
    /// A cursor, with the documents read of it.
    Cursor {
        /// The documents, 201 at most.
        documents: Vec<Json>,
    },
    /// A value, canonical Extended JSON.
    Value {
        /// The value.
        value: Json,
    },
    /// A value that cannot be BSON, as text.
    Text {
        /// The text.
        text: String,
    },
    /// No value.
    None,
}

/// The value shown: a cursor's first 200 documents and whether it had more; documents; another value; or none.
#[must_use]
pub fn result_value(last: LastValue) -> RunValue {
    match last {
        LastValue::Cursor { mut documents } => {
            let more = documents.len() > RESULT_DOCUMENTS;
            documents.truncate(RESULT_DOCUMENTS);
            RunValue::Documents { documents, more }
        }
        LastValue::Value { value } => match value {
            Json::Array(documents) if is_documents_list(&documents) => RunValue::Documents { documents, more: false },
            value => RunValue::Value { value },
        },
        LastValue::Text { text } => RunValue::Text { text },
        LastValue::None => RunValue::None,
    }
}

/// Whether every element is a document: what [`is_documents`] says of the array.
fn is_documents_list(items: &[Json]) -> bool {
    items.iter().all(is_document)
}
