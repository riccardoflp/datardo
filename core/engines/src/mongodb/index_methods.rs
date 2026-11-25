//! The methods of a collection on its indexes and search indexes, as mongosh names them, each run as the server's
//! command so that every option reaches the server as given: `createIndex` gives the name, `createIndexes` the
//! names, `dropIndex` and `dropIndexes` the server's reply, `createSearchIndex` the name, `createSearchIndexes` the
//! names, `updateSearchIndex` and `dropSearchIndex` `null`, and `getSearchIndexes` the search indexes. Ported from
//! `src/engines/mongodb/index-methods.ts`.

use crate::error::EngineError;
use crate::mongodb::call::{Call, array_of};
use crate::mongodb::ejson::promoted_document;
use crate::mongodb::forms::{document, documents, index_descriptions, indexes_given, search_index_description};
use bson::{Bson, Document, doc};

/// The command `createIndexes` with these indexes; gives their names.
async fn created(
    call: &mut Call<'_>,
    collection: &str,
    given: Vec<Document>,
    options: Option<&Bson>,
) -> Result<Vec<Bson>, EngineError> {
    let (indexes, commit_quorum) = index_descriptions(given, options);
    let names = indexes.iter().map(|each| each.get("name").cloned().unwrap_or(Bson::Null)).collect();
    let mut command = doc! { "createIndexes": collection, "indexes": indexes };
    if let Some(quorum) = commit_quorum {
        command.insert("commitQuorum", quorum);
    }
    call.command(command, None).await?;
    Ok(names)
}

async fn search_created(
    call: &mut Call<'_>,
    collection: &str,
    indexes: Vec<Document>,
) -> Result<Vec<Bson>, EngineError> {
    let reply = call.command(doc! { "createSearchIndexes": collection, "indexes": indexes }, None).await?;
    Ok(documents(reply.get("indexesCreated"))
        .iter()
        .map(|each| match each.get("name") {
            Some(Bson::String(name)) => Bson::String(name.clone()),
            Some(other) => Bson::String(other.to_string()),
            None => Bson::String("undefined".to_owned()),
        })
        .collect())
}

fn first_or_null(names: Vec<Bson>) -> Bson {
    names.into_iter().next().unwrap_or(Bson::Null)
}

async fn search_index_method(call: &mut Call<'_>, collection: &str) -> Option<Result<Bson, EngineError>> {
    let first = call.arg(0).cloned();
    let reply = match call.request.method.as_str() {
        "createSearchIndex" => {
            let index = search_index_description(&call.args);
            search_created(call, collection, vec![index]).await.map(first_or_null)
        }
        "createSearchIndexes" => {
            let indexes = documents(first.as_ref());
            search_created(call, collection, indexes).await.map(Bson::Array)
        }
        "updateSearchIndex" => {
            let command = doc! {
                "updateSearchIndex": collection,
                "name": first.unwrap_or(Bson::Null),
                "definition": document(call.arg(1)),
            };
            call.command(command, None).await.map(|_| Bson::Null)
        }
        "dropSearchIndex" => {
            let command = doc! { "dropSearchIndex": collection, "name": first.unwrap_or(Bson::Null) };
            call.command(command, None).await.map(|_| Bson::Null)
        }
        "getSearchIndexes" => {
            let stage = match first {
                Some(Bson::String(name)) => doc! { "name": name },
                _ => Document::new(),
            };
            let command = doc! { "aggregate": collection, "pipeline": [{ "$listSearchIndexes": stage }], "cursor": {} };
            match call.read_criteria(&Document::new()) {
                Ok(criteria) => call.documents(command, criteria).await.map(array_of),
                Err(error) => Err(error),
            }
        }
        _ => return None,
    };
    Some(reply)
}

/// Carries out one of these methods on the request's collection; none when the method is not one of them.
pub(crate) async fn index_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    let collection = call.collection()?.to_owned();
    let first = call.arg(0).cloned();
    let second = call.arg(1).cloned();
    let reply = match call.request.method.as_str() {
        "createIndex" => {
            created(call, &collection, vec![document(first.as_ref())], second.as_ref()).await.map(first_or_null)
        }
        "createIndexes" => match indexes_given(first.as_ref()) {
            Ok(given) => created(call, &collection, given, second.as_ref()).await.map(Bson::Array),
            Err(error) => Err(error),
        },
        // A name or a key pattern, as mongosh takes it.
        "dropIndex" => call
            .command(doc! { "dropIndexes": &collection, "index": first.unwrap_or(Bson::Null) }, None)
            .await
            .map(|reply| Bson::Document(promoted_document(reply))),
        // No argument drops every index but `_id_`; a name, a key pattern or an array of names drops those.
        "dropIndexes" => call
            .command(doc! { "dropIndexes": &collection, "index": first.filter(|index| !matches!(index, Bson::Null)).unwrap_or_else(|| Bson::from("*")) }, None)
            .await
            .map(|reply| Bson::Document(promoted_document(reply))),
        _ => return search_index_method(call, &collection).await,
    };
    Some(reply)
}
