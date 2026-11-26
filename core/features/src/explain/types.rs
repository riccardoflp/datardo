//! Ported from `src/features/explain/types.ts`
//! What the explain area decides from and gives: the explain as the server returns it (canonical Extended JSON), the
//! nodes of the winning plan, the summary of `explain.summary`, and the keys of a suggested index.
//!
//! In these modules *the explain* is what the server returns and *the winning plan* is the plan the server chose; a
//! node is one stage of the winning plan, never a step of the plan of an operation (glossary).

use datardo_shared::js::{serialize_opt_js_number, string_to_number};
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A document of Extended JSON.
pub type JsonDocument = JsonObject;

/// The value as a document of Extended JSON (not an array, not null), when it is one.
#[must_use]
pub fn json_document(value: Option<&Json>) -> Option<&JsonDocument> {
    value.and_then(Json::as_object)
}

/// Whether a value is a document of Extended JSON (not an array, not null).
#[must_use]
pub fn is_json_document(value: Option<&Json>) -> bool {
    json_document(value).is_some()
}

/// One detail of a node, `indexName: "status_1"`: its name and its value as the server gave it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct NodeDetail {
    /// The name of the detail.
    pub name: String,
    /// Its value.
    pub value: Json,
}

/// One stage of the winning plan, with its details, its numbers when the explain has them, and its inputs.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WinningPlanNode {
    /// The name of the stage, `?` without one; `SHARD` for the plan of one shard.
    pub stage: String,
    /// In the order of `explain.summary`'s rule 4 (`shardName` alone for a shard).
    pub details: Vec<NodeDetail>,
    /// Its inputs.
    pub children: Vec<WinningPlanNode>,
    /// `nReturned`.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub returned: Option<f64>,
    /// `keysExamined` (`totalKeysExamined` for a shard).
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub keys_examined: Option<f64>,
    /// `docsExamined` (`totalDocsExamined` for a shard).
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub docs_examined: Option<f64>,
    /// `executionTimeMillisEstimate` (`executionTimeMillis` for a shard).
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub milliseconds: Option<f64>,
}

/// The four numbers of the explain, each absent when the explain does not have it as a number.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainNumbers {
    /// `nReturned`.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub returned: Option<f64>,
    /// `totalKeysExamined`.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub keys_examined: Option<f64>,
    /// `totalDocsExamined`.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub docs_examined: Option<f64>,
    /// `executionTimeMillis`.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub milliseconds: Option<f64>,
}

/// A stage of a pipeline that runs after the query: its name (`$group`) and what the explain gives for it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct StageAfterQuery {
    /// Its name.
    pub name: String,
    /// `nReturned`.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub returned: Option<f64>,
    /// `executionTimeMillisEstimate`.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub milliseconds: Option<f64>,
}

/// What `explain.summary` gives: the tree of the winning plan, the verdict, the numbers, the stages after the query.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainSummary {
    /// The tree of the winning plan; absent when nothing is recognized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<WinningPlanNode>,
    /// The different `indexName` values of the tree, in the order met.
    pub indexes: Vec<String>,
    /// Whether a stage is named `COLLSCAN`.
    pub collscan: bool,
    /// Whether a stage is named `SORT`.
    pub in_memory_sort: bool,
    /// The four numbers.
    pub numbers: ExplainNumbers,
    /// The rejected plans.
    #[serde(serialize_with = "serialize_js_number")]
    pub rejected_plans: f64,
    /// The stages of the pipeline after the query.
    pub stages_after_query: Vec<StageAfterQuery>,
}

/// One key of an index: its field and its direction, 1 or -1.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct IndexKey {
    /// The field.
    pub field: String,
    /// 1 or -1.
    pub direction: i32,
}

/// Each shard's entry of the query planner, by its name as JSON: the statistics do not repeat its logical plan.
pub type PlannerShards = BTreeMap<String, JsonDocument>;

/// A number as the explain gives it: a number of JSON, an `Int32` or a `Double` of canonical Extended JSON. Anything
/// else, a `Long` among them, is not a number here and is left out rather than shown as 0 (`explain.summary`).
#[must_use]
pub fn explain_number(value: Option<&Json>) -> Option<f64> {
    let value = value?;
    if let Some(number) = value.as_f64() {
        return Some(number);
    }
    let document = value.as_object()?;
    let inner = document.get("$numberInt").or_else(|| document.get("$numberDouble"))?.as_str()?;
    if document.len() != 1 {
        return None;
    }
    let number = string_to_number(inner);
    number.is_finite().then_some(number)
}

/// The explain an explain is about: a find, or a pipeline (`explain.show`'s title).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExplainKind {
    /// A find.
    Find,
    /// A pipeline.
    Pipeline,
}

impl ExplainKind {
    /// `find` or `pipeline`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Find => "find",
            Self::Pipeline => "pipeline",
        }
    }
}
