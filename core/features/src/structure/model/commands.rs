//! Ported from `src/features/structure/model/commands.ts`
//! Each operation of a difference twice: as the script writes it (`structure.script`, rule 7), in mongosh syntax with
//! the helpers of mongosh (`db.getCollection("orders").createIndex({ status: 1 })`), and as the command the engine
//! runs, a `runCommand` of the right database (`{ createIndexes: "orders", indexes: [ … ] }`). `structure.apply`
//! sends the second with the first as its text, so that the confirmation and the Log show what the script shows.

use super::index_change::{create_options, default_index_name};
use super::values::{spread, without};
use crate::query::format::{Layout, formatted_value};
use crate::query::mongosh::ejson::json_quoted;
use crate::structure::types::{IndexDefinition, StructureOperation};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::json::{Json, JsonObject};

/// The width a value of a command keeps on one line before it is laid out on several (Mongoster's).
const COMMAND_WIDTH: usize = 70;

/// How long a step of `structure.apply` may take on the server, in milliseconds (Datardo's choice, R9.2).
pub const APPLY_TIME_LIMIT_MS: u64 = 600_000;

fn shell(value: &Json) -> String {
    formatted_value(value, Layout::Pretty, Some(COMMAND_WIDTH))
}

fn one_line(value: &Json) -> String {
    formatted_value(value, Layout::OneLine, None)
}

fn collection(name: &str) -> String {
    format!("db.getCollection({})", json_quoted(name))
}

/// An object of one field followed by the fields of `rest`: `{ collMod: "orders", ...changes }`.
fn command_object(name: &str, value: Json, rest: &JsonObject) -> Json {
    let mut first = JsonObject::new();
    first.insert(name.to_owned(), value);
    Json::Object(spread(first, rest))
}

/// The name of an operation, as its `type` says it: `createIndex`, `collMod`.
#[must_use]
pub fn operation_type(operation: &StructureOperation) -> &'static str {
    match operation {
        StructureOperation::CreateCollection { .. } => "createCollection",
        StructureOperation::CollMod { .. } => "collMod",
        StructureOperation::ConvertToCapped { .. } => "convertToCapped",
        StructureOperation::Drop { .. } => "drop",
        StructureOperation::CreateIndex { .. } => "createIndex",
        StructureOperation::DropIndex { .. } => "dropIndex",
        StructureOperation::CreateSearchIndex { .. } => "createSearchIndex",
        StructureOperation::UpdateSearchIndex { .. } => "updateSearchIndex",
        StructureOperation::DropSearchIndex { .. } => "dropSearchIndex",
        StructureOperation::ShardCollection { .. } => "shardCollection",
    }
}

fn create_text(name: &str, options: &JsonObject) -> String {
    if let Some(Json::String(view_on)) = options.get("viewOn") {
        let rest = without(options, &["viewOn", "pipeline"]);
        let pipeline = options.get("pipeline").filter(|pipeline| !pipeline.is_null()).cloned();
        let mut args =
            vec![json_quoted(name), json_quoted(view_on), shell(&pipeline.unwrap_or(Json::Array(Vec::new())))];
        if !rest.is_empty() {
            args.push(shell(&Json::Object(rest)));
        }
        return format!("db.createView({})", args.join(", "));
    }
    let options_text =
        if options.is_empty() { String::new() } else { format!(", {}", shell(&Json::Object(options.clone()))) };
    format!("db.createCollection({}{options_text})", json_quoted(name))
}

fn search_text(collection_name: &str, name: &str, search_type: &str, definition: &JsonObject) -> String {
    let vector = if search_type == "vectorSearch" { ", \"vectorSearch\"" } else { "" };
    format!(
        "{}.createSearchIndex({}{vector}, {})",
        collection(collection_name),
        json_quoted(name),
        shell(&Json::Object(definition.clone()))
    )
}

fn index_text(collection_name: &str, keys: &JsonObject, given: &JsonObject) -> String {
    let name = match given.get("name") {
        Some(Json::String(name)) => name.clone(),
        _ => default_index_name(keys),
    };
    let options = create_options(&IndexDefinition { name, keys: keys.clone(), options: without(given, &["name"]) });
    let mut args = vec![shell(&Json::Object(keys.clone()))];
    if !options.is_empty() {
        args.push(shell(&Json::Object(options)));
    }
    format!("{}.createIndex({})", collection(collection_name), args.join(", "))
}

fn shard_key_command(collection_name: &str, key: &JsonObject, unique: Option<bool>, database: &str) -> Json {
    let mut command = JsonObject::new();
    command.insert("shardCollection".to_owned(), Json::from(format!("{database}.{collection_name}")));
    command.insert("key".to_owned(), Json::Object(key.clone()));
    if unique == Some(true) {
        command.insert("unique".to_owned(), Json::Bool(true));
    }
    Json::Object(command)
}

/// The mongosh command of an operation on the right database `database`, as the script writes it, without `;`.
#[must_use]
pub fn command_text(operation: &StructureOperation, database: &str) -> String {
    match operation {
        StructureOperation::CreateCollection { collection: name, options } => create_text(name, options),
        StructureOperation::CollMod { collection: name, changes } => {
            format!("db.runCommand({})", shell(&command_object("collMod", Json::from(name.clone()), changes)))
        }
        StructureOperation::ConvertToCapped { collection: name, size } => {
            let mut command = JsonObject::new();
            command.insert("convertToCapped".to_owned(), Json::from(name.clone()));
            command.insert("size".to_owned(), size.clone());
            format!("db.runCommand({})", one_line(&Json::Object(command)))
        }
        StructureOperation::Drop { collection: name, .. } => format!("{}.drop()", collection(name)),
        StructureOperation::CreateIndex { collection: name, keys, options } => index_text(name, keys, options),
        StructureOperation::DropIndex { collection: name, name: index } => {
            format!("{}.dropIndex({})", collection(name), json_quoted(index))
        }
        StructureOperation::CreateSearchIndex { collection: name, name: index, search_type, definition } => {
            search_text(name, index, search_type, definition)
        }
        StructureOperation::UpdateSearchIndex { collection: name, name: index, definition } => format!(
            "{}.updateSearchIndex({}, {})",
            collection(name),
            json_quoted(index),
            shell(&Json::Object(definition.clone()))
        ),
        StructureOperation::DropSearchIndex { collection: name, name: index } => {
            format!("{}.dropSearchIndex({})", collection(name), json_quoted(index))
        }
        StructureOperation::ShardCollection { collection: name, key, unique } => {
            format!("db.adminCommand({})", one_line(&shard_key_command(name, key, *unique, database)))
        }
    }
}

fn object(entries: Vec<(&str, Json)>) -> Json {
    Json::Object(entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
}

/// The command the engine runs for an operation, as the document of a `runCommand`.
fn command_document(operation: &StructureOperation, database: &str) -> Json {
    match operation {
        StructureOperation::CreateCollection { collection: name, options } => {
            command_object("create", Json::from(name.clone()), options)
        }
        StructureOperation::CollMod { collection: name, changes } => {
            command_object("collMod", Json::from(name.clone()), changes)
        }
        StructureOperation::ConvertToCapped { collection: name, size } => {
            object(vec![("convertToCapped", Json::from(name.clone())), ("size", size.clone())])
        }
        StructureOperation::Drop { collection: name, .. } => object(vec![("drop", Json::from(name.clone()))]),
        StructureOperation::CreateIndex { collection: name, keys, options } => {
            // `createIndexes` needs the name that `createIndex` of mongosh generates.
            let mut first = JsonObject::new();
            first.insert("key".to_owned(), Json::Object(keys.clone()));
            first.insert("name".to_owned(), Json::from(default_index_name(keys)));
            let index = spread(first, options);
            object(vec![
                ("createIndexes", Json::from(name.clone())),
                ("indexes", Json::Array(vec![Json::Object(index)])),
            ])
        }
        StructureOperation::DropIndex { collection: name, name: index } => {
            object(vec![("dropIndexes", Json::from(name.clone())), ("index", Json::from(index.clone()))])
        }
        StructureOperation::CreateSearchIndex { collection: name, name: index, search_type, definition } => {
            let index = object(vec![
                ("name", Json::from(index.clone())),
                ("type", Json::from(search_type.clone())),
                ("definition", Json::Object(definition.clone())),
            ]);
            object(vec![("createSearchIndexes", Json::from(name.clone())), ("indexes", Json::Array(vec![index]))])
        }
        StructureOperation::UpdateSearchIndex { collection: name, name: index, definition } => object(vec![
            ("updateSearchIndex", Json::from(name.clone())),
            ("name", Json::from(index.clone())),
            ("definition", Json::Object(definition.clone())),
        ]),
        StructureOperation::DropSearchIndex { collection: name, name: index } => {
            object(vec![("dropSearchIndex", Json::from(name.clone())), ("name", Json::from(index.clone()))])
        }
        StructureOperation::ShardCollection { collection: name, key, unique } => {
            shard_key_command(name, key, *unique, database)
        }
    }
}

/// The request of an operation on the right database: a `runCommand`, on `admin` for `shardCollection`.
#[must_use]
pub fn command_request(operation: &StructureOperation, database: &str) -> EngineRequest {
    let on = if matches!(operation, StructureOperation::ShardCollection { .. }) { "admin" } else { database };
    EngineRequest::Mongodb(MongoRequest {
        database: on.to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![command_document(operation, database)],
        limit: None,
        time_limit_ms: Some(APPLY_TIME_LIMIT_MS),
        session: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::testing::{assert_json, case, case_names, differences};

    #[test]
    fn writes_each_operation_as_the_script_and_the_engine_take_it() {
        for name in case_names() {
            let differences = differences(name);
            for (difference, each) in differences.iter().zip(case(name)["each"].as_array().into_iter().flatten()) {
                let operations = difference.steps.iter().filter_map(|step| step.operation.as_ref());
                let expected = each["commands"].as_array().cloned().unwrap_or_default();
                assert_eq!(operations.clone().count(), expected.len(), "{name}");
                for (operation, command) in operations.zip(expected) {
                    assert_eq!(command_text(operation, "shop"), command["text"], "{name}");
                    assert_json(&command_request(operation, "shop"), &command["request"], name);
                }
            }
        }
    }
}
