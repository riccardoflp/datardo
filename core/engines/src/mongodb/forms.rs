//! The forms mongosh accepts for the arguments of some methods, as the driver or the server takes them: key patterns
//! or index descriptions, a search index in its three forms, the options of a session and of a transaction, a read
//! preference. The values of documents keep their BSON types. Ported from `src/engines/mongodb/mongosh-forms.ts`.

use crate::error::EngineError;
use crate::mongodb::ejson::js_number_text;
use bson::{Bson, Document, doc};
use mongodb::options::{
    ReadConcern, ReadPreference, ReadPreferenceOptions, SelectionCriteria, SessionOptions, TransactionOptions,
    WriteConcern,
};
use std::collections::HashMap;
use std::time::Duration;

/// A value as a document; anything else is an empty document, as the TypeScript `document()` made it.
#[must_use]
pub fn document(value: Option<&Bson>) -> Document {
    match value {
        Some(Bson::Document(document)) => document.clone(),
        _ => Document::new(),
    }
}

/// A value as documents; anything but an array is none, and an item that is not a document is an empty one.
#[must_use]
pub fn documents(value: Option<&Bson>) -> Vec<Document> {
    match value {
        Some(Bson::Array(items)) => items.iter().map(|item| document(Some(item))).collect(),
        _ => Vec::new(),
    }
}

/// A number as the driver reads it: an `Int32`, a `Double` or a `Long`; anything else is none, a `Timestamp` too.
#[must_use]
pub fn plain_number(value: Option<&Bson>) -> Option<f64> {
    match value? {
        Bson::Int32(number) => Some(f64::from(*number)),
        #[allow(clippy::cast_precision_loss)]
        Bson::Int64(number) => Some(*number as f64),
        Bson::Double(number) => Some(*number),
        _ => None,
    }
}

/// A number as a whole count: what mongosh takes for a limit, a skip or a batch size.
#[must_use]
pub fn whole_number(value: Option<&Bson>) -> Option<i64> {
    #[allow(clippy::cast_possible_truncation)]
    plain_number(value).filter(|number| number.is_finite()).map(|number| number.trunc() as i64)
}

/// A value as JavaScript's `String(value)` writes it, for the parts of a name.
fn text_of(value: &Bson) -> String {
    match value {
        Bson::String(text) => text.clone(),
        Bson::Int32(number) => number.to_string(),
        Bson::Int64(number) => number.to_string(),
        Bson::Double(number) => js_number_text(*number),
        Bson::Boolean(flag) => flag.to_string(),
        Bson::Null => "null".to_owned(),
        Bson::Document(_) => "[object Object]".to_owned(),
        other => other.to_string(),
    }
}

/// The name the server gives an index of these keys: `status_1_total_-1`, as mongosh and the driver name it.
#[must_use]
pub fn index_name(key: &Document) -> String {
    key.iter().map(|(field, kind)| format!("{field}_{}", text_of(kind))).collect::<Vec<_>>().join("_")
}

/// The fields of `more` put over those of `base`, as JavaScript's spread puts them: a field of both keeps its place.
fn spread(base: &mut Document, more: Document) {
    for (key, value) in more {
        base.insert(key, value);
    }
}

/// One index as the command `createIndexes` takes it: its key, its name, and its options.
fn described(index: Document, shared: &Document) -> Document {
    let name = match index.get("name") {
        Some(Bson::String(name)) => name.clone(),
        _ => index_name(&document(index.get("key"))),
    };
    let mut described = shared.clone();
    spread(&mut described, index);
    described.insert("name", name);
    described
}

/// The indexes of `createIndex(keys, options)` and `createIndexes(…, options)` as the command `createIndexes` takes
/// them, with its `commitQuorum`. Key patterns take the options shared by all, as mongosh does; whole descriptions
/// `{ key, name, … }`, as `listIndexes` gives them, are taken as they are (a copy, a restore).
#[must_use]
pub fn index_descriptions(given: Vec<Document>, options: Option<&Bson>) -> (Vec<Document>, Option<Bson>) {
    let mut shared = document(options);
    let commit_quorum = shared.remove("commitQuorum");
    let indexes = given
        .into_iter()
        .map(|each| {
            let index = if matches!(each.get("key"), Some(Bson::Document(_))) {
                each
            } else {
                doc! { "key": each }
            };
            described(index, &shared)
        })
        .collect();
    (indexes, commit_quorum)
}

/// The indexes of `createIndexes`: its first argument, an array of key patterns or descriptions.
///
/// # Errors
/// When it is not an array with at least one index.
pub fn indexes_given(value: Option<&Bson>) -> Result<Vec<Document>, EngineError> {
    match value {
        Some(Bson::Array(items)) if !items.is_empty() => Ok(documents(value)),
        _ => Err(EngineError::new(
            "createIndexes takes an array of indexes: key patterns or descriptions { key, name }.",
        )),
    }
}

/// A search index of `createSearchIndex`: `(name, definition)`, `(name, type, definition)`, or one description
/// `{ name, type, definition }`; a definition alone is the index `default`.
#[must_use]
pub fn search_index_description(args: &[Bson]) -> Document {
    match (args.first(), args.get(1)) {
        (Some(Bson::String(name)), Some(Bson::String(kind))) => {
            doc! { "name": name, "type": kind, "definition": document(args.get(2)) }
        }
        (Some(Bson::String(name)), _) => doc! { "name": name, "definition": document(args.get(1)) },
        (first, _) => {
            let given = document(first);
            if matches!(given.get("definition"), Some(Bson::Document(_))) {
                given
            } else {
                doc! { "name": "default", "definition": given }
            }
        }
    }
}

fn mode_problem(mode: Option<&Bson>) -> EngineError {
    let mode = match mode {
        None => "undefined".to_owned(),
        Some(value) => text_of(value),
    };
    EngineError::new(format!("{mode} is not a read preference: primary, primaryPreferred, secondary, …"))
}

/// A read preference of mongosh: its mode alone, or `{ mode, tags, maxStalenessSeconds }`; none when not given.
///
/// # Errors
/// When the mode is not one of MongoDB's.
pub fn read_preference_of(value: Option<&Bson>) -> Result<Option<SelectionCriteria>, EngineError> {
    let fields = match value {
        None => return Ok(None),
        Some(Bson::String(mode)) => doc! { "mode": mode },
        Some(other) => document(Some(other)),
    };
    let tag_sets: Option<Vec<HashMap<String, String>>> = match fields.get("tags") {
        Some(Bson::Array(_)) => Some(
            documents(fields.get("tags"))
                .into_iter()
                .map(|tags| tags.into_iter().map(|(name, value)| (name, text_of(&value))).collect())
                .collect(),
        ),
        _ => None,
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let max_staleness = plain_number(fields.get("maxStalenessSeconds"))
        .filter(|seconds| *seconds >= 0.0)
        .map(|seconds| Duration::from_secs(seconds as u64));
    let mut options = ReadPreferenceOptions::default();
    options.tag_sets = tag_sets;
    options.max_staleness = max_staleness;
    let options = (options != ReadPreferenceOptions::default()).then_some(options);
    let preference = match fields.get("mode") {
        Some(Bson::String(mode)) => match mode.as_str() {
            "primary" => ReadPreference::Primary,
            "primaryPreferred" => ReadPreference::PrimaryPreferred { options },
            "secondary" => ReadPreference::Secondary { options },
            "secondaryPreferred" => ReadPreference::SecondaryPreferred { options },
            "nearest" => ReadPreference::Nearest { options },
            _ => return Err(mode_problem(fields.get("mode"))),
        },
        other => return Err(mode_problem(other)),
    };
    Ok(Some(SelectionCriteria::ReadPreference(preference)))
}

/// A read concern of mongosh: `{ level }`, or its level alone.
///
/// # Errors
/// When it is neither.
pub fn read_concern_of(value: &Bson) -> Result<ReadConcern, EngineError> {
    let value = match value {
        Bson::String(level) => Bson::Document(doc! { "level": level }),
        other => other.clone(),
    };
    bson::deserialize_from_bson(value).map_err(|error| EngineError::new(format!("Invalid read concern: {error}")))
}

/// A write concern of mongosh: `{ w, j, wtimeout }`.
///
/// # Errors
/// When it is not one.
pub fn write_concern_of(value: &Bson) -> Result<WriteConcern, EngineError> {
    bson::deserialize_from_bson(value.clone())
        .map_err(|error| EngineError::new(format!("Invalid write concern: {error}")))
}

/// The options of `startTransaction(options)`: its read concern, write concern, read preference and commit time.
///
/// # Errors
/// When one of them is not well formed.
pub fn transaction_options(given: Option<&Bson>) -> Result<TransactionOptions, EngineError> {
    let fields = document(given);
    let mut options = TransactionOptions::default();
    if let Some(value) = fields.get("readConcern") {
        options.read_concern = Some(read_concern_of(value)?);
    }
    if let Some(value) = fields.get("writeConcern") {
        options.write_concern = Some(write_concern_of(value)?);
    }
    options.selection_criteria = read_preference_of(fields.get("readPreference"))?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    if let Some(milliseconds) = plain_number(fields.get("maxCommitTimeMS")).filter(|number| *number >= 0.0) {
        options.max_commit_time = Some(Duration::from_millis(milliseconds as u64));
    }
    Ok(options)
}

/// The options of `startSession(options)`: its causal consistency, and the defaults of its transactions, from its
/// `readConcern`, `writeConcern` and `readPreference` and from `defaultTransactionOptions`, which wins.
///
/// # Errors
/// When the defaults of its transactions are not well formed.
pub fn session_options(given: Option<&Bson>) -> Result<SessionOptions, EngineError> {
    let fields = document(given);
    let mut defaults = Document::new();
    for name in ["readConcern", "writeConcern", "readPreference"] {
        if let Some(value) = fields.get(name) {
            defaults.insert(name, value.clone());
        }
    }
    spread(&mut defaults, document(fields.get("defaultTransactionOptions")));
    let mut options = SessionOptions::default();
    if let Some(Bson::Boolean(flag)) = fields.get("causalConsistency") {
        options.causal_consistency = Some(*flag);
    }
    if !defaults.is_empty() {
        options.default_transaction_options = Some(transaction_options(Some(&Bson::Document(defaults)))?);
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mongodb::options::{Acknowledgment, ReadConcernLevel};

    mod the_forms_of_mongosh_as_the_driver_takes_them {
        use super::*;

        #[test]
        fn numbers_the_driver_reads_become_plain_a_timestamp_and_a_document_inside_keep_their_types() {
            assert_eq!(plain_number(Some(&Bson::Int64(7))), Some(7.0));
            assert_eq!(plain_number(Some(&Bson::Double(2.5))), Some(2.5));
            let time = Bson::Timestamp(bson::Timestamp { time: 5, increment: 1 });
            assert_eq!(plain_number(Some(&time)), None);
            assert_eq!(whole_number(Some(&Bson::Int32(3))), Some(3));
        }

        #[test]
        fn names_an_index_as_the_server_does_and_takes_key_patterns_or_descriptions() {
            assert_eq!(index_name(&doc! { "status": 1, "total": -1, "body": "text" }), "status_1_total_-1_body_text");
            let options = Bson::Document(doc! { "unique": true, "commitQuorum": "majority" });
            assert_eq!(
                index_descriptions(vec![doc! { "a": 1 }], Some(&options)),
                (vec![doc! { "unique": true, "key": { "a": 1 }, "name": "a_1" }], Some(Bson::from("majority")))
            );
            assert_eq!(
                index_descriptions(vec![doc! { "key": { "a": 1 }, "name": "mine", "sparse": true }], None),
                (vec![doc! { "key": { "a": 1 }, "name": "mine", "sparse": true }], None)
            );
            // A field named key, in a key pattern, is a field.
            assert_eq!(
                index_descriptions(vec![doc! { "key": 1 }], Some(&Bson::Document(Document::new()))).0,
                vec![doc! { "key": { "key": 1 }, "name": "key_1" }]
            );
        }

        #[test]
        fn takes_a_search_index_in_each_of_its_forms() {
            let definition = doc! { "mappings": { "dynamic": true } };
            let given = Bson::Document(definition.clone());
            assert_eq!(
                search_index_description(&[Bson::from("s"), given.clone()]),
                doc! { "name": "s", "definition": definition.clone() }
            );
            assert_eq!(
                search_index_description(&[Bson::from("v"), Bson::from("vectorSearch"), given.clone()]),
                doc! { "name": "v", "type": "vectorSearch", "definition": definition.clone() }
            );
            let whole = doc! { "name": "n", "definition": definition.clone() };
            assert_eq!(search_index_description(&[Bson::Document(whole.clone())]), whole);
            assert_eq!(search_index_description(&[given]), doc! { "name": "default", "definition": definition });
        }

        #[test]
        fn the_options_of_a_session_give_the_defaults_of_its_transactions() {
            let given = Bson::Document(doc! {
                "causalConsistency": false,
                "readConcern": { "level": "majority" },
                "writeConcern": { "w": 2 },
                "defaultTransactionOptions": { "readPreference": { "mode": "secondary", "maxStalenessSeconds": 120 } },
            });
            let options = session_options(Some(&given)).unwrap_or_default();
            assert_eq!(options.causal_consistency, Some(false));
            let defaults = options.default_transaction_options.unwrap_or_default();
            assert_eq!(defaults.read_concern.map(|concern| concern.level), Some(ReadConcernLevel::Majority));
            assert_eq!(defaults.write_concern.and_then(|concern| concern.w), Some(Acknowledgment::Nodes(2)));
            let staleness = match defaults.selection_criteria {
                Some(SelectionCriteria::ReadPreference(ReadPreference::Secondary { options: Some(preference) })) => {
                    preference.max_staleness
                }
                _ => None,
            };
            assert_eq!(staleness, Some(Duration::from_secs(120)));
            let empty = session_options(Some(&Bson::Document(Document::new()))).unwrap_or_default();
            assert!(empty.default_transaction_options.is_none() && empty.causal_consistency.is_none());
            let wrong = Bson::Document(doc! { "readPreference": "nearest-ish" });
            assert!(
                transaction_options(Some(&wrong))
                    .is_err_and(|error| error.message.contains("is not a read preference"))
            );
        }
    }
}
