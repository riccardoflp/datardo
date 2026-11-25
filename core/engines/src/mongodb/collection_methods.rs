//! The methods of a collection that the methods and the writes leave out, as mongosh names them and with mongosh's
//! replies: `findOneAnd…` give the document (or `null`), `drop` `true`, `renameCollection` `{ ok: 1 }`, `getIndexes`
//! the indexes, `stats` the collection's statistics. Ported from `src/engines/mongodb/collection-methods.ts`.

use crate::error::EngineError;
use crate::mongodb::call::{Call, array_of};
use crate::mongodb::commands::{list_indexes_command, sort_of};
use crate::mongodb::ejson::promoted_document;
use crate::mongodb::forms::{document, documents, plain_number};
use bson::{Bson, Document, doc};

/// Whether a document, or a pipeline, has the operators of an update.
fn has_atomic_operators(value: &Bson) -> bool {
    match value {
        Bson::Array(stages) => stages.iter().any(has_atomic_operators),
        Bson::Document(fields) => fields.keys().next().is_some_and(|key| key.starts_with('$')),
        _ => false,
    }
}

/// The options of `findAndModify` from those of `findOneAnd…`: mongosh's `returnNewDocument: true` (or
/// `returnOriginal: false`) is the new document.
fn find_and_modify(collection: &str, filter: Document, options: &Document) -> Result<Document, EngineError> {
    let after = matches!(options.get("returnNewDocument"), Some(Bson::Boolean(true)))
        || matches!(options.get("returnOriginal"), Some(Bson::Boolean(false)))
        || matches!(options.get("returnDocument"), Some(Bson::String(when)) if when == "after");
    let mut command = doc! { "findAndModify": collection, "query": filter };
    if let Some(sort) = options.get("sort").filter(|sort| !matches!(sort, Bson::Null)) {
        command.insert("sort", sort_of(sort)?);
    }
    command.insert("new", after);
    if let Some(projection) = options.get("projection").filter(|value| !matches!(value, Bson::Null)) {
        command.insert("fields", projection.clone());
    }
    for name in [
        "upsert",
        "bypassDocumentValidation",
        "arrayFilters",
        "maxTimeMS",
        "let",
        "comment",
        "collation",
        "hint",
        "writeConcern",
    ] {
        if let Some(value) = options.get(name).filter(|value| !matches!(value, Bson::Null)) {
            command.insert(name, value.clone());
        }
    }
    Ok(command)
}

/// `findOneAndUpdate`, `findOneAndReplace` and `findOneAndDelete`: the document alone, or `null`, as in mongosh.
async fn found_and_modified(call: &mut Call<'_>, collection: &str) -> Option<Result<Bson, EngineError>> {
    let method = call.request.method.clone();
    let filter = document(call.arg(0));
    let (change, options) = match method.as_str() {
        "findOneAndUpdate" => {
            let update = match call.arg(1) {
                Some(Bson::Array(_)) => Bson::Array(documents(call.arg(1)).into_iter().map(Bson::Document).collect()),
                other => Bson::Document(document(other)),
            };
            if !has_atomic_operators(&update) {
                return Some(Err(EngineError::new("Update document requires atomic operators")));
            }
            (Some(update), document(call.arg(2)))
        }
        "findOneAndReplace" => {
            let replacement = Bson::Document(document(call.arg(1)));
            if has_atomic_operators(&replacement) {
                return Some(Err(EngineError::new("Replacement document must not contain atomic operators")));
            }
            (Some(replacement), document(call.arg(2)))
        }
        "findOneAndDelete" => (None, document(call.arg(1))),
        _ => return None,
    };
    let reply = async {
        let mut command = find_and_modify(collection, filter, &options)?;
        match change {
            Some(change) => {
                command.insert("update", change);
            }
            None => {
                command.insert("remove", true);
            }
        }
        call.inherit_write_concern(&mut command);
        call.time_limited(&mut command);
        let reply = call.command(command, None).await?;
        Ok(match reply.get("value") {
            Some(Bson::Document(found)) => Bson::Document(found.clone()),
            _ => Bson::Null,
        })
    };
    Some(reply.await)
}

/// `drop(options)`: `true`, or `false` when the collection did not exist.
async fn dropped(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let options = document(call.arg(0));
    let mut command = doc! { "drop": collection };
    for name in ["comment", "writeConcern"] {
        if let Some(value) = options.get(name) {
            command.insert(name, value.clone());
        }
    }
    call.inherit_write_concern(&mut command);
    match call.command(command, None).await {
        Ok(_) => Ok(Bson::Boolean(true)),
        Err(error) if error.code_number() == Some(26) => Ok(Bson::Boolean(false)),
        Err(error) => Err(error),
    }
}

/// `renameCollection(to, dropTarget)`, or `renameCollection(to, { dropTarget })`: `{ ok: 1 }`.
async fn renamed(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let to = match call.arg(0) {
        Some(Bson::String(to)) if !to.is_empty() => to.clone(),
        _ => return Err(EngineError::new("renameCollection takes the new name of the collection.")),
    };
    let options = match call.arg(1) {
        Some(Bson::Boolean(drop_target)) => doc! { "dropTarget": *drop_target },
        other => document(other),
    };
    let database = call.request.database.clone();
    let mut command = doc! { "renameCollection": format!("{database}.{collection}"), "to": format!("{database}.{to}") };
    for name in ["dropTarget", "comment", "writeConcern"] {
        if let Some(value) = options.get(name) {
            command.insert(name, value.clone());
        }
    }
    call.inherit_write_concern(&mut command);
    let admin = call.client.database("admin");
    call.command_on(&admin, command, None).await?;
    Ok(Bson::Document(doc! { "ok": 1 }))
}

/// `stats(scale)` or `stats({ scale })`: the command `collStats`.
async fn statistics(call: &mut Call<'_>, collection: &str) -> Result<Bson, EngineError> {
    let mut command = doc! { "collStats": collection };
    match plain_number(call.arg(0)) {
        Some(_) => {
            command.insert("scale", call.arg(0).cloned().unwrap_or(Bson::Null));
        }
        None => command.extend(document(call.arg(0))),
    }
    call.command(command, None).await.map(|reply| Bson::Document(promoted_document(reply)))
}

/// Carries out one of these methods on the request's collection; none when the method is not one of them.
pub(crate) async fn collection_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    let collection = call.collection()?.to_owned();
    Some(match call.request.method.as_str() {
        "drop" => dropped(call, &collection).await,
        "renameCollection" => renamed(call, &collection).await,
        "getIndexes" => {
            let command = list_indexes_command(&collection, &Document::new());
            match call.read_criteria(&Document::new()) {
                Ok(criteria) => call.documents(command, criteria).await.map(array_of),
                Err(error) => Err(error),
            }
        }
        "stats" => statistics(call, &collection).await,
        _ => return found_and_modified(call, &collection).await,
    })
}
