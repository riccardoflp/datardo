//! Ported from `src/features/backup/types.ts`
//! What the cards of the backup area share: the formats of a backup, the collections of an archive and of a backup
//! folder, the limits that files from outside are read with (R14.4), and the reading of arguments and replies.

use datardo_shared::feature::EngineStep;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, serialize_js_number};
use datardo_shared::state::{JsNumber, Record};
use serde::{Deserialize, Serialize};

pub use crate::chart::types::{JsonDocument, is_json_document};
pub use datardo_shared::state::tasks::BackupFormat;

/// A collection of an archive, from its list of collections: its metadata as canonical Extended JSON, so that an
/// `Int64` in a view's pipeline stays an `Int64`, and its type (`collection`, `view`, `timeseries`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ArchiveCollection {
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// Its metadata.
    pub metadata: JsonDocument,
    /// Its type.
    #[serde(rename = "type")]
    pub type_: String,
}

/// What reading an archive gives after its list: a document of a collection, byte for byte, or the end of one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ArchiveItem {
    /// A document, as stored.
    Document {
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The document's bytes.
        bytes: Bytes,
    },
    /// The end of a collection, its checksum checked.
    End {
        /// The database.
        database: String,
        /// The collection.
        collection: String,
    },
}

/// One collection of a backup: in a folder, the names of its files and the size of its documents' file; in an archive,
/// its metadata, with its type.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BackupCollection {
    /// Its name.
    pub name: String,
    /// `<name>.bson` or `<name>.bson.gz`, in the folder of its database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bson: Option<String>,
    /// `<name>.metadata.json` or `<name>.metadata.json.gz`, in the folder of its database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<String>,
    /// The metadata of a collection of an archive, its `type` included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<JsonDocument>,
    /// The bytes of its documents' file, as stored (compressed when it is gzipped); 0 in an archive.
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
}

/// One database of a backup: its name, the folder that holds its files (none in an archive), its collections.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BackupDatabase {
    /// Its name.
    pub name: String,
    /// The folder of its files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Its collections.
    pub collections: Vec<BackupCollection>,
}

/// A collection, view or time series collection to back up, as `listCollections` describes it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CollectionInfo {
    /// Its name.
    pub name: String,
    /// `collection`, `view` or `timeseries`.
    #[serde(rename = "type")]
    pub type_: String,
    /// Its options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<JsonDocument>,
    /// The collection's UUID, in hexadecimal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
}

/// A document of an archive or a `.bson` file larger than this is not BSON: above the 16 MB limit, with room.
pub const LARGEST_DOCUMENT: usize = 48 * 1024 * 1024;

/// How deep the metadata of a collection may nest before it is refused as damaged (R14.4; Datardo's choice).
pub const DEEPEST_METADATA: u32 = 200;

/// The databases a backup of a whole connection leaves out.
pub const SYSTEM_DATABASES: [&str; 3] = ["admin", "local", "config"];

/// The documents a batch holds, for the progress and for a restore's inserts.
pub const BATCH_DOCUMENTS: u64 = 1000;

/// The most bytes of documents a batch of a restore holds.
pub const BATCH_BYTES: u64 = 8 * 1024 * 1024;

/// The kind of a collection: its type, `collection` when it has none.
#[must_use]
pub fn type_of(meta: Option<&JsonDocument>) -> String {
    match meta.and_then(|meta| meta.get("type")) {
        Some(Json::String(type_)) if !type_.is_empty() => type_.clone(),
        _ => "collection".to_owned(),
    }
}

/// How deep a value nests: 0 for a scalar, 1 for a document of scalars. Stops counting past `most`.
#[must_use]
pub fn nesting(value: &Json, most: u32) -> u32 {
    let items: Vec<&Json> = match value {
        Json::Array(items) => items.iter().collect(),
        Json::Object(fields) => fields.values().collect(),
        _ => return 0,
    };
    if most == 0 {
        return 1;
    }
    1 + items.into_iter().map(|item| nesting(item, most - 1)).max().unwrap_or(0)
}

/// A text field of a value of the state or of an answer, or `None`.
#[must_use]
pub fn text_of(value: Option<&Json>) -> Option<String> {
    value.and_then(Json::as_str).map(str::to_owned)
}

/// The texts of a list answered by a pick-many question.
#[must_use]
pub fn texts_of(value: Option<&Json>) -> Option<Vec<String>> {
    value.and_then(Json::as_array).map(|items| items.iter().filter_map(Json::as_str).map(str::to_owned).collect())
}

/// A database a backup saves, with its collections.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DatabaseCollections {
    /// The database.
    pub database: String,
    /// Its collections.
    pub collections: Vec<CollectionInfo>,
}

/// What a backup saves: databases, each with its collections.
pub type BackupChoice = Vec<DatabaseCollections>;

/// The indexes and the estimated number of documents of each collection, by `<database>.<collection>`.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct BackupDetails {
    /// The indexes of each collection.
    pub indexes: Record<Vec<JsonDocument>>,
    /// The estimated documents of each collection.
    pub counts: Record<JsNumber>,
}

/// The key of a collection in [`BackupDetails`].
#[must_use]
pub fn namespace_of(database: &str, collection: &str) -> String {
    format!("{database}.{collection}")
}

/// Where the documents of an insert step come from while the plan runs, when they are too many to be in the plan: the
/// step is sent with an empty list, which the runner fills batch by batch from its feed, checking for **Cancel**
/// between batches. A runner that does not know feeds sends the empty list, which the server refuses: nothing is
/// written. The steps fed from the same archive are fed in one pass over the file, since its collections may alternate.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DocumentsFeed {
    /// The documents of a collection of an archive, as stored.
    Archive {
        /// The archive.
        path: String,
        /// The database.
        database: String,
        /// The collection.
        collection: String,
    },
    /// The documents of a `.bson` or `.bson.gz` file, as stored.
    Bson {
        /// The file.
        path: String,
    },
    /// The documents of a collection matching a filter, read with every value in its BSON type.
    Query {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The filter.
        filter: Json,
    },
    /// Generated documents (`transfer.generate-values`), from the analysis and the options, in order.
    Generated {
        /// The analysis.
        analysis: Json,
        /// The options.
        options: Json,
        /// How many.
        count: u64,
    },
    /// Documents the plan holds already, as canonical Extended JSON: those of an import file, read and parsed.
    Documents {
        /// The documents.
        documents: Vec<Json>,
    },
}

/// How a feed is cut into batches: at most so many documents, and at most so many bytes when it says so.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FeedBatches {
    /// The most documents of a batch.
    pub documents: u64,
    /// The most bytes of a batch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

/// What the work in progress says while a feed is inserted (`runner.progress`): its title, and the documents done of
/// `total` in `unit`, or without a total, *\<database\>.\<collection\>: \<n\> documents*.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FedWork {
    /// Its title.
    pub title: String,
    /// The documents in all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// What is counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// The documents of `total` that the plan's earlier steps insert: an import cut into steps of 1,000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<u64>,
}

/// An insert step whose documents come from a feed: an engine step (`kind: "engine"`) with the fields of its feed.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FedStep {
    /// The engine step.
    #[serde(flatten)]
    pub step: EngineStep,
    /// Where its documents come from.
    pub feed: DocumentsFeed,
    /// How they are cut into batches.
    pub batches: FeedBatches,
    /// What the work in progress says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<FedWork>,
}

/// What the documents of one fed step did, as the runner counted them batch by batch.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FedStepTotals {
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The documents the feed gave.
    pub read: u64,
    /// The documents inserted.
    pub inserted: u64,
    /// Refused because their `_id` already existed (E11000 on `_id`).
    pub duplicates: u64,
    /// Refused for any other reason.
    pub failed: u64,
    /// The message of the first document refused, duplicates included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_error: Option<String>,
    /// The message of the first document refused for another reason than its `_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_other_error: Option<String>,
}

/// An index of a fed plan that failed: its name, the collection, the error.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FailedIndex {
    /// The index.
    pub index: String,
    /// The collection it is on.
    pub on: String,
    /// The error.
    pub error: String,
}

/// The indexes a fed plan created, and those that failed.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct FedIndexes {
    /// How many were created.
    pub created: u64,
    /// Those that failed.
    pub failed: Vec<FailedIndex>,
}

/// How a fed plan ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum FedEnd {
    Done,
    Cancelled,
    Failed,
}

/// What the runner counted of a plan with fed steps, for the message that ends it: the steps' documents, the indexes
/// created and those that failed (`<name>: <error>`), how it ended, the operations recorded in the undo history and why
/// it could not be recorded when it could not.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FedTotals {
    /// How long it took.
    #[serde(serialize_with = "serialize_js_number")]
    pub milliseconds: f64,
    /// The totals of each fed step.
    pub steps: Vec<FedStepTotals>,
    /// The indexes.
    pub indexes: FedIndexes,
    /// How it ended.
    pub ended: FedEnd,
    /// The error it ended with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The operations recorded in the undo history.
    pub recorded: u64,
    /// Why it could not be recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_recorded: Option<String>,
}

/// Whether a step's documents come from a feed: an engine step, as JSON, with a `feed`. The steps of the Rust core
/// have no place for a feed (`datardo_shared::feature::Step`), so a fed step is told by its JSON.
#[must_use]
pub fn is_fed_step(step: &Json) -> bool {
    step.get("kind").and_then(Json::as_str) == Some("engine") && step.get("feed").is_some()
}
