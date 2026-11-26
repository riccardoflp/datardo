//! Ported from `src/features/index/command.ts`
//! Feature: index.command
//!
//! The command that creates an index or a search index, as text to copy, shown while editing and in the inspector.
//! Values are written in mongosh syntax on one line (`shared/mongosh-value`), as `query.format` writes them.

use crate::index::change_plan::normalized;
use crate::index::types::{IndexDefinition, JsonDocument, SearchIndexType};
use datardo_shared::js::json_quoted;
use datardo_shared::json::Json;
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};

fn collection_call(collection: &str) -> String {
    format!("db.getCollection({})", json_quoted(collection))
}

fn written(document: &JsonDocument) -> String {
    mongosh_value(&Json::Object(document.clone()), WHOLE_VALUE)
}

/// Feature: index.command — `db.getCollection("orders").createIndex({ status: 1 }, { unique: true })`, with the second
/// argument only when the normalized definition has options.
#[must_use]
pub fn index_command(collection: &str, definition: &IndexDefinition) -> String {
    let IndexDefinition { keys, options } = normalized(definition);
    let mut args = vec![written(&keys)];
    if !options.is_empty() {
        args.push(written(&options));
    }
    format!("{}.createIndex({})", collection_call(collection), args.join(", "))
}

/// What the command of a search index is made of; `update` for a change of definition (R6.1: one object).
#[derive(Clone, PartialEq, Debug)]
pub struct SearchCommandInput {
    /// The name.
    pub name: String,
    /// The type.
    pub type_: SearchIndexType,
    /// The definition.
    pub definition: JsonDocument,
    /// Whether it changes the definition of an index.
    pub update: bool,
}

/// Feature: index.command — `createSearchIndex("<name>", <definition>)`, with `"vectorSearch"` before the definition
/// of a vector search index; `updateSearchIndex("<name>", <definition>)` for a change of definition.
#[must_use]
pub fn search_index_command(collection: &str, input: &SearchCommandInput) -> String {
    let call = collection_call(collection);
    let name = json_quoted(&input.name);
    let definition = written(&input.definition);
    if input.update {
        return format!("{call}.updateSearchIndex({name}, {definition})");
    }
    match input.type_ {
        SearchIndexType::VectorSearch => format!("{call}.createSearchIndex({name}, \"vectorSearch\", {definition})"),
        SearchIndexType::Search => format!("{call}.createSearchIndex({name}, {definition})"),
    }
}

#[cfg(test)]
mod tests {
    mod index_command {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::index::change_plan::editable_definition;
        use crate::index::dialog::text_definition;
        use crate::index::testing::recorded_list;
        use crate::index::types::input_of;
        use serde_json::json;

        fn document(value: Json) -> JsonDocument {
            value.as_object().cloned().unwrap_or_default()
        }

        fn index(keys: Json, options: Json) -> IndexDefinition {
            IndexDefinition { keys: document(keys), options: document(options) }
        }

        fn search(name: &str, type_: SearchIndexType, definition: Json, update: bool) -> SearchCommandInput {
            SearchCommandInput { name: name.to_owned(), type_, definition: document(definition), update }
        }

        #[test]
        fn gives_the_command_of_each_input_of_the_examples() {
            assert_eq!(
                index_command("orders", &index(json!({ "status": 1, "createdAt": -1 }), json!({ "unique": true }))),
                "db.getCollection(\"orders\").createIndex({ status: 1, createdAt: -1 }, { unique: true })"
            );
            assert_eq!(
                index_command("orders", &index(json!({ "status": 1 }), json!({ "unique": false, "name": "status_1" }))),
                "db.getCollection(\"orders\").createIndex({ status: 1 })"
            );
            assert_eq!(
                index_command("orders", &index(json!({ "status": 1 }), json!({ "name": "byStatus" }))),
                "db.getCollection(\"orders\").createIndex({ status: 1 }, { name: \"byStatus\" })"
            );
            assert_eq!(
                index_command("my \"odd\" name", &index(json!({ "a": 1 }), json!({}))),
                "db.getCollection(\"my \\\"odd\\\" name\").createIndex({ a: 1 })"
            );
            let dynamic = json!({ "mappings": { "dynamic": true } });
            assert_eq!(
                search_index_command("movies", &search("default", SearchIndexType::Search, dynamic.clone(), false)),
                "db.getCollection(\"movies\").createSearchIndex(\"default\", { mappings: { dynamic: true } })"
            );
            assert_eq!(
                search_index_command(
                    "movies",
                    &search("vector_index", SearchIndexType::VectorSearch, json!({ "fields": [] }), false),
                ),
                "db.getCollection(\"movies\").createSearchIndex(\"vector_index\", \"vectorSearch\", { fields: [] })"
            );
            assert_eq!(
                search_index_command("movies", &search("titles", SearchIndexType::Search, dynamic, true)),
                "db.getCollection(\"movies\").updateSearchIndex(\"titles\", { mappings: { dynamic: true } })"
            );
        }

        #[test]
        fn gives_back_the_same_keys_and_options_when_the_command_is_read_again() {
            for index in recorded_list().indexes {
                let definition = editable_definition(&index.name, &index.key, &index.options);
                let command = index_command("orders", &definition);
                let args =
                    command.split_once("createIndex(").and_then(|(_, rest)| rest.strip_suffix(')')).unwrap_or("");
                assert!(args.starts_with('{'));
                // The keys and options as the command writes them, read back as the dialog's Text reads them.
                let read = text_definition(
                    &input_of("", Json::Object(definition.keys.clone())),
                    &input_of("", Json::Object(definition.options.clone())),
                );
                assert_json(&read, &json!({ "kind": "definition", "definition": definition }));
            }
        }
    }
}
