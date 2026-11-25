//! The writes of a collection as the server's commands `insert`, `update` and `delete`, with mongosh's replies:
//! `insertOne`, `insertMany`, `updateOne`, `updateMany`, `replaceOne`, `deleteOne`, `deleteMany` and `bulkWrite`.
//! Ported from `src/engines/mongodb/methods.ts` and `bulk-write.ts`, and from what the TypeScript driver did for them:
//! an `_id` added to a document that has none, the checks of an update and a replacement, the batches of at most
//! 100,000 statements and 16 MiB, and an error that names the operations that failed.
//!
//! An upserted `_id` of `bulkWrite` is taken from its operation, where it was given (the replacement's, or the
//! filter's), as the TypeScript engine took it; only an `_id` the server made is the server's.

use crate::error::{EngineError, MongoErrorFacts};
use crate::mongodb::call::Call;
use crate::mongodb::commands::sort_of;
use crate::mongodb::ejson::count_bson;
use crate::mongodb::errors::mongo_error;
use crate::mongodb::forms::{document, documents, plain_number};
use bson::oid::ObjectId;
use bson::{Bson, Document, doc};

/// How many statements one command carries at most.
const MOST_STATEMENTS: usize = 100_000;

/// How many bytes of statements one command carries at most: what the server takes, less room for the rest.
const MOST_BYTES: usize = 16 * 1024 * 1024 - 16 * 1024;

/// The kind of a statement, and so of the command that carries it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Insert,
    Update,
    Delete,
}

impl Kind {
    fn command(self) -> &'static str {
        match self {
            Self::Insert => "insert",
            Self::Update => "update",
            Self::Delete => "delete",
        }
    }

    fn field(self) -> &'static str {
        match self {
            Self::Insert => "documents",
            Self::Update => "updates",
            Self::Delete => "deletes",
        }
    }

    /// The options of the command that apply to it.
    fn options(self) -> &'static [&'static str] {
        match self {
            Self::Insert => &["bypassDocumentValidation", "comment", "writeConcern"],
            Self::Update => &["bypassDocumentValidation", "let", "comment", "writeConcern"],
            Self::Delete => &["let", "comment", "writeConcern"],
        }
    }
}

/// One statement of a write, and the index of the operation it comes from.
struct Statement {
    index: usize,
    kind: Kind,
    body: Document,
}

/// A write error of one operation.
struct WriteError {
    index: usize,
    code: i64,
    message: String,
    code_name: Option<String>,
}

/// What the commands of a write did.
#[derive(Default)]
struct Written {
    inserted: u64,
    /// The documents the updates matched, the upserted ones too.
    matched: u64,
    modified: u64,
    deleted: u64,
    upserted: Vec<(usize, Bson)>,
    errors: Vec<WriteError>,
    concern_error: Option<Document>,
}

fn count_of(reply: &Document, name: &str) -> u64 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    plain_number(reply.get(name)).map_or(0, |number| number.max(0.0) as u64)
}

/// Whether a document, or a pipeline, has the operators of an update: its first key starts with `$`.
fn has_atomic_operators(value: &Bson) -> bool {
    match value {
        Bson::Array(stages) => stages.iter().any(has_atomic_operators),
        Bson::Document(fields) => fields.keys().next().is_some_and(|key| key.starts_with('$')),
        _ => false,
    }
}

/// An update as the server takes it: a document of operators, or a pipeline.
fn update_of(value: Option<&Bson>) -> Bson {
    match value {
        Some(Bson::Array(_)) => Bson::Array(documents(value).into_iter().map(Bson::Document).collect()),
        other => Bson::Document(document(other)),
    }
}

fn checked_update(value: Option<&Bson>) -> Result<Bson, EngineError> {
    let update = update_of(value);
    if has_atomic_operators(&update) {
        Ok(update)
    } else {
        Err(EngineError::new("Update document requires atomic operators"))
    }
}

/// A document to insert, with an `_id` when it has none, as the driver added it.
fn with_id(mut document: Document) -> (Document, Bson) {
    match document.get("_id") {
        Some(id) if !matches!(id, Bson::Null) => {
            let id = id.clone();
            (document, id)
        }
        _ => {
            let id = Bson::ObjectId(ObjectId::new());
            document.insert("_id", id.clone());
            (document, id)
        }
    }
}

/// The statement of an update: its filter, its update, and its options.
fn update_statement(filter: Document, update: Bson, multi: bool, options: &Document) -> Result<Document, EngineError> {
    let mut statement = doc! { "q": filter, "u": update };
    if let Some(Bson::Boolean(upsert)) = options.get("upsert") {
        statement.insert("upsert", *upsert);
    }
    statement.insert("multi", multi);
    for name in ["arrayFilters", "collation", "hint"] {
        if let Some(value) = options.get(name).filter(|value| !matches!(value, Bson::Null)) {
            statement.insert(name, value.clone());
        }
    }
    if let Some(sort) = options.get("sort").filter(|value| !matches!(value, Bson::Null)) {
        statement.insert("sort", sort_of(sort)?);
    }
    Ok(statement)
}

/// The statement of a delete: its filter, how many it deletes, and its options.
fn delete_statement(filter: Document, multi: bool, options: &Document) -> Document {
    let mut statement = doc! { "q": filter, "limit": i32::from(!multi) };
    for name in ["collation", "hint"] {
        if let Some(value) = options.get(name).filter(|value| !matches!(value, Bson::Null)) {
            statement.insert(name, value.clone());
        }
    }
    statement
}

/// The statements in batches: in order, a new one at each change of kind; unordered, the inserts, then the updates,
/// then the deletes. No batch carries more than [`MOST_STATEMENTS`] or [`MOST_BYTES`].
fn batches(statements: Vec<Statement>, ordered: bool) -> Vec<Vec<Statement>> {
    let mut groups: Vec<Vec<Statement>> = Vec::new();
    if ordered {
        for statement in statements {
            match groups.last_mut() {
                Some(group) if group.first().is_some_and(|first| first.kind == statement.kind) => group.push(statement),
                _ => groups.push(vec![statement]),
            }
        }
    } else {
        let mut by_kind: [Vec<Statement>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for statement in statements {
            let at = match statement.kind {
                Kind::Insert => 0,
                Kind::Update => 1,
                Kind::Delete => 2,
            };
            by_kind[at].push(statement);
        }
        groups = by_kind.into_iter().filter(|group| !group.is_empty()).collect();
    }
    let mut split = Vec::new();
    for group in groups {
        let mut batch: Vec<Statement> = Vec::new();
        let mut bytes = 0;
        for statement in group {
            let size = bson::serialize_to_vec(&statement.body).map_or(0, |encoded| encoded.len());
            if !batch.is_empty() && (batch.len() >= MOST_STATEMENTS || bytes + size > MOST_BYTES) {
                split.push(std::mem::take(&mut batch));
                bytes = 0;
            }
            bytes += size;
            batch.push(statement);
        }
        if !batch.is_empty() {
            split.push(batch);
        }
    }
    split
}

/// Sends the statements of a write, a command per batch, and adds up what they did. In order, the first error stops
/// the rest; unordered, every batch is sent.
async fn execute(
    call: &mut Call<'_>,
    collection: &str,
    statements: Vec<Statement>,
    ordered: bool,
    options: &Document,
) -> Result<Written, EngineError> {
    let mut written = Written::default();
    for batch in batches(statements, ordered) {
        let Some(kind) = batch.first().map(|first| first.kind) else { continue };
        let indexes: Vec<usize> = batch.iter().map(|statement| statement.index).collect();
        let bodies: Vec<Document> = batch.into_iter().map(|statement| statement.body).collect();
        let mut command = doc! { kind.command(): collection, kind.field(): bodies, "ordered": ordered };
        for name in kind.options() {
            if let Some(value) = options.get(*name).filter(|value| !matches!(value, Bson::Null)) {
                command.insert(*name, value.clone());
            }
        }
        call.inherit_write_concern(&mut command);
        let reply = call.command(command, None).await?;
        let n = count_of(&reply, "n");
        let upserted = match reply.get("upserted") {
            Some(Bson::Array(items)) => items.iter().map(|item| document(Some(item))).collect(),
            _ => Vec::new(),
        };
        match kind {
            Kind::Insert => written.inserted += n,
            Kind::Update => {
                written.matched += n.saturating_sub(upserted.len() as u64);
                written.modified += count_of(&reply, "nModified");
            }
            Kind::Delete => written.deleted += n,
        }
        let original = |at: Option<&Bson>| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            plain_number(at).and_then(|at| indexes.get(at.max(0.0) as usize).copied()).unwrap_or(0)
        };
        for each in upserted {
            written.upserted.push((original(each.get("index")), each.get("_id").cloned().unwrap_or(Bson::Null)));
        }
        let mut failed = false;
        if let Some(Bson::Array(errors)) = reply.get("writeErrors") {
            for error in errors.iter().map(|error| document(Some(error))) {
                failed = true;
                #[allow(clippy::cast_possible_truncation)]
                written.errors.push(WriteError {
                    index: original(error.get("index")),
                    code: plain_number(error.get("code")).map_or(0, |code| code as i64),
                    message: error.get_str("errmsg").unwrap_or("write operation failed").to_owned(),
                    code_name: error.get_str("codeName").ok().map(str::to_owned),
                });
            }
        }
        if let Some(Bson::Document(concern)) = reply.get("writeConcernError") {
            written.concern_error = Some(concern.clone());
        }
        if failed && ordered {
            break;
        }
    }
    Ok(written)
}

/// The error of a write that failed: its first write error, else its write concern error. For `insertMany` and
/// `bulkWrite`, the operations that failed.
fn failure(written: &Written, bulk: bool) -> Option<EngineError> {
    if let Some(first) = written.errors.first() {
        let facts = MongoErrorFacts {
            code_name: first.code_name.clone(),
            labels: Vec::new(),
            failed_operations: if bulk {
                written.errors.iter().map(|each| u64::try_from(each.index).unwrap_or(u64::MAX)).collect()
            } else {
                Vec::new()
            },
            failed_codes: if bulk { written.errors.iter().map(|each| each.code).collect() } else { Vec::new() },
        };
        return Some(mongo_error(first.message.clone(), Some(first.code), facts));
    }
    written.concern_error.as_ref().map(|concern| {
        #[allow(clippy::cast_possible_truncation)]
        let code = plain_number(concern.get("code")).map(|code| code as i64);
        let facts = MongoErrorFacts {
            code_name: concern.get_str("codeName").ok().map(str::to_owned),
            labels: match concern.get("errorLabels") {
                Some(Bson::Array(labels)) => {
                    labels.iter().filter_map(|label| label.as_str().map(str::to_owned)).collect()
                }
                _ => Vec::new(),
            },
            ..MongoErrorFacts::default()
        };
        mongo_error(concern.get_str("errmsg").unwrap_or("write concern error"), code, facts)
    })
}

/// Whether the write was acknowledged: any write concern but `{ w: 0 }`.
fn acknowledged(options: &Document) -> bool {
    !matches!(options.get("writeConcern"), Some(Bson::Document(concern)) if plain_number(concern.get("w")) == Some(0.0))
}

fn ids_by_index(ids: Vec<(usize, Bson)>) -> Document {
    ids.into_iter().map(|(index, id)| (index.to_string(), id)).collect()
}

/// `insertOne(document, options)`: `{ acknowledged, insertedId }`.
async fn insert_one(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let options = document(call.arg(1));
    let (body, id) = with_id(document(call.arg(0)));
    let statements = vec![Statement { index: 0, kind: Kind::Insert, body }];
    let written = execute(call, collection, statements, true, &options).await?;
    if let Some(error) = failure(&written, false) {
        return Err(error);
    }
    Ok(Bson::Document(doc! { "acknowledged": acknowledged(&options), "insertedId": id }))
}

/// `insertMany(documents, options)`: `{ acknowledged, insertedCount, insertedIds }`.
async fn insert_many(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let options = document(call.arg(1));
    let ordered = !matches!(options.get("ordered"), Some(Bson::Boolean(false)));
    let mut ids = Vec::new();
    let mut statements = Vec::new();
    for (index, each) in documents(call.arg(0)).into_iter().enumerate() {
        let (body, id) = with_id(each);
        ids.push((index, id));
        statements.push(Statement { index, kind: Kind::Insert, body });
    }
    let written = execute(call, collection, statements, ordered, &options).await?;
    if let Some(error) = failure(&written, true) {
        return Err(error);
    }
    Ok(Bson::Document(doc! {
        "acknowledged": acknowledged(&options),
        "insertedCount": count_bson(written.inserted),
        "insertedIds": ids_by_index(ids),
    }))
}

/// `updateOne`, `updateMany` and `replaceOne`: `{ acknowledged, modifiedCount, upsertedId, upsertedCount,
/// matchedCount }`.
async fn updated(call: &mut Call<'_>, collection: &str, multi: bool, replace: bool) -> Result<Bson, EngineError> {
    let filter = document(call.arg(0));
    let options = document(call.arg(2));
    let update = if replace {
        let replacement = Bson::Document(document(call.arg(1)));
        if has_atomic_operators(&replacement) {
            return Err(EngineError::new("Replacement document must not contain atomic operators"));
        }
        replacement
    } else {
        checked_update(call.arg(1))?
    };
    let body = update_statement(filter, update, multi, &options)?;
    let statements = vec![Statement { index: 0, kind: Kind::Update, body }];
    let written = execute(call, collection, statements, true, &options).await?;
    if let Some(error) = failure(&written, false) {
        return Err(error);
    }
    let upserted_id = written.upserted.first().map_or(Bson::Null, |(_, id)| id.clone());
    Ok(Bson::Document(doc! {
        "acknowledged": acknowledged(&options),
        "modifiedCount": count_bson(written.modified),
        "upsertedId": upserted_id,
        "upsertedCount": count_bson(written.upserted.len() as u64),
        "matchedCount": count_bson(written.matched),
    }))
}

/// `deleteOne` and `deleteMany`: `{ acknowledged, deletedCount }`.
async fn deleted(call: &mut Call<'_>, collection: &str, multi: bool) -> Result<Bson, EngineError> {
    let options = document(call.arg(1));
    let body = delete_statement(document(call.arg(0)), multi, &options);
    let statements = vec![Statement { index: 0, kind: Kind::Delete, body }];
    let written = execute(call, collection, statements, true, &options).await?;
    if let Some(error) = failure(&written, false) {
        return Err(error);
    }
    Ok(Bson::Document(doc! { "acknowledged": acknowledged(&options), "deletedCount": count_bson(written.deleted) }))
}

fn is_operator_document(value: &Bson) -> bool {
    matches!(value, Bson::Document(fields) if fields.keys().any(|key| key.starts_with('$')))
}

/// The `_id` an upsert inserted, as its operation gave it: the replacement's, else the filter's when it is a value;
/// `from_server` when the operation gave none.
#[must_use]
pub fn upserted_id(operation: &Document, from_server: Bson) -> Bson {
    let body = document(operation.values().next());
    let replacement = document(body.get("replacement"));
    if let Some(id) = replacement.get("_id") {
        return id.clone();
    }
    match document(body.get("filter")).get("_id") {
        Some(id) if !is_operator_document(id) => id.clone(),
        _ => from_server,
    }
}

const BULK_OPERATIONS: &str = "bulkWrite only supports insertOne, insertMany, updateOne, updateMany, removeOne, removeMany, deleteOne, deleteMany";

/// The statement of one operation of `bulkWrite`, and the `_id` of a document it inserts.
fn bulk_statement(index: usize, operation: &Document) -> Result<(Statement, Option<Bson>), EngineError> {
    let Some((name, body)) = operation.iter().next() else {
        return Err(EngineError::new(BULK_OPERATIONS));
    };
    let body = document(Some(body));
    let statement = |kind, body| Statement { index, kind, body };
    match name.as_str() {
        "insertOne" => {
            // The legacy form gives the document itself.
            let given = match body.get("document") {
                Some(Bson::Document(given)) => given.clone(),
                _ => body,
            };
            let (body, id) = with_id(given);
            Ok((statement(Kind::Insert, body), Some(id)))
        }
        "updateOne" | "updateMany" => {
            let update = checked_update(body.get("update"))?;
            let body = update_statement(document(body.get("filter")), update, name == "updateMany", &body)?;
            Ok((statement(Kind::Update, body), None))
        }
        "replaceOne" => {
            let replacement = Bson::Document(document(body.get("replacement")));
            if has_atomic_operators(&replacement) {
                return Err(EngineError::new("Replacement document must not use atomic operators"));
            }
            let body = update_statement(document(body.get("filter")), replacement, false, &body)?;
            Ok((statement(Kind::Update, body), None))
        }
        "deleteOne" | "removeOne" | "deleteMany" | "removeMany" => {
            let multi = name == "deleteMany" || name == "removeMany";
            Ok((statement(Kind::Delete, delete_statement(document(body.get("filter")), multi, &body)), None))
        }
        _ => Err(EngineError::new(BULK_OPERATIONS)),
    }
}

/// `bulkWrite(operations, options)` with mongosh's reply: its counts, and the `_id`s it inserted and upserted, by
/// the index of their operation.
async fn bulk_write(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let operations = documents(call.arg(0));
    let options = document(call.arg(1));
    let ordered = !matches!(options.get("ordered"), Some(Bson::Boolean(false)));
    let mut statements = Vec::new();
    let mut inserted_ids = Vec::new();
    for (index, operation) in operations.iter().enumerate() {
        let (statement, id) = bulk_statement(index, operation)?;
        if let Some(id) = id {
            inserted_ids.push((index, id));
        }
        statements.push(statement);
    }
    let written = execute(call, collection, statements, ordered, &options).await?;
    if let Some(error) = failure(&written, true) {
        return Err(error);
    }
    let upserted: Vec<(usize, Bson)> = written
        .upserted
        .iter()
        .map(|(index, id)| {
            let id = operations.get(*index).map_or_else(|| id.clone(), |operation| upserted_id(operation, id.clone()));
            (*index, id)
        })
        .collect();
    Ok(Bson::Document(doc! {
        "acknowledged": acknowledged(&options),
        "insertedCount": count_bson(written.inserted),
        "insertedIds": ids_by_index(inserted_ids),
        "matchedCount": count_bson(written.matched),
        "modifiedCount": count_bson(written.modified),
        "deletedCount": count_bson(written.deleted),
        "upsertedCount": count_bson(upserted.len() as u64),
        "upsertedIds": ids_by_index(upserted),
    }))
}

/// Carries out a write of a collection; none when the method is not one.
pub(crate) async fn write_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    let collection = call.collection()?.to_owned();
    Some(match call.request.method.as_str() {
        "insertOne" => insert_one(call, &collection).await,
        "insertMany" => insert_many(call, &collection).await,
        "updateOne" => updated(call, &collection, false, false).await,
        "updateMany" => updated(call, &collection, true, false).await,
        "replaceOne" => updated(call, &collection, false, true).await,
        "deleteOne" => deleted(call, &collection, false).await,
        "deleteMany" => deleted(call, &collection, true).await,
        "bulkWrite" => bulk_write(call, &collection).await,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_id_of_an_upsert {
        use super::*;

        #[test]
        fn is_the_replacements_else_the_filters_else_the_servers() {
            let double = Bson::Double(3.0);
            let made = Bson::ObjectId(ObjectId::new());
            assert_eq!(
                upserted_id(
                    &doc! { "replaceOne": { "filter": { "_id": 1 }, "replacement": { "_id": 3.0 } } },
                    made.clone()
                ),
                double
            );
            assert_eq!(
                upserted_id(&doc! { "updateOne": { "filter": { "_id": 3.0 }, "update": {} } }, made.clone()),
                double
            );
            assert_eq!(
                upserted_id(&doc! { "updateOne": { "filter": { "_id": { "$gt": 1 } }, "update": {} } }, made.clone()),
                made
            );
            assert_eq!(
                upserted_id(&doc! { "updateOne": { "filter": { "status": "x" }, "update": {} } }, made.clone()),
                made
            );
        }
    }

    #[test]
    fn in_order_a_batch_per_change_of_kind_unordered_a_batch_per_kind() {
        let statement = |index, kind| Statement { index, kind, body: doc! {} };
        let kinds = |ordered| {
            let given = vec![
                statement(0, Kind::Insert),
                statement(1, Kind::Delete),
                statement(2, Kind::Insert),
                statement(3, Kind::Update),
            ];
            batches(given, ordered)
                .iter()
                .map(|batch| batch.iter().map(|each| each.index).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        assert_eq!(kinds(true), vec![vec![0], vec![1], vec![2], vec![3]]);
        assert_eq!(kinds(false), vec![vec![0, 2], vec![3], vec![1]]);
    }

    #[test]
    fn an_update_needs_operators_and_a_replacement_has_none() {
        assert!(checked_update(Some(&Bson::Document(doc! { "a": 1 }))).is_err());
        assert!(checked_update(Some(&Bson::Document(doc! {}))).is_err());
        assert!(checked_update(Some(&Bson::Document(doc! { "$set": { "a": 1 } }))).is_ok());
        assert!(checked_update(Some(&Bson::Array(vec![Bson::Document(doc! { "$set": { "a": 1 } })]))).is_ok());
        let bulk = bulk_statement(0, &doc! { "replaceOne": { "filter": {}, "replacement": { "$set": {} } } });
        assert!(bulk.is_err_and(|error| error.message == "Replacement document must not use atomic operators"));
    }
}
