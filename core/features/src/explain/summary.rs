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
use datardo_shared::js::js_entries;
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
            js_entries(document).into_iter().map(|(_, each)| each).collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The explain outputs of each test of `summary.test.ts` and `shards.test.ts`, with the summary TypeScript gives
    /// of each (`scripts/fixtures/explain.ts`).
    const SUMMARIES: &str = include_str!("../../tests/fixtures/explain/summaries.json");

    fn outputs_of(name: &str) -> Vec<Json> {
        let cases: Json = serde_json::from_str(SUMMARIES).unwrap_or_default();
        cases
            .as_array()
            .and_then(|cases| cases.iter().find(|case| case["name"] == name))
            .and_then(|case| case["outputs"].as_array())
            .cloned()
            .unwrap_or_default()
    }

    /// Every output of the test named `name` gives the summary TypeScript gives.
    fn sums_up_as_typescript(name: &str) {
        let outputs = outputs_of(name);
        assert!(!outputs.is_empty(), "{name}");
        for case in outputs {
            let summary = serde_json::to_value(explain_summary(&case["output"])).unwrap_or_default();
            assert_eq!(summary, case["summary"], "{name}: {}", case["output"]);
        }
    }

    mod explain_summary {
        use super::*;

        #[test]
        fn sums_up_a_find_with_no_index() {
            sums_up_as_typescript("sums up a find with no index");
        }

        #[test]
        fn sums_up_a_find_served_by_an_index_and_sorted_in_memory() {
            sums_up_as_typescript("sums up a find served by an index and sorted in memory");
        }

        #[test]
        fn makes_the_tree_of_the_slot_based_engine_from_the_query_plan() {
            sums_up_as_typescript("makes the tree of the slot-based engine from the queryPlan");
        }

        #[test]
        fn sums_up_an_aggregate() {
            sums_up_as_typescript("sums up an aggregate");
        }

        #[test]
        fn gives_a_stage_with_two_inputs_its_two_children() {
            sums_up_as_typescript("gives a stage with two inputs its two children");
        }

        #[test]
        fn gives_an_empty_summary_and_never_fails() {
            sums_up_as_typescript("gives an empty summary and never fails");
        }

        #[test]
        fn lists_an_index_used_by_two_stages_once() {
            sums_up_as_typescript("lists an index used by two stages once");
        }

        #[test]
        fn counts_only_a_stage_named_sort_as_an_in_memory_sort() {
            sums_up_as_typescript("counts only a stage named SORT as an in-memory sort");
        }

        #[test]
        fn treats_a_query_planner_nested_in_nine_objects_as_none_and_finds_it_in_eight() {
            sums_up_as_typescript("treats a queryPlanner nested in nine objects as none, and finds it in eight");
        }

        #[test]
        fn leaves_out_a_number_given_as_a_long_rather_than_showing_it_as_0() {
            sums_up_as_typescript("leaves out a number given as a Long rather than showing it as 0");
        }

        #[test]
        fn reads_a_recorded_collscan_of_mongodb_8_2() {
            sums_up_as_typescript("reads a recorded COLLSCAN of MongoDB 8.2");
        }

        #[test]
        fn reads_a_recorded_ixscan_sorted_in_memory_with_its_rejected_plan() {
            sums_up_as_typescript("reads a recorded IXSCAN sorted in memory, with its rejected plan");
        }

        #[test]
        fn reads_a_recorded_plan_with_two_inputs_under_subplan() {
            sums_up_as_typescript("reads a recorded plan with two inputs under SUBPLAN");
        }

        #[test]
        fn reads_a_recorded_find_by_id_served_by_the_express_path() {
            sums_up_as_typescript("reads a recorded find by _id served by the express path");
        }

        #[test]
        fn reads_a_recorded_aggregate_whose_group_runs_in_the_slot_based_engine() {
            sums_up_as_typescript("reads a recorded aggregate whose $group runs in the slot-based engine");
        }

        #[test]
        fn reads_a_recorded_aggregate_whose_later_stages_run_outside_the_query() {
            sums_up_as_typescript("reads a recorded aggregate whose later stages run outside the query");
        }
    }

    mod explain_shards {
        use super::*;
        use crate::explain::shards::shard_nodes;
        use crate::explain::types::{PlannerShards, WinningPlanNode};
        use serde_json::json;

        fn stages(node: &WinningPlanNode, into: &mut Vec<String>) {
            into.push(node.stage.clone());
            node.children.iter().for_each(|child| stages(child, into));
        }

        #[test]
        fn gives_one_shard_without_statistics_its_plan_under_a_shard_node() {
            sums_up_as_typescript("gives one shard without statistics its plan under a SHARD node");
        }

        #[test]
        fn gives_each_of_two_shards_its_numbers_and_its_plan_the_second_taken_from_the_query_planner() {
            sums_up_as_typescript("gives each of two shards its numbers and its plan");
        }

        #[test]
        fn gives_a_shard_with_neither_stages_nor_a_plan_a_shard_node_with_its_name_and_no_child() {
            let stage = json!({ "stage": "SHARD_MERGE", "shards": [{ "shardName": "sh3", "nReturned": { "$numberInt": "0" } }] });
            let nodes = shard_nodes(stage.as_object().unwrap_or(&JsonDocument::new()), &PlannerShards::new());
            assert_eq!(
                serde_json::to_value(nodes.first()).unwrap_or_default(),
                json!({ "stage": "SHARD", "details": [{ "name": "shardName", "value": "sh3" }], "children": [], "returned": 0 })
            );
        }

        #[test]
        fn gives_a_shard_without_shard_name_a_shard_node_without_details() {
            let stage = json!({ "stage": "SINGLE_SHARD", "shards": [{ "winningPlan": { "stage": "COLLSCAN" } }] });
            let nodes = shard_nodes(stage.as_object().unwrap_or(&JsonDocument::new()), &PlannerShards::new());
            let node = nodes.first();
            assert_eq!(node.map(|node| node.details.len()), Some(0));
            assert_eq!(
                node.map(|node| node.children.iter().map(|child| child.stage.as_str()).collect::<Vec<_>>()),
                Some(vec!["COLLSCAN"])
            );
        }

        #[test]
        fn gives_no_shard_node_on_a_collection_that_is_not_sharded() {
            for name in [
                "reads a recorded COLLSCAN of MongoDB 8.2",
                "reads a recorded IXSCAN sorted in memory, with its rejected plan",
                "reads a recorded plan with two inputs under SUBPLAN",
                "reads a recorded aggregate whose $group runs in the slot-based engine",
            ] {
                let output = outputs_of(name).first().map(|case| case["output"].clone()).unwrap_or_default();
                let mut found = Vec::new();
                if let Some(tree) = explain_summary(&output).tree {
                    stages(&tree, &mut found);
                }
                assert!(!found.is_empty() && !found.iter().any(|stage| stage.starts_with("SHARD")), "{name}");
            }
        }
    }
}
