//! Ported from `src/features/chart/pipeline.ts`
//! Feature: chart.pipeline
//!
//! The aggregation stages that compute a chart, put after the filter or after the pipeline of the tab. They hold only
//! plain values, strings and numbers, so they are the same as BSON and as text.

use super::types::{ChartOptions, ChartType, ChartValue, JsonDocument};
use datardo_shared::json::{Json, JsonObject, js_number};
use serde_json::json;

/// The field as a path of the aggregation: `$status`.
fn path(field: &str) -> String {
    format!("${field}")
}

/// A document of one field whose name is not known before: `{ <name>: <value> }`.
fn one_field(name: &str, value: Json) -> Json {
    let mut object = JsonObject::new();
    object.insert(name.to_owned(), value);
    Json::Object(object)
}

/// The stages, which `json!` makes as objects.
fn documents(stages: Vec<Json>) -> Vec<JsonDocument> {
    stages
        .into_iter()
        .filter_map(|stage| match stage {
            Json::Object(object) => Some(object),
            _ => None,
        })
        .collect()
}

fn category_stages(options: &ChartOptions) -> Vec<JsonDocument> {
    let field = path(&options.first);
    let x = match options.unit {
        None => Json::String(field.clone()),
        Some(unit) => json!({ "$dateTrunc": { "date": field, "unit": unit.name() } }),
    };
    let second = path(options.second.as_deref().unwrap_or_default());
    let value = match options.value {
        ChartValue::Count => json!({ "$sum": 1 }),
        ChartValue::Sum => json!({ "$sum": second }),
        ChartValue::Avg => json!({ "$avg": second }),
        ChartValue::Min => json!({ "$min": second }),
        ChartValue::Max => json!({ "$max": second }),
    };
    let id = match &options.series {
        None => json!({ "x": x }),
        Some(series) => json!({ "x": x, "s": path(series) }),
    };
    let sort = if options.type_ == ChartType::Line { json!({ "_id": 1 }) } else { json!({ "total": -1, "_id": 1 }) };
    let mut stages = vec![
        // An array counts once for each of its elements; a document without the field is kept, as no value.
        json!({ "$unwind": { "path": field, "preserveNullAndEmptyArrays": true } }),
        json!({ "$group": { "_id": id, "v": value } }),
        json!({ "$group": { "_id": "$_id.x", "total": { "$sum": "$v" }, "items": { "$push": { "s": "$_id.s", "v": "$v" } } } }),
        json!({ "$sort": sort }),
        json!({ "$limit": js_number(options.limit) }),
    ];
    // A Bar of periods takes those with the largest totals, then puts them in order of time.
    if options.type_ == ChartType::Bar && options.unit.is_some() {
        stages.push(json!({ "$sort": { "_id": 1 } }));
    }
    documents(stages)
}

fn number_or_date() -> Json {
    json!({ "$type": ["number", "date"] })
}

fn scatter_stages(options: &ChartOptions) -> Vec<JsonDocument> {
    let y = options.second.as_deref().unwrap_or_default();
    let mut matched = JsonObject::new();
    matched.insert(options.first.clone(), number_or_date());
    matched.insert(y.to_owned(), number_or_date());
    let mut project = json!({ "_id": 0, "x": path(&options.first), "y": path(y) });
    if let Some(series) = &options.series {
        project["s"] = Json::String(path(series));
    }
    documents(vec![
        json!({ "$match": matched }),
        json!({ "$sample": { "size": js_number(options.limit) } }),
        json!({ "$project": project }),
    ])
}

fn histogram_stages(options: &ChartOptions) -> Vec<JsonDocument> {
    let field = path(&options.first);
    let bins = options.limit;
    let span = json!({ "$max": [{ "$subtract": ["$max", "$min"] }, 1e-300] });
    let bin =
        json!({ "$floor": { "$multiply": [{ "$divide": [{ "$subtract": ["$v", "$min"] }, span] }, js_number(bins)] } });
    documents(vec![
        json!({ "$match": one_field(&options.first, number_or_date()) }),
        // Dates as their milliseconds, so that numbers and dates share one scale.
        json!({ "$project": { "_id": 0, "v": { "$toDouble": field }, "d": { "$eq": [{ "$type": field }, "date"] } } }),
        json!({ "$setWindowFields": { "output": { "min": { "$min": "$v" }, "max": { "$max": "$v" } } } }),
        json!({
            "$group": {
                // The largest value falls in the last range.
                "_id": { "$min": [js_number(bins - 1.0), bin] },
                "count": { "$sum": 1 },
                "min": { "$first": "$min" },
                "max": { "$first": "$max" },
                "dates": { "$max": "$d" },
            }
        }),
        json!({ "$sort": { "_id": 1 } }),
    ])
}

/// Feature: chart.pipeline — the stages that compute the chart of these options.
#[must_use]
pub fn chart_stages(options: &ChartOptions) -> Vec<JsonDocument> {
    match options.type_ {
        ChartType::Bar | ChartType::Line | ChartType::Pie => category_stages(options),
        ChartType::Scatter => scatter_stages(options),
        ChartType::Histogram => histogram_stages(options),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod chart_pipeline {
        use super::super::*;
        use crate::chart::data::chart_data;
        use crate::chart::testing::chart_rows;
        use datardo_shared::json::to_json;
        use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};

        fn options(value: Json) -> ChartOptions {
            serde_json::from_value(value).unwrap()
        }

        /// The stages as the card writes them: one line of mongosh syntax each.
        fn written(value: Json) -> Vec<String> {
            chart_stages(&options(value))
                .into_iter()
                .map(|stage| mongosh_value(&Json::Object(stage), WHOLE_VALUE))
                .collect()
        }

        const BAR_STAGES: [&str; 5] = [
            r#"{ $unwind: { path: "$status", preserveNullAndEmptyArrays: true } }"#,
            r#"{ $group: { _id: { x: "$status" }, v: { $sum: 1 } } }"#,
            r#"{ $group: { _id: "$_id.x", total: { $sum: "$v" }, items: { $push: { s: "$_id.s", v: "$v" } } } }"#,
            "{ $sort: { total: -1, _id: 1 } }",
            "{ $limit: 20 }",
        ];

        fn values(data: &crate::chart::data::ChartData) -> Json {
            to_json(&data.series[0].values)
        }

        #[test]
        fn gives_the_stages_of_a_bar_of_status_count_top_20() {
            assert_eq!(written(json!({ "type": "bar", "first": "status", "value": "count", "limit": 20 })), BAR_STAGES);
        }

        #[test]
        fn groups_by_category_and_series_with_the_sum_of_the_field() {
            let stages = written(json!({
                "type": "bar", "first": "status", "second": "total", "value": "sum", "series": "country", "limit": 20,
            }));
            assert_eq!(stages[1], r#"{ $group: { _id: { x: "$status", s: "$country" }, v: { $sum: "$total" } } }"#);
            assert_eq!(stages.len(), 5);
        }

        #[test]
        fn truncates_dates_by_month_and_puts_the_periods_of_a_bar_in_order_of_time_after_the_limit() {
            let stages =
                written(json!({ "type": "bar", "first": "createdAt", "value": "count", "unit": "month", "limit": 20 }));
            assert_eq!(
                stages[1],
                r#"{ $group: { _id: { x: { $dateTrunc: { date: "$createdAt", unit: "month" } } }, v: { $sum: 1 } } }"#
            );
            assert_eq!(stages[5], "{ $sort: { _id: 1 } }");
        }

        #[test]
        fn orders_a_line_by_category_and_takes_its_first_points_with_no_sixth_stage() {
            let stages = written(json!({
                "type": "line", "first": "createdAt", "second": "total", "value": "avg", "unit": "day", "limit": 500,
            }));
            assert!(stages[1].contains(r#"v: { $avg: "$total" }"#));
            assert_eq!(stages[3], "{ $sort: { _id: 1 } }");
            assert_eq!(stages[4], "{ $limit: 500 }");
            assert_eq!(stages.len(), 5);
        }

        #[test]
        fn gives_a_pie_of_status_the_stages_of_the_bar_with_limit_10() {
            let mut expected: Vec<&str> = BAR_STAGES[..4].to_vec();
            expected.push("{ $limit: 10 }");
            assert_eq!(written(json!({ "type": "pie", "first": "status", "value": "count", "limit": 10 })), expected);
        }

        #[test]
        fn samples_the_documents_of_a_scatter_whose_fields_are_numbers_or_dates() {
            assert_eq!(
                written(json!({
                    "type": "scatter", "first": "qty", "second": "total", "value": "count", "series": "status",
                    "limit": 1000,
                })),
                [
                    r#"{ $match: { qty: { $type: ["number", "date"] }, total: { $type: ["number", "date"] } } }"#,
                    "{ $sample: { size: 1000 } }",
                    r#"{ $project: { _id: 0, x: "$qty", y: "$total", s: "$status" } }"#,
                ]
            );
        }

        #[test]
        fn counts_the_documents_of_each_range_of_a_histogram() {
            assert_eq!(
                written(json!({ "type": "histogram", "first": "total", "value": "count", "limit": 20 })),
                [
                    r#"{ $match: { total: { $type: ["number", "date"] } } }"#,
                    r#"{ $project: { _id: 0, v: { $toDouble: "$total" }, d: { $eq: [{ $type: "$total" }, "date"] } } }"#,
                    r#"{ $setWindowFields: { output: { min: { $min: "$v" }, max: { $max: "$v" } } } }"#,
                    r#"{ $group: { _id: { $min: [19, { $floor: { $multiply: [{ $divide: [{ $subtract: ["$v", "$min"] }, { $max: [{ $subtract: ["$max", "$min"] }, 1e-300] }] }, 20] } }] }, count: { $sum: 1 }, min: { $first: "$min" }, max: { $first: "$max" }, dates: { $max: "$d" } } }"#,
                    "{ $sort: { _id: 1 } }",
                ]
            );
        }

        #[test]
        fn has_no_s_in_the_project_of_a_scatter_without_a_series() {
            let stages = chart_stages(&options(
                json!({ "type": "scatter", "first": "qty", "second": "total", "value": "count", "limit": 1000 }),
            ));
            assert_eq!(
                Json::Object(stages[2].clone()),
                json!({ "$project": { "_id": 0, "x": "$qty", "y": "$total" } })
            );
        }

        #[test]
        fn counts_a_2_b_1_and_no_value_1_for_tags_a_b_a_and_missing_recorded_from_mongodb_8_2() {
            let data = chart_data(
                &options(json!({ "type": "bar", "first": "tags", "value": "count", "limit": 20 })),
                &chart_rows("bar-tags"),
            )
            .unwrap();
            assert_eq!(data.labels, ["a", "(none)", "b"]);
            assert_eq!(values(&data), json!([2, 1, 1]));
        }

        #[test]
        fn counts_2_0_1_and_1_in_4_bins_over_0_10_60_and_100_100_is_in_the_last_range() {
            let data = chart_data(
                &options(json!({ "type": "histogram", "first": "total", "value": "count", "limit": 4 })),
                &chart_rows("histogram-4-bins"),
            )
            .unwrap();
            assert_eq!(values(&data), json!([2, 0, 1, 1]));
        }

        #[test]
        fn gives_one_range_holding_every_document_when_the_field_has_one_value() {
            let data = chart_data(
                &options(json!({ "type": "histogram", "first": "total", "value": "count", "limit": 4 })),
                &chart_rows("histogram-one-value"),
            )
            .unwrap();
            assert_eq!(data.labels, ["5"]);
            assert_eq!(values(&data), json!([3]));
        }

        #[test]
        fn gives_the_bars_of_a_bar_by_month_in_order_of_time_whatever_their_totals() {
            let data = chart_data(
                &options(
                    json!({ "type": "bar", "first": "createdAt", "value": "count", "unit": "month", "limit": 20 }),
                ),
                &chart_rows("bar-months"),
            )
            .unwrap();
            assert_eq!(data.labels, ["2024-01", "2024-02", "2024-03"]);
            assert_eq!(values(&data), json!([1, 3, 2]));
        }

        #[test]
        fn gives_one_category_with_two_entries_in_items_for_two_series_of_the_same_category() {
            let rows = chart_rows("bar-series");
            assert_eq!(rows[0]["_id"], json!("paid"));
            assert_eq!(rows[0]["items"][0]["s"], json!("FR"));
            assert_eq!(rows[0]["items"][1]["s"], json!("IT"));
        }

        #[test]
        fn holds_only_plain_values_strings_numbers_booleans_arrays_and_documents() {
            fn plain(value: &Json) -> bool {
                match value {
                    Json::String(_) | Json::Number(_) | Json::Bool(_) => true,
                    Json::Array(items) => items.iter().all(plain),
                    Json::Object(object) => object.values().all(plain),
                    Json::Null => false,
                }
            }
            let stages =
                chart_stages(&options(json!({ "type": "histogram", "first": "total", "value": "count", "limit": 20 })));
            assert!(stages.into_iter().all(|stage| plain(&Json::Object(stage))));
        }
    }
}
