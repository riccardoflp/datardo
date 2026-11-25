//! What a connection keeps of the exclusions from searches (glossary, "excluded from searches"; D70): `excluded` on a
//! whole connection, and `exclusions`, the keys of its MongoDB databases (`archive`) and collections (`shop.logs`; a
//! GridFS bucket by its `.files` collection). How the list is read from a file and kept in order is here, where the
//! stored files, the features and the window all reach it (`tree.excluded`). Ported from `src/shared/exclusion.ts`.

use crate::color::{is_collection_key, is_database_key};
use crate::engine_request::EngineName;
use crate::json::Json;
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};
use std::cmp::Ordering;

/// The keys excluded from searches: database names and `<database>.<collection>`, sorted, without repeats.
pub type Exclusions = Vec<String>;

/// The value `true`, for a field that TypeScript types `?: true`: present only when it is true.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct True;

impl Serialize for True {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}

impl<'de> Deserialize<'de> for True {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? { Ok(Self) } else { Err(de::Error::custom("expected true")) }
    }
}

/// What a connection holds of its exclusions, each absent when empty or false.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ExclusionFields {
    /// Whether the whole connection is excluded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excluded: Option<True>,
    /// Its databases and collections excluded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclusions: Option<Exclusions>,
}

/// Whether a text is a key of `exclusions`: a database's name, without `.`, or `<database>.<collection>`.
#[must_use]
pub fn is_exclusion_key(value: &str) -> bool {
    is_database_key(value) || is_collection_key(value)
}

/// Two texts in the order of their UTF-16 code units, as JavaScript compares them.
fn by_code_units(one: &str, other: &str) -> Ordering {
    one.encode_utf16().cmp(other.encode_utf16())
}

/// Sorted by the code units of the keys (Datardo's choice), without repeats; `None` when empty.
#[must_use]
pub fn sorted_exclusions<I: IntoIterator<Item = String>>(keys: I) -> Option<Exclusions> {
    let mut sorted: Exclusions = keys.into_iter().collect();
    sorted.sort_by(|one, other| by_code_units(one, other));
    sorted.dedup();
    if sorted.is_empty() { None } else { Some(sorted) }
}

/// The valid keys of a list read from a file, sorted, without repeats; `None` when none, or not a list.
#[must_use]
pub fn exclusions_of(value: &Json) -> Option<Exclusions> {
    let items = value.as_array()?;
    sorted_exclusions(items.iter().filter_map(Json::as_str).filter(|key| is_exclusion_key(key)).map(str::to_owned))
}

/// The fields of the exclusions as an entry writes them: `excluded` only when `true`, `exclusions` only when not empty
/// and, as `exclusions` is MongoDB's, only on a MongoDB entry.
#[must_use]
pub fn exclusion_fields(excluded: Option<bool>, exclusions: Option<&[String]>, engine: EngineName) -> ExclusionFields {
    let exclusions = match (engine, exclusions) {
        (EngineName::Mongodb, Some(keys)) => sorted_exclusions(keys.iter().cloned()),
        _ => None,
    };
    ExclusionFields { excluded: (excluded == Some(true)).then_some(True), exclusions }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::to_json;
    use serde_json::json;

    mod tree_excluded {
        use super::*;

        #[test]
        fn reads_only_the_keys_of_databases_and_collections_sorted_and_without_repeats() {
            assert_eq!(
                exclusions_of(&json!(["shop.logs", 3, "shop.logs", ".x", "archive"])),
                Some(vec!["archive".to_owned(), "shop.logs".to_owned()])
            );
            assert_eq!(exclusions_of(&json!("archive")), None);
            assert_eq!(exclusions_of(&json!([])), None);
        }
    }

    #[test]
    fn writes_the_fields_only_when_they_hold_something() {
        let keys = vec!["shop.logs".to_owned(), "archive".to_owned(), "archive".to_owned()];
        let fields = exclusion_fields(Some(true), Some(&keys), EngineName::Mongodb);
        assert_eq!(to_json(&fields), json!({ "excluded": true, "exclusions": ["archive", "shop.logs"] }));
        assert_eq!(to_json(&exclusion_fields(Some(false), Some(&keys), EngineName::Redis)), json!({}));
        assert_eq!(to_json(&exclusion_fields(None, Some(&[]), EngineName::Mongodb)), json!({}));
        assert!(serde_json::from_value::<ExclusionFields>(json!({ "excluded": false })).is_err());
    }

    #[test]
    fn sorts_by_the_code_units_of_the_keys() {
        let keys = ["\u{1F600}".to_owned(), "\u{FF5E}".to_owned(), "a".to_owned()];
        assert_eq!(sorted_exclusions(keys), Some(vec!["a".to_owned(), "\u{1F600}".to_owned(), "\u{FF5E}".to_owned()]));
    }
}
