//! Ported from `src/features/mcp/tool/explain.ts`
//! The summary of `explain("executionStats")` that `explain_query` writes (`mcp.performance-tools`), and the index the
//! ESR rule suggests. The cards `explain.show` and `explain.suggest-index` are not on this branch: this is a stand-in
//! that reads the same fields (the plan, its stages and their numbers), to be replaced by theirs once they are built.

use super::mongo::{field_of, list_of, number_in, shell_text, text_in};
use crate::mcp::output_limits::counted;
use crate::query::mongosh::ejson::{is_json_object, is_operator_object};
use datardo_shared::js::math_round;
use datardo_shared::js::{js_entries, js_ordered, json_quoted};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_number_text;

/// The numbers of a stage.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct StageNumbers {
    /// The documents it returned.
    pub n_returned: Option<f64>,
    /// The keys of indexes it examined.
    pub keys_examined: Option<f64>,
    /// The documents it examined.
    pub docs_examined: Option<f64>,
    /// Its time, estimated, in milliseconds.
    pub time_ms: Option<f64>,
}

/// A stage of the plan, with its numbers.
#[derive(Clone, PartialEq, Debug)]
pub struct PlanNode {
    /// Its name: `COLLSCAN`, `IXSCAN`.
    pub stage: String,
    /// The fields of it that are shown: `indexName`, `keyPattern`, `filter`…
    pub details: JsonObject,
    /// The stages it reads from.
    pub children: Vec<PlanNode>,
    /// Its numbers.
    pub numbers: StageNumbers,
}

/// An aggregation stage run after the query layer.
#[derive(Clone, PartialEq, Debug)]
pub struct PipelineStage {
    /// Its name: `$group`.
    pub stage: String,
    /// The documents it returned.
    pub n_returned: Option<f64>,
    /// Its time, estimated, in milliseconds.
    pub time_ms: Option<f64>,
}

/// What the explanation says.
#[derive(Clone, PartialEq, Debug)]
pub struct ExplainSummary {
    /// The plan.
    pub plan: Option<PlanNode>,
    /// The indexes it uses.
    pub indexes: Vec<String>,
    /// Whether it reads the whole collection.
    pub collscan: bool,
    /// Whether it sorts in memory.
    pub in_memory_sort: bool,
    /// The numbers of the whole execution.
    pub numbers: StageNumbers,
    /// How many plans were rejected.
    pub rejected_plans: usize,
    /// The aggregation stages run after the query layer.
    pub pipeline: Vec<PipelineStage>,
}

/// The index keys a filter and a sort suggest, each `1` or `-1`, in their order.
pub type IndexKeys = JsonObject;

const DETAIL_KEYS: [&str; 7] =
    ["indexName", "keyPattern", "filter", "sortPattern", "limitAmount", "skipAmount", "direction"];

/// A value that is there and not `null`: what `??` keeps.
fn defined(value: Option<&Json>) -> Option<&Json> {
    value.filter(|value| !value.is_null())
}

/// The first object, from `root` down to 8 levels, that has `key`.
fn find_with<'a>(root: &'a Json, key: &str, depth: usize) -> Option<&'a JsonObject> {
    if depth > 8 {
        return None;
    }
    match root {
        Json::Object(object) => {
            if object.contains_key(key) {
                return Some(object);
            }
            js_entries(object).into_iter().find_map(|(_, value)| find_with(value, key, depth + 1))
        }
        Json::Array(items) => items.iter().find_map(|value| find_with(value, key, depth + 1)),
        _ => None,
    }
}

fn numbers_of(stage: &JsonObject) -> StageNumbers {
    let either = |one: &str, other: &str| number_in(defined(stage.get(one)).or_else(|| stage.get(other)));
    StageNumbers {
        n_returned: number_in(stage.get("nReturned")),
        keys_examined: either("keysExamined", "totalKeysExamined"),
        docs_examined: either("docsExamined", "totalDocsExamined"),
        time_ms: either("executionTimeMillisEstimate", "executionTimeMillis"),
    }
}

/// The object of a value, or an empty one (`recordOf`).
fn record(value: Option<&Json>) -> JsonObject {
    value.and_then(Json::as_object).cloned().unwrap_or_default()
}

fn node_of(stage: &JsonObject) -> PlanNode {
    let mut inputs: Vec<Option<&Json>> = vec![stage.get("inputStage")];
    inputs.extend(list_of(stage.get("inputStages")).iter().map(Some));
    inputs.push(stage.get("queryPlan"));
    inputs.extend(list_of(stage.get("shards")).iter().map(|shard| {
        defined(field_of(Some(shard), "executionStages")).or_else(|| field_of(Some(shard), "winningPlan"))
    }));
    // `typeof each === 'object' && each !== null`: an array is kept too, and read as an empty stage.
    let children = inputs
        .into_iter()
        .flatten()
        .filter(|each| each.is_object() || each.is_array())
        .map(|each| node_of(&record(Some(each))))
        .collect();
    let details =
        DETAIL_KEYS.iter().filter_map(|key| stage.get(*key).map(|value| ((*key).to_owned(), value.clone()))).collect();
    PlanNode {
        stage: text_in(stage.get("stage")).unwrap_or("?").to_owned(),
        details,
        children,
        numbers: numbers_of(stage),
    }
}

fn walk(node: &PlanNode, visit: &mut impl FnMut(&PlanNode)) {
    visit(node);
    for child in &node.children {
        walk(child, visit);
    }
}

fn classic(stage: Option<&Json>) -> bool {
    text_in(field_of(stage, "stage")).is_some_and(|name| name == name.to_uppercase())
}

/// The summary of an explanation, of a find or of an aggregation.
#[must_use]
pub fn summarize_explain(raw: &Json) -> ExplainSummary {
    let holder = find_with(raw, "queryPlanner", 0);
    let planner = record(holder.and_then(|holder| holder.get("queryPlanner")));
    let stats = record(
        defined(holder.and_then(|holder| holder.get("executionStats")))
            .or_else(|| find_with(raw, "executionStats", 0).and_then(|found| found.get("executionStats"))),
    );
    let winning = record(planner.get("winningPlan"));
    let logical = match winning.get("queryPlan") {
        None => winning.clone(),
        Some(plan) => record(Some(plan)),
    };
    let executed = stats.get("executionStages");
    let plan = if classic(executed) {
        Some(node_of(&record(executed)))
    } else if logical.is_empty() {
        None
    } else {
        Some(node_of(&logical))
    };
    let mut indexes: Vec<String> = vec![];
    let mut collscan = false;
    let mut in_memory_sort = false;
    if let Some(plan) = &plan {
        walk(plan, &mut |node| {
            if let Some(index) = text_in(node.details.get("indexName"))
                && !indexes.iter().any(|each| each == index)
            {
                indexes.push(index.to_owned());
            }
            collscan = collscan || node.stage == "COLLSCAN";
            in_memory_sort = in_memory_sort || node.stage == "SORT";
        });
    }
    let pipeline = list_of(field_of(Some(raw), "stages"))
        .iter()
        .map(|stage| record(Some(stage)))
        .filter_map(|stage| {
            let name = js_entries(&stage).into_iter().map(|(key, _)| key.clone()).find(|key| key.starts_with('$'))?;
            if name == "$cursor" {
                return None;
            }
            let numbers = numbers_of(&stage);
            Some(PipelineStage { stage: name, n_returned: numbers.n_returned, time_ms: numbers.time_ms })
        })
        .collect();
    ExplainSummary {
        plan,
        indexes,
        collscan,
        in_memory_sort,
        numbers: numbers_of(&stats),
        rejected_plans: list_of(planner.get("rejectedPlans")).len(),
        pipeline,
    }
}

const RANGE_OPERATORS: [&str; 9] = ["$gt", "$gte", "$lt", "$lte", "$ne", "$nin", "$regex", "$exists", "$not"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Condition {
    Equality,
    Range,
}

fn equality_or_range(value: &Json) -> Option<Condition> {
    if is_json_object(Some(value)) && value.get("$regularExpression").is_some() {
        return Some(Condition::Range);
    }
    if !is_operator_object(Some(value)) {
        return Some(Condition::Equality);
    }
    let operators: Vec<&String> = value.as_object().map(|object| object.keys().collect()).unwrap_or_default();
    if operators.iter().any(|each| *each == "$eq" || *each == "$in" || *each == "$elemMatch") {
        return Some(Condition::Equality);
    }
    operators.iter().any(|each| RANGE_OPERATORS.contains(&each.as_str())).then_some(Condition::Range)
}

/// The index of a filter and a sort by the ESR rule: equality fields, then the sort, then range fields.
#[must_use]
pub fn suggest_index(filter: &JsonObject, sort: Option<&JsonObject>) -> Option<IndexKeys> {
    let fields: Vec<(&String, &Json)> =
        js_entries(filter).into_iter().filter(|(key, _)| !key.starts_with('$')).collect();
    let mut index = IndexKeys::new();
    for (key, _) in fields.iter().filter(|(_, value)| equality_or_range(value) == Some(Condition::Equality)) {
        index.insert((*key).clone(), Json::from(1));
    }
    if let Some(sort) = sort {
        for (key, direction) in js_entries(sort) {
            if !index.contains_key(key) {
                #[allow(clippy::float_cmp)]
                let descending = number_in(Some(direction)) == Some(-1.0);
                index.insert(key.clone(), Json::from(if descending { -1 } else { 1 }));
            }
        }
    }
    for (key, _) in fields.iter().filter(|(_, value)| equality_or_range(value) == Some(Condition::Range)) {
        if !index.contains_key(key.as_str()) {
            index.insert((*key).clone(), Json::from(1));
        }
    }
    // The keys of a JavaScript object: the indexes of an array first.
    if index.is_empty() { None } else { Some(js_ordered(index)) }
}

/// `db.getCollection("orders").createIndex({ status: 1, createdAt: -1 })`.
#[must_use]
pub fn create_index_command(collection: &str, keys: &JsonObject) -> String {
    format!(
        "db.getCollection({}).createIndex({})",
        json_quoted(collection),
        shell_text(Some(&Json::Object(keys.clone())))
    )
}

/// A number as `toLocaleString('en-US')` writes it: thousands grouped by commas, at most three digits after the
/// point, rounded half away from zero on its shortest decimal writing.
#[must_use]
pub fn locale_text(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value.is_infinite() {
        return format!("{sign}∞");
    }
    // Rust writes the shortest decimal that reads back as the number, without an exponent.
    let written = format!("{}", value.abs());
    let (whole, fraction) = written.split_once('.').unwrap_or((&written, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes().take(3)).collect();
    let mut point = whole.len();
    if fraction.as_bytes().get(3).is_some_and(|digit| *digit >= b'5') {
        let mut at = digits.len();
        loop {
            if at == 0 {
                digits.insert(0, b'1');
                point += 1;
                break;
            }
            at -= 1;
            if let Some(digit) = digits.get_mut(at) {
                if *digit == b'9' {
                    *digit = b'0';
                } else {
                    *digit += 1;
                    break;
                }
            }
        }
    }
    let (whole, fraction) = digits.split_at(point.min(digits.len()));
    let fraction = String::from_utf8_lossy(fraction).trim_end_matches('0').to_owned();
    let whole = String::from_utf8_lossy(whole).into_owned();
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if fraction.is_empty() { format!("{sign}{grouped}") } else { format!("{sign}{grouped}.{fraction}") }
}

fn count_text(value: Option<f64>) -> String {
    value.map_or_else(|| "?".to_owned(), locale_text)
}

fn plan_lines(node: &PlanNode, depth: usize) -> Vec<String> {
    let numbers = &node.numbers;
    let mut counts = vec![];
    if numbers.n_returned.is_some() {
        counts.push(format!("{} out", count_text(numbers.n_returned)));
    }
    if numbers.keys_examined.is_some() {
        counts.push(format!("{} keys", count_text(numbers.keys_examined)));
    }
    if numbers.docs_examined.is_some() {
        counts.push(format!("{} docs", count_text(numbers.docs_examined)));
    }
    if let Some(time) = numbers.time_ms {
        counts.push(format!("~{} ms", js_number_text(time)));
    }
    let details: Vec<String> =
        node.details.iter().map(|(key, value)| format!("{key}: {}", shell_text(Some(value)))).collect();
    let line = format!(
        "{}{}{}{}{}",
        "  ".repeat(depth),
        if depth > 0 { "└ " } else { "" },
        node.stage,
        if counts.is_empty() { String::new() } else { format!(" ({})", counts.join(", ")) },
        if details.is_empty() { String::new() } else { format!("  {}", details.join("  ")) },
    );
    let mut lines = vec![line];
    lines.extend(node.children.iter().flat_map(|child| plan_lines(child, depth + 1)));
    lines
}

fn verdict_of(summary: &ExplainSummary) -> String {
    let mut verdict = vec![];
    if summary.collscan {
        verdict.push("COLLSCAN (every document of the collection is read: no index serves the filter)".to_owned());
    }
    if !summary.indexes.is_empty() {
        verdict.push(format!("index {}", summary.indexes.join(", ")));
    }
    if let Some(plan) = &summary.plan
        && !summary.collscan
        && summary.indexes.is_empty()
    {
        verdict.push(plan.stage.clone());
    }
    if summary.in_memory_sort {
        verdict.push("in-memory sort (no index gives the order)".to_owned());
    }
    if summary.rejected_plans != 0 {
        #[allow(clippy::cast_precision_loss)]
        let rejected = summary.rejected_plans as f64;
        verdict.push(counted(rejected, "rejected plan", None));
    }
    format!("Plan: {}.", if verdict.is_empty() { "unknown".to_owned() } else { verdict.join("; ") })
}

fn numbers_lines(summary: &ExplainSummary) -> Vec<String> {
    let numbers = &summary.numbers;
    let mut shown = vec![];
    if numbers.n_returned.is_some() {
        shown.push(format!("returned {}", count_text(numbers.n_returned)));
    }
    if numbers.keys_examined.is_some() {
        shown.push(format!("keys examined {}", count_text(numbers.keys_examined)));
    }
    if numbers.docs_examined.is_some() {
        shown.push(format!("documents examined {}", count_text(numbers.docs_examined)));
    }
    if numbers.time_ms.is_some() {
        shown.push(format!("time {} ms", count_text(numbers.time_ms)));
    }
    let examined = numbers.docs_examined.unwrap_or(0.0);
    let returned = numbers.n_returned.unwrap_or(0.0);
    let mut lines = vec![];
    if !shown.is_empty() {
        lines.push(format!("{}.", shown.join(", ")));
    }
    if examined > 0.0 && examined >= returned.max(1.0) * 10.0 {
        lines.push(if returned > 0.0 {
            format!("{} documents examined for each one returned.", locale_text(math_round(examined / returned)))
        } else {
            format!("{} documents examined, none returned.", locale_text(examined))
        });
    }
    lines
}

/// The text of `explain_query`: the verdict, the numbers, the suggested index, the plan and the later stages.
#[must_use]
pub fn explain_text(head: &str, collection: &str, summary: &ExplainSummary, suggestion: Option<&IndexKeys>) -> String {
    let mut lines = vec![head.to_owned(), verdict_of(summary)];
    lines.extend(numbers_lines(summary));
    if let Some(suggestion) = suggestion {
        lines.push(format!(
            "Suggested index (equality fields, then the sort, then range fields: the ESR rule): {}",
            shell_text(Some(&Json::Object(suggestion.clone())))
        ));
        lines.push(format!("  {}", create_index_command(collection, suggestion)));
    }
    if let Some(plan) = &summary.plan {
        lines.extend([String::new(), "Query plan:".to_owned()]);
        lines.extend(plan_lines(plan, 0));
    }
    if !summary.pipeline.is_empty() {
        lines.extend([String::new(), "Pipeline stages after the query:".to_owned()]);
        lines.extend(summary.pipeline.iter().map(|stage| {
            let mut counts = vec![];
            if stage.n_returned.is_some() {
                counts.push(format!("{} out", count_text(stage.n_returned)));
            }
            if let Some(time) = stage.time_ms {
                counts.push(format!("~{} ms", js_number_text(time)));
            }
            format!(
                "- {}{}",
                stage.stage,
                if counts.is_empty() { String::new() } else { format!(" ({})", counts.join(", ")) }
            )
        }));
    }
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_performance_tools {
        use super::super::*;
        use serde_json::json;

        #[test]
        fn orders_the_keys_of_a_suggested_index_by_equality_sort_then_range() {
            let filter = json!({ "status": "paid", "total": { "$gt": 100 } });
            let sort = json!({ "at": -1 });
            assert_eq!(
                suggest_index(filter.as_object().unwrap(), sort.as_object()).map(Json::Object),
                Some(json!({ "status": 1, "at": -1, "total": 1 }))
            );
        }
    }
}
