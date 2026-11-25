//! The methods of a database, and of the connection, that a request names without a collection, as mongosh names
//! them and with mongosh's replies: `createCollection` and `createView` the server's reply, `dropDatabase` it with
//! `dropped`, `getCollectionInfos` and `getCollectionNames` what `listCollections` gives, `stats` the command
//! `dbStats`, and the commands of the admin database `serverStatus`, `hostInfo`, `currentOp`, `version` (from
//! `buildInfo`), `getDBNames` and `getDBs` (from `listDatabases`). Ported from
//! `src/engines/mongodb/database-methods.ts`.

use crate::error::EngineError;
use crate::mongodb::call::{Call, array_of};
use crate::mongodb::commands::list_collections_command;
use crate::mongodb::ejson::promoted_document;
use crate::mongodb::forms::{document, documents, plain_number};
use bson::{Bson, Document, doc};

fn name_of(value: Option<&Bson>, method: &str) -> Result<String, EngineError> {
    match value {
        Some(Bson::String(name)) if !name.is_empty() => Ok(name.clone()),
        _ => Err(EngineError::new(format!("{method} takes the name of the collection."))),
    }
}

/// `createCollection(name, options)` and `createView(name, viewOn, pipeline, options)`, as the command `create`.
async fn create(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    let method = call.request.method.clone();
    let name = name_of(call.arg(0), &method)?;
    let mut command = doc! { "create": name };
    if method == "createView" {
        let mut options = document(call.arg(3));
        options.insert("viewOn", name_of(call.arg(1), "createView")?);
        options.insert("pipeline", documents(call.arg(2)));
        command.extend(options);
    } else {
        command.extend(document(call.arg(1)));
    }
    call.command(command, None).await.map(|reply| Bson::Document(promoted_document(reply)))
}

async fn admin(call: &mut Call<'_>, command: Document) -> Result<Document, EngineError> {
    let admin = call.client.database("admin");
    call.command_on(&admin, command, None).await
}

/// The names of what a reply lists, sorted.
fn names(listed: Option<&Bson>) -> Bson {
    let mut names: Vec<String> = documents(listed)
        .iter()
        .map(|each| match each.get("name") {
            Some(Bson::String(name)) => name.clone(),
            Some(other) => other.to_string(),
            None => "undefined".to_owned(),
        })
        .collect();
    names.sort();
    Bson::Array(names.into_iter().map(Bson::String).collect())
}

/// The methods of the connection, on the admin database; none when the method is not one of them.
async fn connection_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    let first = call.arg(0).cloned();
    let reply = match call.request.method.as_str() {
        "serverStatus" => {
            let mut command = doc! { "serverStatus": 1 };
            command.extend(document(first.as_ref()));
            admin(call, command).await.map(|reply| Bson::Document(promoted_document(reply)))
        }
        "hostInfo" => admin(call, doc! { "hostInfo": 1 }).await.map(|reply| Bson::Document(promoted_document(reply))),
        "currentOp" => {
            // `currentOp(true)` lists idle connections and system operations too, as `$all`.
            let mut command = doc! { "currentOp": 1 };
            match first {
                Some(Bson::Boolean(true)) => {
                    command.insert("$all", true);
                }
                other => command.extend(document(other.as_ref())),
            }
            admin(call, command).await.map(|reply| Bson::Document(promoted_document(reply)))
        }
        "version" => admin(call, doc! { "buildInfo": 1 }).await.map(|reply| match reply.get("version") {
            Some(Bson::String(version)) => Bson::String(version.clone()),
            Some(other) => Bson::String(other.to_string()),
            None => Bson::String("undefined".to_owned()),
        }),
        "getDBNames" => {
            admin(call, doc! { "listDatabases": 1, "nameOnly": true }).await.map(|reply| names(reply.get("databases")))
        }
        "getDBs" => {
            let mut command = doc! { "listDatabases": 1 };
            command.extend(document(first.as_ref()));
            admin(call, command).await.map(|reply| Bson::Document(promoted_document(reply)))
        }
        _ => return None,
    };
    Some(reply)
}

/// Carries out one of these methods on the request's database; none when the method is not one of them.
pub(crate) async fn database_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    if call.collection().is_some() {
        return None;
    }
    let reply = match call.request.method.as_str() {
        "createCollection" | "createView" => create(call).await,
        "dropDatabase" => match call.command(doc! { "dropDatabase": 1 }, None).await {
            Ok(reply) => {
                let mut reply = promoted_document(reply);
                reply.insert("dropped", call.request.database.clone());
                Ok(Bson::Document(reply))
            }
            Err(error) => Err(error),
        },
        "getCollectionInfos" => {
            let options = document(call.arg(1));
            let command = list_collections_command(document(call.arg(0)), &options);
            match call.read_criteria(&options) {
                Ok(criteria) => call.documents(command, criteria).await.map(array_of),
                Err(error) => Err(error),
            }
        }
        "getCollectionNames" => {
            let command = list_collections_command(Document::new(), &doc! { "nameOnly": true });
            match call.read_criteria(&Document::new()) {
                Ok(criteria) => call.documents(command, criteria).await.map(|listed| names(Some(&array_of(listed)))),
                Err(error) => Err(error),
            }
        }
        "stats" => {
            let mut command = doc! { "dbStats": 1 };
            match plain_number(call.arg(0)) {
                Some(_) => {
                    command.insert("scale", call.arg(0).cloned().unwrap_or(Bson::Null));
                }
                None => command.extend(document(call.arg(0))),
            }
            call.command(command, None).await.map(|reply| Bson::Document(promoted_document(reply)))
        }
        _ => return connection_method(call).await,
    };
    Some(reply)
}
