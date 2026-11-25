//! Ported from `src/features/structure/types.ts`
//! What the cards of the structure area share: the structure of a database as `structure.read` gives it (collections
//! and views with the options that are compared, indexes without `_id_`, search indexes, shard keys), the differences
//! `structure.steps` finds between two of them with the steps that remove each, and the two sides of a comparison.
//!
//! Values are canonical Extended JSON (R5.5): an index key `{ status: 1 }` is `{ status: { $numberInt: "1" } }`. The
//! definitions of indexes and search indexes are this area's own until the Indexes area (M22) gives them a shared
//! home; they carry what `createIndex` and `createSearchIndex` take.

use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

pub use datardo_shared::json::JsonObject;

/// What a collection of the structure is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollectionType {
    /// A collection.
    Collection,
    /// A view.
    View,
    /// A time series.
    Timeseries,
}

/// An index as `createIndex` takes it: its name, its keys (a text index has its fields back) and its options.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct IndexDefinition {
    /// Its name.
    pub name: String,
    /// Its keys.
    pub keys: JsonObject,
    /// The options without the name, those at their default left out.
    pub options: JsonObject,
}

/// A search index: its name, its type (`search` or `vectorSearch`) and its definition.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchIndexDefinition {
    /// Its name.
    pub name: String,
    /// Its type.
    #[serde(rename = "type")]
    pub r#type: String,
    /// Its definition.
    pub definition: JsonObject,
}

/// The shard key of a collection of a sharded cluster.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ShardKey {
    /// The key.
    pub key: JsonObject,
    /// Whether it is unique.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique: Option<bool>,
}

/// One collection, view or time series of a database, as it is compared.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionStructure {
    /// Its name.
    pub name: String,
    /// Its type.
    #[serde(rename = "type")]
    pub r#type: CollectionType,
    /// The options that are compared, defaults left out (`structure.steps`, "What is compared").
    pub options: JsonObject,
    /// Without `_id_`, sorted by name; empty for a view.
    pub indexes: Vec<IndexDefinition>,
    /// Absent when they were not read: a view, a time series, a server without search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_indexes: Option<Vec<SearchIndexDefinition>>,
    /// The shard key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shard_key: Option<ShardKey>,
}

/// Whether the search indexes of a database could be read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchState {
    /// They were read.
    Ok,
    /// The server has no search.
    Unsupported,
    /// Reading them failed.
    Error,
}

/// What a database is made of, as `structure.read` gives it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseStructure {
    /// Its collections.
    pub collections: Vec<CollectionStructure>,
    /// Whether the search indexes could be read.
    pub search: SearchState,
    /// Why the search indexes could not be read, when `search` is `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_error: Option<String>,
    /// Read through a mongos: the shard keys are known.
    pub sharded: bool,
}

/// One thing a step does on the right database.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum StructureOperation {
    /// A view's options hold `viewOn` and `pipeline`.
    #[serde(rename = "createCollection")]
    CreateCollection {
        /// The collection.
        collection: String,
        /// Its options.
        options: JsonObject,
    },
    /// Changes the options of a collection.
    #[serde(rename = "collMod")]
    CollMod {
        /// The collection.
        collection: String,
        /// The changes.
        changes: JsonObject,
    },
    /// Makes a collection capped.
    #[serde(rename = "convertToCapped")]
    ConvertToCapped {
        /// The collection.
        collection: String,
        /// Its size.
        size: Json,
    },
    /// `drops_documents` when what is dropped is, on the right, a collection or a time series (D36).
    #[serde(rename = "drop")]
    Drop {
        /// The collection.
        collection: String,
        /// Whether documents are dropped with it.
        drops_documents: bool,
    },
    /// The options hold the name.
    #[serde(rename = "createIndex")]
    CreateIndex {
        /// The collection.
        collection: String,
        /// The keys.
        keys: JsonObject,
        /// The options.
        options: JsonObject,
    },
    /// Drops an index.
    #[serde(rename = "dropIndex")]
    DropIndex {
        /// The collection.
        collection: String,
        /// The index.
        name: String,
    },
    /// Creates a search index.
    #[serde(rename = "createSearchIndex")]
    CreateSearchIndex {
        /// The collection.
        collection: String,
        /// The index.
        name: String,
        /// Its type.
        search_type: String,
        /// Its definition.
        definition: JsonObject,
    },
    /// Changes a search index.
    #[serde(rename = "updateSearchIndex")]
    UpdateSearchIndex {
        /// The collection.
        collection: String,
        /// The index.
        name: String,
        /// Its definition.
        definition: JsonObject,
    },
    /// Drops a search index.
    #[serde(rename = "dropSearchIndex")]
    DropSearchIndex {
        /// The collection.
        collection: String,
        /// The index.
        name: String,
    },
    /// Shards a collection.
    #[serde(rename = "shardCollection")]
    ShardCollection {
        /// The collection.
        collection: String,
        /// The shard key.
        key: JsonObject,
        /// Whether it is unique.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unique: Option<bool>,
    },
}

/// One step of a difference: a command, or only a note when no command can do it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct StructureStep {
    /// Absent for what no command can do: the script says it in its note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<StructureOperation>,
    /// Drops something or loses data: commented out of the script without drops, applied only when asked.
    pub destructive: bool,
    /// Said above the command in the script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// How a thing of the left database stands against the right one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DifferenceKind {
    /// The same on both sides.
    Same,
    /// Different.
    Different,
    /// Only on the left.
    OnlyLeft,
    /// Only on the right.
    OnlyRight,
}

/// The kinds, in the order of the chips.
pub const DIFFERENCE_KINDS: [DifferenceKind; 4] =
    [DifferenceKind::Same, DifferenceKind::Different, DifferenceKind::OnlyLeft, DifferenceKind::OnlyRight];

/// What a difference is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StructureObject {
    /// A collection.
    Collection,
    /// A view.
    View,
    /// The options of a collection.
    Options,
    /// An index.
    Index,
    /// A search index.
    SearchIndex,
    /// A shard key.
    ShardKey,
}

/// One field of two definitions that differ: its path, and its value on each side that has it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DefinitionField {
    /// Its path.
    pub path: String,
    /// Its value on the left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Json>,
    /// Its value on the right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Json>,
}

/// One row of the comparison: a thing of a collection, how it stands, and what makes the right like the left.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureDifference {
    /// Tells the difference apart in the page and in the arguments of `structure.apply`.
    pub id: String,
    /// The collection.
    pub collection: String,
    /// The collection's type on the left (on the right when it is only there).
    pub collection_type: CollectionType,
    /// What it is about.
    pub object: StructureObject,
    /// The name of the index or search index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// How it stands.
    pub kind: DifferenceKind,
    /// Its summary.
    pub summary: String,
    /// The definition on the left, absent when the left lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Json>,
    /// The definition on the right, absent when the right lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Json>,
    /// What differs, field by field, when both sides have a definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<DefinitionField>>,
    /// The steps that remove it.
    pub steps: Vec<StructureStep>,
    /// For a view created or changed: the collection or view it is on, so that the script creates that one first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_on: Option<String>,
}

/// How many differences of each kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct DifferenceCounts {
    /// The same.
    pub same: u64,
    /// Different.
    pub different: u64,
    /// Only on the left.
    #[serde(rename = "only-left")]
    pub only_left: u64,
    /// Only on the right.
    #[serde(rename = "only-right")]
    pub only_right: u64,
}

/// What `structure.steps` finds.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct StructureComparison {
    /// The differences.
    pub differences: Vec<StructureDifference>,
    /// How many of each kind.
    pub counts: DifferenceCounts,
    /// What was not compared, and why.
    pub notes: Vec<String>,
}

/// One side of a comparison, as the page and the features name it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StructureSide {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
}

/// `Production › shop`: the connection's name (its identifier when it is no longer saved) and the database.
#[must_use]
pub fn side_text(connection_name: &str, database: &str) -> String {
    format!("{connection_name} › {database}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_a_side_and_an_operation_as_the_typescript_does() {
        assert_eq!(side_text("Production", "shop"), "Production › shop");
        let drop = StructureOperation::Drop { collection: "orders".to_owned(), drops_documents: true };
        assert_eq!(
            serde_json::to_value(drop).unwrap_or_default(),
            json!({ "type": "drop", "collection": "orders", "dropsDocuments": true })
        );
        assert_eq!(
            serde_json::to_value(DifferenceCounts { same: 1, ..DifferenceCounts::default() }).unwrap_or_default(),
            json!({ "same": 1, "different": 0, "only-left": 0, "only-right": 0 })
        );
    }
}
