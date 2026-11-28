//! Ported from `src/features/playground/results/table.ts`
//! What a value of a result is a document (`playground.results`), as the table of the window takes it. Ported from
//! Mongoster's `src/webview/playground.ts`.

use crate::aggregate::mongosh::format::is_typed_value;
use datardo_shared::json::{Json, JsonObject};

/// The value as a document: an object that is not a value of a BSON type.
#[must_use]
pub fn as_document(value: &Json) -> Option<&JsonObject> {
    value.as_object().filter(|_| !is_typed_value(value))
}

/// Whether a value is a document: an object that is not a value of a BSON type.
#[must_use]
pub fn is_document(value: &Json) -> bool {
    as_document(value).is_some()
}

/// Whether a value is documents: an array in which every element is a document.
#[must_use]
pub fn is_documents(value: &Json) -> bool {
    value.as_array().is_some_and(|items| items.iter().all(is_document))
}
