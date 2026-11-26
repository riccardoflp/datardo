//! Ported from `src/features/explain/shards.ts`
//! Feature: explain.shards. On a sharded collection the explain has one plan per shard: a stage that has `shards`
//! (`SINGLE_SHARD`, `SHARD_MERGE`, `SHARD_MERGE_SORT`) gets one `SHARD` node per shard, with the shard's own numbers
//! and its plan under it. The nodes of the winning plan are made here, because a shard's plan is made of nodes and a
//! node may have shards; `explain.summary` makes its tree with [`plan_node`].

use super::types::{JsonDocument, NodeDetail, PlannerShards, WinningPlanNode, explain_number, json_document};
use datardo_shared::js::json_text;
use datardo_shared::json::Json;

/// The details of a node, in this order and only those present (`explain.summary`, rule 4).
pub const DETAIL_NAMES: [&str; 10] = [
    "indexName",
    "keyPattern",
    "indexBounds",
    "filter",
    "sortPattern",
    "transformBy",
    "limitAmount",
    "skipAmount",
    "direction",
    "isMultiKey",
];

/// The stage, when stages are those of the classic engine: a stage whose name is in capitals, with numbers of its own.
#[must_use]
pub fn classic(stage: Option<&Json>) -> Option<&JsonDocument> {
    let document = json_document(stage)?;
    let name = document.get("stage")?.as_str()?;
    (name == name.to_uppercase()).then_some(document)
}

/// Whether stages are those of the classic engine.
#[must_use]
pub fn is_classic(stage: Option<&Json>) -> bool {
    classic(stage).is_some()
}

/// The logical plan of a `winningPlan`: the `queryPlan` inside it when there is one, else the plan itself.
#[must_use]
pub fn logical_plan(winning: Option<&Json>) -> Option<&JsonDocument> {
    let winning = json_document(winning)?;
    Some(json_document(winning.get("queryPlan")).unwrap_or(winning))
}

/// The key of a shard's name in [`PlannerShards`]: the name as JSON, `null` without one.
#[must_use]
pub fn shard_key(name: Option<&Json>) -> String {
    name.map_or_else(|| "null".to_owned(), json_text)
}

/// The entries of the shards of a `winningPlan` of the query planner, by name.
#[must_use]
pub fn planner_shards_of(winning: Option<&Json>) -> PlannerShards {
    let shards = json_document(winning).and_then(|winning| winning.get("shards")).and_then(Json::as_array);
    shards
        .into_iter()
        .flatten()
        .filter_map(Json::as_object)
        .map(|shard| (shard_key(shard.get("shardName")), shard.clone()))
        .collect()
}

fn details_of(stage: &JsonDocument) -> Vec<NodeDetail> {
    DETAIL_NAMES
        .iter()
        .filter_map(|name| stage.get(*name).map(|value| NodeDetail { name: (*name).to_owned(), value: value.clone() }))
        .collect()
}

/// A node with its numbers, each only when it is a number.
fn with_numbers(
    stage: String,
    details: Vec<NodeDetail>,
    children: Vec<WinningPlanNode>,
    numbers: [Option<&Json>; 4],
) -> WinningPlanNode {
    let [returned, keys, docs, milliseconds] = numbers.map(explain_number);
    WinningPlanNode { stage, details, children, returned, keys_examined: keys, docs_examined: docs, milliseconds }
}

/// The inputs of a stage, in order: its `inputStage`, its `inputStages`, its `queryPlan`.
fn inputs_of(stage: &JsonDocument) -> Vec<&JsonDocument> {
    let mut inputs = Vec::new();
    if let Some(input) = json_document(stage.get("inputStage")) {
        inputs.push(input);
    }
    if let Some(several) = stage.get("inputStages").and_then(Json::as_array) {
        inputs.extend(several.iter().filter_map(Json::as_object));
    }
    if let Some(query_plan) = json_document(stage.get("queryPlan")) {
        inputs.push(query_plan);
    }
    inputs
}

/// A node of the winning plan from a stage of the explain, its inputs and then its shards under it.
#[must_use]
pub fn plan_node(stage: &JsonDocument, planner_shards: &PlannerShards) -> WinningPlanNode {
    let name = stage.get("stage").and_then(Json::as_str).unwrap_or("?").to_owned();
    let mut children: Vec<WinningPlanNode> =
        inputs_of(stage).into_iter().map(|input| plan_node(input, planner_shards)).collect();
    children.extend(shard_nodes(stage, planner_shards));
    with_numbers(
        name,
        details_of(stage),
        children,
        [
            stage.get("nReturned"),
            stage.get("keysExamined"),
            stage.get("docsExamined"),
            stage.get("executionTimeMillisEstimate"),
        ],
    )
}

/// The node of one shard: its name, its numbers, and its plan as its only child.
fn shard_node(shard: &JsonDocument, planner_shards: &PlannerShards) -> WinningPlanNode {
    let name = shard.get("shardName");
    let from_planner = planner_shards.get(&shard_key(name)).and_then(|entry| entry.get("winningPlan"));
    let winning = shard.get("winningPlan").filter(|plan| !plan.is_null()).or(from_planner);
    let inner = classic(shard.get("executionStages")).or_else(|| logical_plan(winning));
    let empty = PlannerShards::new();
    with_numbers(
        "SHARD".to_owned(),
        name.map(|name| vec![NodeDetail { name: "shardName".to_owned(), value: name.clone() }]).unwrap_or_default(),
        inner.map(|inner| vec![plan_node(inner, &empty)]).unwrap_or_default(),
        [
            shard.get("nReturned"),
            shard.get("totalKeysExamined"),
            shard.get("totalDocsExamined"),
            shard.get("executionTimeMillis"),
        ],
    )
}

/// Feature: explain.shards — the `SHARD` nodes of a stage that has `shards`, in the order of the output; none for any
/// other stage. `planner_shards` are the shards of the query planner's winning plan, whose logical plans the
/// statistics do not repeat.
#[must_use]
pub fn shard_nodes(stage: &JsonDocument, planner_shards: &PlannerShards) -> Vec<WinningPlanNode> {
    let Some(shards) = stage.get("shards").and_then(Json::as_array) else {
        return Vec::new();
    };
    shards.iter().filter_map(Json::as_object).map(|shard| shard_node(shard, planner_shards)).collect()
}
