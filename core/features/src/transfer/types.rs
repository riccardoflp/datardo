//! Ported from `src/features/transfer/types.ts`
//! What the cards of the transfer area share: a collection on a connection, the steps that create a collection, insert
//! documents and build indexes (also those of a restore, `backup.restore`), and the reading of answers.

use super::text::undo_text;
use crate::backup::types::{DocumentsFeed, FedStep, FedWork, FeedBatches};
use crate::runner::step_text::{StepToWrite, step_text};
use crate::settings::read::setting;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, EngineStep, Failure, OnFailure, Step, Undo};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};

pub use crate::backup::types::JsonDocument;

/// A collection on a connection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Namespace {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// The options of a collection that a copy and a restore create it with (Mongoster's `COPIED_OPTIONS`).
pub const COPIED_OPTION_NAMES: [&str; 11] = [
    "validator",
    "validationLevel",
    "validationAction",
    "capped",
    "size",
    "max",
    "collation",
    "timeseries",
    "expireAfterSeconds",
    "clusteredIndex",
    "changeStreamPreAndPostImages",
];

/// The documents an insert step writes at once.
pub const BATCH_SIZE: usize = 1000;

/// Of a collection's options, only those a copy keeps, in their order.
#[must_use]
pub fn copied_options(options: Option<&JsonDocument>) -> JsonDocument {
    options
        .map(|options| {
            datardo_shared::js::js_entries(options)
                .into_iter()
                .filter(|(name, _)| COPIED_OPTION_NAMES.contains(&name.as_str()))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// A call of a write step: the method, its arguments, and whether it is a method of the database.
#[derive(Clone, PartialEq, Debug)]
pub struct WriteCall {
    /// The method.
    pub method: String,
    /// Its arguments.
    pub arguments: Vec<Json>,
    /// Whether it is called on the database rather than on the collection.
    pub on_database: bool,
}

impl WriteCall {
    /// A method of the collection.
    #[must_use]
    pub fn on_collection(method: &str, arguments: Vec<Json>) -> Self {
        Self { method: method.to_owned(), arguments, on_database: false }
    }
}

/// A write to a collection, its text written as `runner.step-text` writes it for the plan's target.
#[must_use]
pub fn write_step(on: &Namespace, call: WriteCall, target: &Target, on_failure: Option<OnFailure>) -> EngineStep {
    let request = EngineRequest::Mongodb(MongoRequest {
        database: on.database.clone(),
        collection: if call.on_database { None } else { Some(on.collection.clone()) },
        method: call.method,
        arguments: call.arguments,
        limit: None,
        time_limit_ms: None,
        session: None,
    });
    let text = step_text(StepToWrite::Engine(&request), Some(target));
    EngineStep { text, on_failure, group: None, connection: on.connection.clone(), request, writes: true }
}

/// `db.<collection>.drop()`.
#[must_use]
pub fn drop_step(on: &Namespace, target: &Target) -> EngineStep {
    write_step(on, WriteCall::on_collection("drop", Vec::new()), target, None)
}

/// `db.createCollection("<collection>", <options>)`.
#[must_use]
pub fn create_collection_step(on: &Namespace, options: JsonDocument, target: &Target) -> EngineStep {
    let call = WriteCall {
        method: "createCollection".to_owned(),
        arguments: vec![Json::String(on.collection.clone()), Json::Object(options)],
        on_database: true,
    };
    write_step(on, call, target, None)
}

/// The options a view is created with: `viewOn`, `pipeline`, and its `collation` when it has one.
#[must_use]
pub fn view_options(options: Option<&JsonDocument>) -> JsonDocument {
    let field = |name: &str| options.and_then(|options| options.get(name));
    let mut view = JsonDocument::new();
    view.insert("viewOn".to_owned(), field("viewOn").cloned().unwrap_or_else(|| Json::String(String::new())));
    view.insert("pipeline".to_owned(), field("pipeline").cloned().unwrap_or_else(|| Json::Array(Vec::new())));
    if let Some(collation) = field("collation") {
        view.insert("collation".to_owned(), collation.clone());
    }
    view
}

/// The method of a fed step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FedMethod {
    /// `insertMany`.
    InsertMany,
    /// `bulkWrite`.
    BulkWrite,
}

impl FedMethod {
    /// The method's name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::InsertMany => "insertMany",
            Self::BulkWrite => "bulkWrite",
        }
    }
}

/// What a fed step inserts: the method with its options, where its documents come from as its text says it, and its
/// feed.
#[derive(Clone, PartialEq, Debug)]
pub struct Fed {
    /// The method.
    pub method: FedMethod,
    /// Its options.
    pub options: JsonDocument,
    /// Where the documents come from, as the text says it: `documents of orders.bson`.
    pub from: String,
    /// The feed.
    pub feed: DocumentsFeed,
}

/// An insert whose documents come from a feed, batch by batch: `insertMany` with the options given, or for
/// `bulkWrite` a `replaceOne` by `_id` with `upsert` for each document (an `insertOne` for one without `_id`). The text
/// says where the documents come from: `db.orders.insertMany([<documents of orders.bson>], { ordered: false })`.
#[must_use]
pub fn fed_step(on: &Namespace, fed: Fed, target: &Target, work: Option<FedWork>) -> FedStep {
    let method = fed.method.name();
    let call = WriteCall::on_collection(method, vec![Json::Array(Vec::new()), Json::Object(fed.options)]);
    let mut step = write_step(on, call, target, None);
    step.text = step.text.replace(&format!(".{method}([]"), &format!(".{method}([<{}>]", fed.from));
    FedStep { step, feed: fed.feed, batches: FeedBatches { documents: BATCH_SIZE as u64, bytes: None }, work }
}

/// A fed step as a step of a plan. The steps of the Rust core have no place yet for a feed
/// (`datardo_shared::feature::EngineStep` has no `feed`, `batches` or `work`): until they have, the step is its engine
/// step, and its feed is left out.
#[must_use]
pub fn fed_plan_step(step: FedStep) -> Step {
    Step::Engine(step.step)
}

/// Whether an index is one a copy creates: not `_id_`, not a clustered one.
fn is_created(index: &JsonDocument) -> bool {
    index.get("name").and_then(Json::as_str) != Some("_id_") && !index.contains_key("clustered")
}

/// `db.<collection>.createIndexes([<index>])` for each index except `_id_` and a clustered one, without its `v` and
/// `ns`; an index that fails is said in the result, and the others are still created.
#[must_use]
pub fn index_steps(on: &Namespace, indexes: &[JsonDocument], target: &Target) -> Vec<EngineStep> {
    indexes
        .iter()
        .filter(|index| is_created(index))
        .map(|index| {
            let kept: JsonObject = datardo_shared::js::js_entries(index)
                .into_iter()
                .filter(|(name, _)| name.as_str() != "v" && name.as_str() != "ns")
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect();
            let call = WriteCall::on_collection("createIndexes", vec![Json::Array(vec![Json::Object(kept)])]);
            write_step(on, call, target, Some(OnFailure::GoOn))
        })
        .collect()
}

/// The number of indexes besides `_id_` (and a clustered one).
#[must_use]
pub fn index_count(indexes: &[JsonDocument]) -> usize {
    indexes.iter().filter(|index| is_created(index)).count()
}

/// What the undo history keeps of a write that inserts or replaces documents in batches.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BatchKind {
    /// The `_id`s the steps insert, each kept as *did not exist*.
    #[default]
    Inserted,
    /// Also the documents each batch replaces, as they were, read before the batch by their `_id`s.
    Replaced,
}

/// What the undo history keeps of a write that inserts or replaces documents in batches (`undo.record`): the
/// collection, and the operation's title.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BatchKeeps {
    /// What is kept.
    pub kind: BatchKind,
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The operation's title.
    pub title: String,
}

/// The undo of a write of `count` documents, as `undo.note` decides it: kept when the undo history is on, the
/// connection keeps it, and `count` is within `datardo.undo.maxDocumentsPerOperation`; otherwise why it is not.
///
/// # Errors
/// When a setting is not declared, which the schema rules out.
pub fn insert_undo(
    context: &Context,
    connection: &ConnectionView,
    count: usize,
    on: &Namespace,
    title: &str,
    kind: Option<BatchKind>,
) -> Result<Undo, Failure> {
    let enabled = setting(&context.state.settings, "datardo.undo.enabled")?.as_bool().unwrap_or(false);
    if !enabled || !connection.saved.keeps_undo || connection.saved.read_only {
        return Ok(Undo::Cannot { cannot: undo_text::OFF.to_owned() });
    }
    let most = setting(&context.state.settings, "datardo.undo.maxDocumentsPerOperation")?.as_number().unwrap_or(0.0);
    if count as f64 > most {
        return Ok(Undo::Cannot { cannot: undo_text::over_limit(most) });
    }
    let kept = BatchKeeps {
        kind: kind.unwrap_or_default(),
        connection: on.connection.clone(),
        database: on.database.clone(),
        collection: on.collection.clone(),
        title: title.to_owned(),
    };
    Ok(Undo::Keeps { keeps: datardo_shared::json::to_json(&kept) })
}

/// A text answer, trimmed; empty when there is none.
#[must_use]
pub fn answer_text(value: Option<&Json>) -> String {
    value.and_then(Json::as_str).map(|text| datardo_shared::js::js_trim(text).to_owned()).unwrap_or_default()
}

/// The keys of Extended JSON's type wrappers, `{ $oid: … }` and the others.
pub const WRAPPER_KEYS: [&str; 16] = [
    "$oid",
    "$date",
    "$numberLong",
    "$numberDecimal",
    "$numberInt",
    "$numberDouble",
    "$binary",
    "$uuid",
    "$regularExpression",
    "$timestamp",
    "$minKey",
    "$maxKey",
    "$symbol",
    "$code",
    "$undefined",
    "$dbPointer",
];

/// An object that is not an array.
#[must_use]
pub fn is_plain_object(value: &Json) -> bool {
    value.is_object()
}

/// A type wrapper of Extended JSON, `{ $oid: "…" }`, as opposed to a sub-document or an operator.
#[must_use]
pub fn is_wrapper(value: &Json) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let keys = datardo_shared::js::js_keys(object);
    keys.first().is_some_and(|first| {
        WRAPPER_KEYS.contains(&first.as_str()) && (keys.len() == 1 || first.as_str() == "$code")
    })
}

/// A sub-document: an object that is not a type wrapper.
#[must_use]
pub fn is_subdocument(value: &Json) -> bool {
    is_plain_object(value) && !is_wrapper(value)
}
