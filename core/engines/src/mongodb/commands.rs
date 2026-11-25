//! The server's commands of the methods that read, built from mongosh's arguments as the TypeScript driver built them:
//! `find`, `aggregate`, `count`, `distinct`, `listCollections`, `listIndexes`. Only the options the driver knew go to
//! the server, as it sent them; a sort is written as the driver wrote it.

use crate::error::EngineError;
use crate::mongodb::forms::{plain_number, whole_number};
use bson::{Bson, Document, doc};

/// The options of `find` that go to the server, as the driver named them in the command.
const FIND_OPTIONS: [&str; 22] = [
    "sort",
    "projection",
    "hint",
    "skip",
    "limit",
    "batchSize",
    "singleBatch",
    "comment",
    "maxTimeMS",
    "readConcern",
    "max",
    "min",
    "returnKey",
    "showRecordId",
    "tailable",
    "oplogReplay",
    "noCursorTimeout",
    "awaitData",
    "allowPartialResults",
    "collation",
    "allowDiskUse",
    "let",
];

/// The options of `aggregate` that go to the server.
const AGGREGATE_OPTIONS: [&str; 9] = [
    "allowDiskUse",
    "bypassDocumentValidation",
    "collation",
    "comment",
    "hint",
    "let",
    "maxTimeMS",
    "readConcern",
    "writeConcern",
];

/// The options of `countDocuments`, `estimatedDocumentCount` and `distinct` that go to the server.
const COUNT_OPTIONS: [&str; 5] = ["collation", "comment", "hint", "maxTimeMS", "readConcern"];

fn given<'a>(options: &'a Document, name: &str) -> Option<&'a Bson> {
    options.get(name).filter(|value| !matches!(value, Bson::Null | Bson::Undefined))
}

/// A direction of a sort as the driver wrote it: `1` or `-1`, or a `$meta` document as it is.
fn direction(value: &Bson) -> Result<Bson, EngineError> {
    if let Bson::Document(meta) = value
        && meta.contains_key("$meta")
    {
        return Ok(value.clone());
    }
    let text = match value {
        Bson::String(text) => text.to_lowercase(),
        other => plain_number(Some(other)).map(crate::mongodb::ejson::js_number_text).unwrap_or_default(),
    };
    match text.as_str() {
        "ascending" | "asc" | "1" => Ok(Bson::Int32(1)),
        "descending" | "desc" | "-1" => Ok(Bson::Int32(-1)),
        _ => Err(EngineError::new(format!("Invalid sort direction: {}", crate::mongodb::ejson::to_canonical(value)))),
    }
}

/// A sort as the driver wrote it: a document of directions, from a document, a field's name, or pairs.
///
/// # Errors
/// When a direction is not one.
pub(crate) fn sort_of(value: &Bson) -> Result<Bson, EngineError> {
    let mut sort = Document::new();
    match value {
        Bson::Document(fields) => {
            for (name, each) in fields {
                sort.insert(name.clone(), direction(each)?);
            }
        }
        Bson::String(name) => {
            sort.insert(name.clone(), Bson::Int32(1));
        }
        Bson::Array(items) => {
            for item in items {
                match item {
                    Bson::String(name) => {
                        sort.insert(name.clone(), Bson::Int32(1));
                    }
                    Bson::Array(pair) => {
                        if let (Some(Bson::String(name)), Some(each)) = (pair.first(), pair.get(1)) {
                            sort.insert(name.clone(), direction(each)?);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => return Ok(value.clone()),
    }
    Ok(Bson::Document(sort))
}

/// The command `find` of `find(filter, options)`. A negative limit is a single batch, as the driver made it.
///
/// # Errors
/// When the sort is not one.
pub(crate) fn find_command(collection: &str, filter: Document, options: &Document) -> Result<Document, EngineError> {
    let mut command = doc! { "find": collection, "filter": filter };
    for name in FIND_OPTIONS {
        let Some(value) = given(options, name) else { continue };
        match name {
            "sort" => {
                command.insert(name, sort_of(value)?);
            }
            "limit" => match whole_number(Some(value)) {
                Some(limit) if limit < 0 => {
                    let positive = limit.saturating_neg();
                    command.insert("limit", i32::try_from(positive).map_or(Bson::Int64(positive), Bson::Int32));
                    command.insert("singleBatch", true);
                }
                _ => {
                    command.insert(name, value.clone());
                }
            },
            _ => {
                command.insert(name, value.clone());
            }
        }
    }
    Ok(command)
}

/// Whether a pipeline writes: its last stage is `$out` or `$merge`.
pub(crate) fn has_write_stage(pipeline: &[Document]) -> bool {
    pipeline.last().is_some_and(|stage| stage.contains_key("$out") || stage.contains_key("$merge"))
}

/// The command `aggregate` of `aggregate(pipeline, options)`, on a collection or on the database (`1`).
pub(crate) fn aggregate_command(target: Bson, pipeline: Vec<Document>, options: &Document) -> Document {
    let writes = has_write_stage(&pipeline);
    let mut command = doc! { "aggregate": target, "pipeline": pipeline };
    for name in AGGREGATE_OPTIONS {
        if (name == "bypassDocumentValidation" || name == "writeConcern") && !writes {
            continue;
        }
        if let Some(value) = given(options, name) {
            command.insert(name, value.clone());
        }
    }
    let mut cursor = match given(options, "cursor") {
        Some(Bson::Document(cursor)) => cursor.clone(),
        _ => Document::new(),
    };
    if let Some(size) = given(options, "batchSize").filter(|_| !writes) {
        cursor.insert("batchSize", size.clone());
    }
    command.insert("cursor", cursor);
    command
}

/// The options of a count that go to the server, added to `command`.
pub(crate) fn with_count_options(mut command: Document, options: &Document) -> Document {
    for name in COUNT_OPTIONS {
        if let Some(value) = given(options, name) {
            command.insert(name, value.clone());
        }
    }
    command
}

/// The pipeline of `countDocuments(filter, options)`: its match, its skip and limit, and the count.
pub(crate) fn count_pipeline(filter: Document, options: &Document) -> Vec<Document> {
    let mut pipeline = vec![doc! { "$match": filter }];
    if let Some(skip) = given(options, "skip").filter(|value| plain_number(Some(value)).is_some()) {
        pipeline.push(doc! { "$skip": skip.clone() });
    }
    if let Some(limit) = given(options, "limit").filter(|value| plain_number(Some(value)).is_some()) {
        pipeline.push(doc! { "$limit": limit.clone() });
    }
    pipeline.push(doc! { "$group": { "_id": 1, "n": { "$sum": 1 } } });
    pipeline
}

/// The command `listCollections` of `listCollections(filter, options)`.
pub(crate) fn list_collections_command(filter: Document, options: &Document) -> Document {
    let mut command = doc! { "listCollections": 1, "filter": filter };
    for name in ["nameOnly", "authorizedCollections", "comment"] {
        if let Some(value) = given(options, name) {
            command.insert(name, value.clone());
        }
    }
    let mut cursor = Document::new();
    if let Some(size) = given(options, "batchSize") {
        cursor.insert("batchSize", size.clone());
    }
    command.insert("cursor", cursor);
    command
}

/// The command `listIndexes` of `listIndexes(options)`.
pub(crate) fn list_indexes_command(collection: &str, options: &Document) -> Document {
    let mut cursor = Document::new();
    if let Some(size) = given(options, "batchSize") {
        cursor.insert("batchSize", size.clone());
    }
    let mut command = doc! { "listIndexes": collection, "cursor": cursor };
    if let Some(comment) = given(options, "comment") {
        command.insert("comment", comment.clone());
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_find_takes_the_options_the_driver_knew_and_a_negative_limit_is_one_batch() {
        let options = doc! { "sort": { "a": "desc", "b": 1.0 }, "limit": -5, "raw": true, "skip": 2 };
        assert_eq!(
            find_command("c", doc! {}, &options).unwrap_or_default(),
            doc! { "find": "c", "filter": {}, "sort": { "a": -1, "b": 1 }, "skip": 2, "limit": 5,
            "singleBatch": true }
        );
        assert!(find_command("c", doc! {}, &doc! { "sort": { "a": 2 } }).is_err());
    }

    #[test]
    fn an_aggregate_writes_its_concern_only_with_a_stage_that_writes() {
        let options = doc! { "writeConcern": { "w": 1 }, "batchSize": 10, "allowDiskUse": true };
        assert_eq!(
            aggregate_command(Bson::from("c"), vec![doc! { "$match": {} }], &options),
            doc! { "aggregate": "c", "pipeline": [{ "$match": {} }], "allowDiskUse": true,
            "cursor": { "batchSize": 10 } }
        );
        assert_eq!(
            aggregate_command(Bson::Int32(1), vec![doc! { "$out": "o" }], &options),
            doc! { "aggregate": 1, "pipeline": [{ "$out": "o" }], "allowDiskUse": true, "writeConcern": { "w": 1 },
            "cursor": {} }
        );
    }
}
