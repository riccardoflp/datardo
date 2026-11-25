//! Ported from `src/features/explain/summary.ts`
//! Feature: explain.summary. From the explain as the server returns it, for a find or an aggregate, from a replica
//! set or through mongos, to the verdict (the indexes used, a COLLSCAN, an in-memory sort, the rejected plans), the
//! four numbers, the tree of the winning plan and the stages of the pipeline after the query. It never fails: an
//! output it does not recognize gives an empty summary.

use super::shards::{classic, logical_plan, plan_node, planner_shards_of};
use super::types::{
    ExplainNumbers, ExplainSummary, JsonDocument, PlannerShards, StageAfterQuery, WinningPlanNode, explain_number,
    json_document,
};
use datardo_shared::json::Json;

/// How deep the query is looked for: an object nested in more than eight others is not looked at (rule 1).
pub const DEEPEST_LEVEL: usize = 8;

/// The first object that has `key`, searching objects and arrays in depth, the value itself at level 0.
fn holder_of<'a>(value: Option<&'a Json>, key: &str, level: usize) -> Option<&'a JsonDocument> {
    let value = value?;
    if level > DEEPEST_LEVEL {
        return None;
    }
    let inner: Vec<&Json> = match value {
        Json::Object(document) => {
            if document.contains_key(key) {
                return Some(document);
            }
            document.values().collect()
        }
        Json::Array(items) => items.iter().collect(),
        _ => return None,
    };
    inner.into_iter().find_map(|each| holder_of(Some(each), key, level + 1))
}

fn numbers_of(statistics: Option<&JsonDocument>) -> ExplainNumbers {
    let number = |name: &str| explain_number(statistics.and_then(|statistics| statistics.get(name)));
    ExplainNumbers {
        returned: number("nReturned"),
        keys_examined: number("totalKeysExamined"),
        docs_examined: number("totalDocsExamined"),
        milliseconds: number("executionTimeMillis"),
    }
}

/// Every node of a tree, the root first.
fn nodes_of(node: Option<&WinningPlanNode>) -> Vec<&WinningPlanNode> {
    let Some(node) = node else {
        return Vec::new();
    };
    let mut nodes = vec![node];
    for child in &node.children {
        nodes.extend(nodes_of(Some(child)));
    }
    nodes
}

fn indexes_of(nodes: &[&WinningPlanNode]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for node in nodes {
        let name =
            node.details.iter().find(|detail| detail.name == "indexName").and_then(|detail| detail.value.as_str());
        if let Some(name) = name
            && !names.iter().any(|each| each == name)
        {
            names.push(name.to_owned());
        }
    }
    names
}

#[allow(clippy::cast_precision_loss)]
fn length_of(value: Option<&Json>) -> Option<f64> {
    value.and_then(Json::as_array).map(|items| items.len() as f64)
}

/// The rejected plans of the planner, or else those of its shards added up (rule 6).
fn rejected_plans_of(planner: Option<&JsonDocument>, shards: &PlannerShards) -> f64 {
    if let Some(own) = length_of(planner.and_then(|planner| planner.get("rejectedPlans"))) {
        return own;
    }
    shards.values().map(|shard| length_of(shard.get("rejectedPlans")).unwrap_or(0.0)).sum()
}

/// The stages of an aggregate after the query: each stage but `$cursor`, by its key that starts with `$` (rule 7).
fn stages_after_query_of(output: &Json) -> Vec<StageAfterQuery> {
    let Some(stages) = output.as_object().and_then(|output| output.get("stages")).and_then(Json::as_array) else {
        return Vec::new();
    };
    let mut after = Vec::new();
    for stage in stages.iter().filter_map(Json::as_object) {
        let Some(name) = stage.keys().find(|key| key.starts_with('$')) else {
            continue;
        };
        if name == "$cursor" {
            continue;
        }
        after.push(StageAfterQuery {
            name: name.clone(),
            returned: explain_number(stage.get("nReturned")),
            milliseconds: explain_number(stage.get("executionTimeMillisEstimate")),
        });
    }
    after
}

/// The tree: from classic execution stages with their numbers, else from the logical winning plan (rule 3).
fn tree_of(
    statistics: Option<&JsonDocument>,
    winning: Option<&Json>,
    shards: &PlannerShards,
) -> Option<WinningPlanNode> {
    if let Some(stages) = classic(statistics.and_then(|statistics| statistics.get("executionStages"))) {
        return Some(plan_node(stages, shards));
    }
    logical_plan(winning).map(|logical| plan_node(logical, &PlannerShards::new()))
}

/// The statistics of an explain: those beside the `queryPlanner`, or else the first found (rule 2).
#[must_use]
pub fn statistics_of(output: &Json) -> Option<&JsonDocument> {
    let holder = holder_of(Some(output), "queryPlanner", 0);
    let beside = holder.and_then(|holder| holder.get("executionStats")).filter(|value| !value.is_null());
    let found =
        beside.or_else(|| holder_of(Some(output), "executionStats", 0).and_then(|found| found.get("executionStats")));
    json_document(found)
}

/// Feature: explain.summary — the summary of an explain, whatever the server returned.
#[must_use]
pub fn explain_summary(output: &Json) -> ExplainSummary {
    let holder = holder_of(Some(output), "queryPlanner", 0);
    let planner = json_document(holder.and_then(|holder| holder.get("queryPlanner")));
    let statistics = statistics_of(output);
    let winning = planner.and_then(|planner| planner.get("winningPlan"));
    let shards = planner_shards_of(winning);
    let tree = holder.and_then(|_| tree_of(statistics, winning, &shards));
    let nodes = nodes_of(tree.as_ref());
    let summary = ExplainSummary {
        indexes: indexes_of(&nodes),
        collscan: nodes.iter().any(|node| node.stage == "COLLSCAN"),
        in_memory_sort: nodes.iter().any(|node| node.stage == "SORT"),
        numbers: if holder.is_none() { ExplainNumbers::default() } else { numbers_of(statistics) },
        rejected_plans: rejected_plans_of(planner, &shards),
        stages_after_query: if holder.is_none() { Vec::new() } else { stages_after_query_of(output) },
        tree: None,
    };
    ExplainSummary { tree, ..summary }
}
