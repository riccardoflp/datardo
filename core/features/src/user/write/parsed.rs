//! Ported from `src/features/user/write/parsed.ts`
//! The text of a dialog read as mongosh syntax (`query.parse`): the custom data of a user, the privileges of a role.
//! It is read, never evaluated (R9.1); `ObjectId()` without an argument is the id of the current time.

use crate::aggregate::mongosh::format::is_typed_value;
use crate::query::parse::{Parsed, id_of_time, parsed_value};
use crate::user::types::is_record;
use datardo_shared::json::Json;

/// The value of a text, read at `now`.
///
/// # Errors
/// The text cannot be read: where, and why.
pub fn value_of_text(source: &str, now: f64) -> Parsed {
    parsed_value(source, now, &|| id_of_time(now))
}

/// Whether a value is a document: an object that is not the wrapper of a BSON type.
#[must_use]
pub fn is_document(value: &Json) -> bool {
    is_record(value) && !is_typed_value(value)
}
