//! The steps whose documents come from a feed (`DocumentsFeed`, `FeedBatches`, `FedWork`, `FedStep`, `FedTotals` of
//! `src/features/backup/types.ts`): what such a step carries, which the runner reads batch by batch while the plan
//! runs, and what the runner counts of a plan with fed steps for the message that ends it. Here so that
//! [`EngineStep`](crate::feature::EngineStep) can carry its feed, and the runner and its ports can read it.

use crate::feature::{EngineStep, Step};
use crate::ids::ConnectionId;
use crate::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};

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

/// What an insert step whose documents come from a feed carries beside the fields of an engine step: the feed, how it
/// is cut into batches, and what the work in progress says (`FedStep` in TypeScript, an `EngineStep` with these
/// fields). It is flattened into [`EngineStep`], so that a fed step crosses as the TypeScript wrote it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct StepFeed {
    /// Where its documents come from.
    pub feed: DocumentsFeed,
    /// How they are cut into batches.
    pub batches: FeedBatches,
    /// What the work in progress says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<FedWork>,
    /// The step fails when a document is refused for another reason than its `_id`, so that what follows it in its
    /// group (the drop of the source of a move, `transfer.move`) runs only when every document was written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
}

/// A group of steps that failed while the plan went on (D31): its title, and the error of its step that failed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FailedGroup {
    /// The group's title.
    pub group: String,
    /// The error.
    pub error: String,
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
    /// The groups of steps that failed while the plan went on, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed_groups: Vec<FailedGroup>,
}

/// The engine step and its feed, when a step's documents come from a feed.
#[must_use]
pub fn fed_step(step: &Step) -> Option<(&EngineStep, &StepFeed)> {
    match step {
        Step::Engine(engine) => engine.fed.as_deref().map(|fed| (engine, fed)),
        _ => None,
    }
}

/// Whether a step's documents come from a feed.
#[must_use]
pub fn is_fed_step(step: &Step) -> bool {
    fed_step(step).is_some()
}
