//! Ported from `src/features/monitor/parts/slow-query-rows.ts`
//! The rows of the Slow queries section (`monitor.slow-queries`): one per group under **By query**, one per operation
//! under **All**, with their colors, the filter that keeps them and the sort of the groups.

use super::slow_text;
use super::tiles::{SortValue, TableSort, Tone, next_sort, sorted_by};
use super::units::{count_text, date_time_text, holds_without_case};
use crate::monitor::group_slow_queries::SlowQueryGroup;
use crate::monitor::types::SlowQuery;
use datardo_shared::js::{js_trim, math_max, math_round};
use datardo_shared::zone::LocalZone;
use serde::{Deserialize, Serialize};

/// From how many milliseconds a time takes the warning color.
pub const WARNING_MILLIS: f64 = 100.0;
/// From how many milliseconds a time takes the danger color.
pub const DANGER_MILLIS: f64 = 1000.0;
/// From how many documents examined per document returned **Examined / returned** takes the warning color.
pub const WARNING_EXAMINED_PER_RETURNED: f64 = 100.0;

/// The columns of **By query** a click sorts by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupColumn {
    /// **Count**.
    Count,
    /// **Total ms**.
    Total,
    /// **Avg ms**.
    Average,
    /// **Max ms**.
    Max,
    /// **Examined / returned**.
    Examined,
    /// **Last**.
    Last,
}

impl GroupColumn {
    /// The columns, in the order of the table.
    pub const ALL: [Self; 6] = [Self::Count, Self::Total, Self::Average, Self::Max, Self::Examined, Self::Last];

    /// The column as the tab keeps it: `average`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Total => "total",
            Self::Average => "average",
            Self::Max => "max",
            Self::Examined => "examined",
            Self::Last => "last",
        }
    }
}

/// The sort the groups start with: **Total ms**, the largest first.
pub const FIRST_GROUP_SORT: TableSort<GroupColumn> = TableSort { column: GroupColumn::Total, descending: true };

/// The sort after a click on a header of **By query**: the largest first, then the smallest.
#[must_use]
pub fn next_group_sort(current: Option<&TableSort<GroupColumn>>, column: GroupColumn) -> TableSort<GroupColumn> {
    next_sort(current, column, |_| false)
}

/// A time in milliseconds, with its color.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TimeCell {
    /// The time, whole.
    pub text: String,
    /// Its color.
    pub tone: Tone,
}

/// A time in milliseconds, whole, with the warning color from 100 ms and the danger color from 1,000 ms.
#[must_use]
pub fn millis_cell(millis: f64) -> TimeCell {
    let tone = if millis >= DANGER_MILLIS {
        Tone::Danger
    } else if millis >= WARNING_MILLIS {
        Tone::Warning
    } else {
        Tone::Ordinary
    };
    TimeCell { text: count_text(math_round(millis)), tone }
}

/// How many documents are examined per document returned, whole.
#[must_use]
pub fn examined_ratio(docs_examined: f64, returned: f64) -> f64 {
    math_round(docs_examined / math_max(returned, 1.0))
}

/// The count of a row of **By query**, with the `getMore` batches as its tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CountCell {
    /// The count.
    pub text: String,
    /// `3 getMore batches`, when there are some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// **Examined / returned** of a row, with its color and its tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ExaminedCell {
    /// `12,500 / 10`.
    pub text: String,
    /// Its color.
    pub tone: Tone,
    /// `1,250 documents examined per document returned`.
    pub tooltip: String,
}

/// The kind of a row, with *An index could help* as its flag when the group has a suggestion.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OpCell {
    /// The kind.
    pub text: String,
    /// The flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flag: Option<String>,
}

/// The plan of a row, highlighted when it scans the whole collection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PlanCell {
    /// The plans.
    pub text: String,
    /// Whether a plan is a collection scan.
    pub highlighted: bool,
}

/// A row of **By query**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct GroupRow {
    /// The key of the group.
    pub key: String,
    /// **Count**.
    pub count: CountCell,
    /// **Total ms**.
    pub total: TimeCell,
    /// **Avg ms**.
    pub average: TimeCell,
    /// **Max ms**.
    pub max: TimeCell,
    /// **Examined / returned**.
    pub examined: ExaminedCell,
    /// The kind, with *An index could help* as its flag when the group has a suggestion.
    pub op: OpCell,
    /// The namespace.
    pub namespace: String,
    /// The query shape.
    pub query: String,
    /// The plans.
    pub plan: PlanCell,
    /// The time of the last run.
    pub last: String,
}

/// The row of a group; the last run is written in the local time zone.
#[must_use]
pub fn group_row(group: &SlowQueryGroup, zone: &LocalZone) -> GroupRow {
    let ratio = examined_ratio(group.docs_examined, group.returned);
    #[allow(clippy::cast_precision_loss, reason = "a count of operations")]
    let (count, get_mores) = (group.count as f64, group.get_mores as f64);
    GroupRow {
        key: group.key.clone(),
        count: CountCell {
            text: count_text(count),
            tooltip: if group.get_mores == 0 { None } else { Some(slow_text::get_mores(get_mores)) },
        },
        total: millis_cell(group.total_millis),
        average: millis_cell(group.average_millis),
        max: millis_cell(group.max_millis),
        examined: ExaminedCell {
            text: format!("{} / {}", count_text(group.docs_examined), count_text(group.returned)),
            tone: if ratio >= WARNING_EXAMINED_PER_RETURNED { Tone::Warning } else { Tone::Ordinary },
            tooltip: slow_text::examined_per_returned(&count_text(ratio)),
        },
        op: OpCell {
            text: group.kind.clone(),
            flag: group.suggestion.as_ref().map(|_| slow_text::INDEX_COULD_HELP.to_owned()),
        },
        namespace: group.namespace.clone(),
        query: group.shape.clone(),
        plan: PlanCell { text: group.plans.join(", "), highlighted: group.collection_scan },
        last: date_time_text(group.last, zone),
    }
}

/// A row of **All**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationRow {
    /// The place of the operation in what was read: what the selection keeps.
    pub index: usize,
    /// When it ran.
    pub time: String,
    /// The kind, with `(getMore)` after a next batch.
    pub op: String,
    /// The namespace.
    pub namespace: String,
    /// **Ms**.
    pub ms: TimeCell,
    /// **Docs examined**.
    pub docs_examined: String,
    /// **Keys examined**.
    pub keys_examined: String,
    /// **Returned**.
    pub returned: String,
    /// The plan.
    pub plan: PlanCell,
    /// The command on one line.
    pub command: String,
}

fn optional_count(value: Option<f64>) -> String {
    value.map(count_text).unwrap_or_default()
}

/// The row of an operation, at its place in what was read; its time is written in the local time zone.
#[must_use]
pub fn operation_row(operation: &SlowQuery, index: usize, zone: &LocalZone) -> OperationRow {
    let plan = operation.plan.clone().unwrap_or_default();
    OperationRow {
        index,
        time: date_time_text(operation.time, zone),
        op: if operation.get_more {
            format!("{} {}", operation.kind, slow_text::GET_MORE_MARK)
        } else {
            operation.kind.clone()
        },
        namespace: operation.namespace.clone(),
        ms: millis_cell(operation.millis),
        docs_examined: optional_count(operation.docs_examined),
        keys_examined: optional_count(operation.keys_examined),
        returned: optional_count(operation.returned),
        plan: PlanCell { highlighted: plan.contains("COLLSCAN"), text: plan },
        command: operation.command.clone(),
    }
}

fn holds_any<'a>(texts: impl IntoIterator<Item = Option<&'a str>>, filter: &str) -> bool {
    let needle = js_trim(filter);
    needle.is_empty() || texts.into_iter().flatten().any(|each| holds_without_case(each, needle))
}

/// Whether a group is kept by the filter: its namespace, kind, plans or shape hold the text, whatever the case.
#[must_use]
pub fn group_matches(group: &SlowQueryGroup, filter: &str) -> bool {
    let fixed = [Some(group.namespace.as_str()), Some(group.kind.as_str()), Some(group.shape.as_str())];
    holds_any(fixed.into_iter().chain(group.plans.iter().map(|plan| Some(plan.as_str()))), filter)
}

/// Whether an operation is kept by the filter: its namespace, kind, plan, shape or command hold the text.
#[must_use]
pub fn operation_matches(operation: &SlowQuery, filter: &str) -> bool {
    holds_any(
        [
            Some(operation.namespace.as_str()),
            Some(operation.kind.as_str()),
            operation.plan.as_deref(),
            Some(operation.shape.as_str()),
            Some(operation.command.as_str()),
        ],
        filter,
    )
}

fn group_value(group: &SlowQueryGroup, column: GroupColumn) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "a count of operations")]
    match column {
        GroupColumn::Count => group.count as f64,
        GroupColumn::Total => group.total_millis,
        GroupColumn::Average => group.average_millis,
        GroupColumn::Max => group.max_millis,
        GroupColumn::Examined => group.docs_examined / math_max(group.returned, 1.0),
        GroupColumn::Last => group.last,
    }
}

/// The groups in the order of a sort.
#[must_use]
pub fn sorted_groups(groups: &[SlowQueryGroup], sort: &TableSort<GroupColumn>) -> Vec<SlowQueryGroup> {
    sorted_by(groups, |group| Some(SortValue::Number(group_value(group, sort.column))), sort.descending)
}

#[cfg(test)]
mod tests {
    //! The tests of `test/unit/monitor/slow-queries.test.ts` whose subject is these rows, written against the rows
    //! rather than the view of `monitor.slow-queries`, which is not ported yet.

    mod monitor_slow_queries {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::monitor::group_slow_queries::slow_query_groups;
        use crate::monitor::testing::slow_query;
        use serde_json::json;

        fn queries(groups: &[SlowQueryGroup]) -> Vec<String> {
            groups.iter().map(|group| group_row(group, &LocalZone::UTC).query).collect()
        }

        #[test]
        fn sorts_by_avg_ms_the_largest_first_then_the_smallest_first() {
            let operations = [
                slow_query(&json!({ "millis": 500, "query": { "filter": { "a": 1 } } })),
                slow_query(&json!({ "millis": 300, "query": { "filter": { "b": 1 } } })),
                slow_query(&json!({ "millis": 300, "query": { "filter": { "b": 2 } } })),
                slow_query(&json!({ "millis": 300, "query": { "filter": { "b": 3 } } })),
            ];
            let groups = slow_query_groups(&operations);
            let first = next_group_sort(None, GroupColumn::Average);
            assert_eq!(queries(&sorted_groups(&groups, &first)), vec!["{ a: ? }", "{ b: ? }"]);
            let second = next_group_sort(Some(&first), GroupColumn::Average);
            assert_eq!(queries(&sorted_groups(&groups, &second)), vec!["{ b: ? }", "{ a: ? }"]);
        }

        #[test]
        fn starts_sorted_by_total_ms() {
            let operations = [
                slow_query(&json!({ "millis": 500, "query": { "filter": { "a": 1 } } })),
                slow_query(&json!({ "millis": 300, "query": { "filter": { "b": 1 } } })),
                slow_query(&json!({ "millis": 300, "query": { "filter": { "b": 2 } } })),
            ];
            let sorted = sorted_groups(&slow_query_groups(&operations), &FIRST_GROUP_SORT);
            let totals: Vec<String> = sorted.iter().map(|group| group_row(group, &LocalZone::UTC).total.text).collect();
            assert_eq!(totals, vec!["600", "500"]);
        }

        #[test]
        fn switches_to_all_with_the_shape_of_the_group_in_the_filter_with_show_operations() {
            let operations = [
                slow_query(&json!({ "query": { "filter": { "status": "paid" } } })),
                slow_query(&json!({ "query": { "filter": { "other": 1 } } })),
            ];
            let kept: Vec<&SlowQuery> =
                operations.iter().filter(|operation| operation_matches(operation, "{ status: ? }")).collect();
            assert_eq!(kept.len(), 1);
        }

        #[test]
        fn shows_12_500_10_in_the_warning_color_with_its_tooltip() {
            let run = slow_query(&json!({ "docsExamined": 12_500, "returned": 10, "plan": "IXSCAN { a: 1 }" }));
            let row = group_row(&slow_query_groups(&[run])[0], &LocalZone::UTC);
            assert_json(
                &row.examined,
                &json!({
                    "text": "12,500 / 10",
                    "tone": "warning",
                    "tooltip": "1,250 documents examined per document returned",
                }),
            );
        }

        #[test]
        fn colors_100_ms_with_the_warning_color_and_1_000_ms_with_the_danger_color() {
            let operations = [
                slow_query(&json!({ "millis": 99 })),
                slow_query(&json!({ "millis": 100 })),
                slow_query(&json!({ "millis": 1000 })),
            ];
            let tones: Vec<Tone> = operations
                .iter()
                .enumerate()
                .map(|(index, operation)| operation_row(operation, index, &LocalZone::UTC).ms.tone)
                .collect();
            assert_eq!(tones, vec![Tone::Ordinary, Tone::Warning, Tone::Danger]);
        }
    }
}
