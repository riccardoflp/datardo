//! Ported from `src/features/advisor/prefix.ts`
//! Feature: advisor.prefix
//!
//! The one rule behind "already served" and "redundant": an index whose keys begin with other keys can do everything
//! an index on those keys does. The fields must be the same, in the same order, from the first; each with the same
//! direction or the same kind, or, when they are all numbers, all reversed, since an index is read both ways. Ported
//! from Mongoster's `src/shared/advisor.ts › startsWith`.

use crate::monitor::types::{IndexKeyField, IndexKeyValue};

/// A direction as `1` or `-1` (any negative number is descending), or the kind (`"text"`, `"hashed"`).
#[derive(Clone, PartialEq, Debug)]
enum Direction<'a> {
    Number(f64),
    Kind(&'a str),
}

fn direction_of(field: &IndexKeyField) -> Direction<'_> {
    match &field.value {
        IndexKeyValue::Number(number) => Direction::Number(if *number < 0.0 { -1.0 } else { 1.0 }),
        IndexKeyValue::Text(kind) => Direction::Kind(kind),
    }
}

/// Feature: advisor.prefix — whether the index `key` starts with the keys `prefix`.
#[must_use]
pub fn starts_with(key: &[IndexKeyField], prefix: &[IndexKeyField]) -> bool {
    if prefix.is_empty() || prefix.len() > key.len() {
        return false;
    }
    let pairs: Vec<(&IndexKeyField, &IndexKeyField)> = prefix.iter().zip(key).collect();
    if pairs.iter().any(|(looked, own)| own.field != looked.field) {
        return false;
    }
    if pairs.iter().all(|(looked, own)| direction_of(own) == direction_of(looked)) {
        return true;
    }
    pairs.iter().all(|(looked, own)| match (direction_of(own), direction_of(looked)) {
        (Direction::Number(own), Direction::Number(looked)) => own == -looked,
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::types::index_key_of;
    use datardo_shared::json::Json;
    use serde_json::json;

    fn starts(key: &Json, prefix: &Json) -> bool {
        starts_with(&index_key_of(key), &index_key_of(prefix))
    }

    mod advisor_prefix {
        use super::*;

        #[test]
        fn the_key_j_starts_with_j_s() {
            let cases = [
                (json!({ "a": 1, "b": 1 }), json!({ "a": 1 }), true),
                (json!({ "a": 1, "b": -1, "c": 1 }), json!({ "a": 1, "b": -1 }), true),
                (json!({ "a": -1, "b": 1, "c": 1 }), json!({ "a": 1, "b": -1 }), true),
                (json!({ "a": 1, "b": 1, "c": 1 }), json!({ "a": 1, "b": -1 }), false),
                (json!({ "a": 1, "b": 1 }), json!({ "b": 1 }), false),
                (json!({ "a": 1 }), json!({ "a": 1, "b": 1 }), false),
                (json!({ "a": 1 }), json!({ "a": 1 }), true),
                (json!({ "a": -1 }), json!({ "a": 1 }), true),
                (json!({ "a": "hashed" }), json!({ "a": 1 }), false),
                (json!({ "a": "hashed" }), json!({ "a": "hashed" }), true),
                (json!({ "loc": "2dsphere", "at": -1 }), json!({ "loc": "2dsphere" }), true),
                (json!({ "a": 1 }), json!({}), false),
            ];
            for (key, prefix, result) in cases {
                assert_eq!(starts(&key, &prefix), result, "{key} starts with {prefix}");
            }
        }

        #[test]
        fn the_order_of_the_fields_always_counts_a_1_b_1_does_not_start_with_b_1_a_1() {
            assert!(!starts(&json!({ "a": 1, "b": 1 }), &json!({ "b": 1, "a": 1 })));
        }

        #[test]
        fn any_negative_number_is_descending_and_any_other_number_ascending() {
            assert!(starts(&json!({ "a": -5, "b": 2 }), &json!({ "a": -1, "b": 1 })));
            assert!(starts(&json!({ "a": 3 }), &json!({ "a": -1 })));
        }

        #[test]
        fn a_kind_against_a_direction_or_another_kind_is_no_also_reversed() {
            assert!(!starts(&json!({ "a": 1, "b": "text" }), &json!({ "a": -1, "b": "text" })));
            assert!(!starts(&json!({ "a": "text" }), &json!({ "a": "hashed" })));
        }
    }
}
