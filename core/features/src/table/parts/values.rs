//! Ported from `src/features/table/parts/values.ts`
//! The values of a document the table reads (`table.rows`, `table.format-table`): the value at a path, and how many
//! elements of an expanded array are shown.

use crate::query::mongosh::ejson::subdocument;
use datardo_shared::json::Json;

/// How many elements of an array are shown as sub-rows for each document.
pub const MOST_ELEMENTS: usize = 20;

/// The value at a path from an object, or `None` when a segment is absent or a parent is not a sub-document.
#[must_use]
pub fn value_at<'a>(object: &'a Json, path: &[String]) -> Option<&'a Json> {
    let mut current = object;
    for segment in path {
        current = subdocument(Some(current))?.get(segment)?;
    }
    Some(current)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_value_at_a_path_and_nothing_through_a_value_that_is_not_a_sub_document() {
        let document = json!({ "address": { "city": "Roma" }, "_id": { "$oid": "65f1c0de65f1c0de65f1c0de" } });
        let path = |keys: &[&str]| keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>();
        assert_eq!(value_at(&document, &path(&["address", "city"])), Some(&json!("Roma")));
        assert_eq!(value_at(&document, &path(&["address", "zip"])), None);
        assert_eq!(value_at(&document, &path(&["_id", "$oid"])), None);
        assert_eq!(value_at(&document, &[]), Some(&document));
    }
}
