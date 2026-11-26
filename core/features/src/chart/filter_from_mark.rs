//! Ported from `src/features/chart/filter-from-mark.ts`
//! Feature: chart.filter-from-mark
//!
//! A click on a bar, a point of a line, a slice or a range adds its category, and its series, to the filter of the
//! query bar and shows the documents. It writes nothing to a deployment. The app step puts the filter in the bar of
//! the tab (`query.set-filter`, the action the schema area registers); the window then shows the Documents section in
//! **Find** and runs the query (`query.run`), which only the window can do with what it reads.

use super::data::typed_key;
use super::draw::parsed_text;
use super::show::ChartDataMode;
use super::text;
use super::types::{ChartType, JsonDocument, ParsedText};
use crate::aggregate::types::makers_of;
use crate::nav::types::start_args;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, Failure, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::json::{Json, to_json};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use serde::{Deserialize, Deserializer, Serialize};

/// The app action that puts a filter in the query bar of a collection tab, in **Find**, and makes the filter blink.
pub const SET_FILTER_ACTION: &str = "query.set-filter";

/// Reads an optional JSON value that is there, `null` included: `{ "series": null }` holds `Some(Json::Null)`.
fn present_json<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Json>, D::Error> {
    Json::deserialize(deserializer).map(Some)
}

/// The mark clicked: the condition of its category (`chart.data`), and the value of its series when there is one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Mark {
    /// The condition of its category.
    pub category: Json,
    /// Absent without a series field; `null` for *(none)*.
    #[serde(default, deserialize_with = "present_json", skip_serializing_if = "Option::is_none")]
    pub series: Option<Json>,
}

/// The chart as it was drawn: its type, its first field and its series field, and **Data** when it was drawn.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MarkChart {
    /// Its type.
    #[serde(rename = "type")]
    pub type_: ChartType,
    /// Its first field.
    pub first: String,
    /// Its series field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    /// **Data** when it was drawn.
    pub data: ChartDataMode,
}

/// What a click on a mark is started with.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MarkArgs {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The collection tab whose bar gets the filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    /// The chart as it was drawn.
    pub chart: MarkChart,
    /// The filter of the query bar, as `query.parse` gives it.
    pub filter: ParsedText,
    /// The mark clicked.
    pub mark: Mark,
}

/// Whether the marks of a chart can be clicked: a Bar, a Line, a Pie or a Histogram of the filter's documents.
#[must_use]
pub fn is_clickable(type_: ChartType, data: ChartDataMode) -> bool {
    type_ != ChartType::Scatter && data == ChartDataMode::Filter
}

/// A document of operators only: `{ $gte: 100 }`, not a value of a BSON type such as a date.
fn operators_of(value: Option<&Json>) -> Option<&JsonDocument> {
    let Some(Json::Object(document)) = value else {
        return None;
    };
    if typed_key(value).is_some() {
        return None;
    }
    (!document.is_empty() && document.keys().all(|key| key.starts_with('$'))).then_some(document)
}

/// A condition merged into a filter as the query bar merges a value dropped on it: operators on a field join the
/// operators already there, a value replaces what was there.
#[must_use]
pub fn merged_condition(filter: &JsonDocument, field: &str, condition: &Json) -> JsonDocument {
    let merged = match (operators_of(Some(condition)), operators_of(filter.get(field))) {
        (Some(added), Some(before)) => {
            let mut joined = before.clone();
            for (key, value) in added {
                joined.insert(key.clone(), value.clone());
            }
            Json::Object(joined)
        }
        _ => condition.clone(),
    };
    let mut after = filter.clone();
    after.insert(field.to_owned(), merged);
    after
}

/// The filter after the click: the condition of the category, then that of the series.
#[must_use]
pub fn filter_after_mark(filter: &JsonDocument, args: &MarkArgs) -> JsonDocument {
    let with_category = merged_condition(filter, &args.chart.first, &args.mark.category);
    match (&args.chart.series, &args.mark.series) {
        (Some(series), Some(value)) => merged_condition(&with_category, series, value),
        _ => with_category,
    }
}

/// The conditions a click adds, as the step says them: `status: "paid", country: "IT"`.
fn conditions_text(args: &MarkArgs) -> String {
    let added = mongosh_value(&Json::Object(filter_after_mark(&JsonDocument::new(), args)), WHOLE_VALUE);
    let added = added.strip_prefix("{ ").unwrap_or(&added);
    added.strip_suffix(" }").unwrap_or(added).to_owned()
}

fn empty_plan() -> Plan {
    Plan {
        title: text::mark::TITLE.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after: Vec::new(),
    }
}

/// Feature: chart.filter-from-mark — the plan of a click on a mark, from the mark and the filter of the query bar.
#[must_use]
pub fn plan_for(args: &MarkArgs) -> Outcome {
    if !is_clickable(args.chart.type_, args.chart.data) {
        return run(empty_plan());
    }
    let before = match &args.filter {
        ParsedText::Invalid { message } => {
            return refuse("chart.filter-from-mark/invalid-filter", text::mark::fix_filter(message));
        }
        ParsedText::Empty => JsonDocument::new(),
        ParsedText::Value { value: Json::Object(value) } => value.clone(),
        ParsedText::Value { .. } => {
            return refuse("chart.filter-from-mark/invalid-filter", text::mark::fix_filter("Filter must be an object"));
        }
    };
    let after = filter_after_mark(&before, args);
    let mut step_args = JsonDocument::new();
    step_args.insert("connection".to_owned(), Json::from(args.connection.as_str()));
    step_args.insert("database".to_owned(), Json::from(args.database.as_str()));
    step_args.insert("collection".to_owned(), Json::from(args.collection.as_str()));
    if let Some(tab) = &args.tab {
        step_args.insert("tab".to_owned(), Json::from(tab.as_str()));
    }
    let after = Json::Object(after);
    step_args.insert("filter".to_owned(), Json::from(mongosh_value(&after, WHOLE_VALUE)));
    step_args.insert("filterJson".to_owned(), after);
    run(Plan {
        steps: vec![Step::App(AppStep {
            text: text::mark::step(&conditions_text(args), &args.collection),
            on_failure: None,
            group: None,
            action: SET_FILTER_ACTION.to_owned(),
            args: Json::Object(step_args),
        })],
        ..empty_plan()
    })
}

/// Feature: chart.filter-from-mark — a click on a mark of the chart drawn. The window sends the filter of the bar as
/// typed, which is read here as `query.parse` reads it.
///
/// # Errors
///
/// When the arguments of a click on a mark are not those of a [`MarkArgs`] (a fault of the caller).
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let mut args = start_args(answers);
    if !matches!(args.get("chart"), Some(Json::Object(_))) || !matches!(args.get("mark"), Some(Json::Object(_))) {
        return Ok(run(empty_plan()));
    }
    if let Some(Json::String(typed)) = args.get("filter") {
        let filter = parsed_text(typed, &mut makers_of(context));
        args.insert("filter".to_owned(), to_json(&filter));
    }
    let args: MarkArgs = serde_json::from_value(Json::Object(args)).map_err(|error| {
        Failure::new(format!("chart.filter-from-mark needs the chart, the filter and the mark: {error}"))
    })?;
    Ok(plan_for(&args))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "chart.filter-from-mark", plan };

#[cfg(test)]
mod tests {
    mod chart_filter_from_mark {
        use super::super::*;
        use crate::chart::data::chart_data;
        use crate::chart::testing::{date, int};
        use crate::chart::types::{ChartOptions, ChartValue, DateUnit};
        use datardo_shared::feature::{Platform, StartedBy, first_answers};
        use datardo_shared::ids::FeatureId;
        use datardo_shared::state::initial_state;
        use datardo_shared::target::Target;
        use serde_json::json;
        use std::sync::Arc;

        fn context() -> Context {
            Context {
                feature: FeatureId::from("chart.filter-from-mark"),
                now: 1_763_400_000_000.0,
                platform: Platform::Windows,
                started_by: StartedBy::User,
                place: None,
                target: Target::App,
                state: Arc::new(initial_state()),
                zone: datardo_shared::zone::LocalZone::UTC,
            }
        }

        /// The arguments of a click, as JSON: the base of the tests with `overrides` over it.
        fn mark_args(overrides: Json) -> Json {
            let mut args = json!({
                "connection": "c-local",
                "database": "shop",
                "collection": "orders",
                "chart": { "type": "bar", "first": "status", "data": "filter" },
                "filter": { "kind": "empty" }
            });
            if let (Json::Object(base), Json::Object(more)) = (&mut args, overrides) {
                base.extend(more);
            }
            args
        }

        fn typed(args: &Json) -> MarkArgs {
            serde_json::from_value(args.clone()).unwrap()
        }

        fn filter_after(args: &Json) -> String {
            mongosh_value(&Json::Object(filter_after_mark(&JsonDocument::new(), &typed(args))), WHOLE_VALUE)
        }

        fn planned(args: Json) -> Json {
            to_json(&plan(&context(), &first_answers(args)).unwrap())
        }

        #[test]
        fn gives_the_filters_of_the_six_worked_examples() {
            assert_eq!(filter_after(&mark_args(json!({ "mark": { "category": "paid" } }))), r#"{ status: "paid" }"#);
            let series = mark_args(json!({
                "chart": { "type": "bar", "first": "status", "series": "country", "data": "filter" },
                "mark": { "category": "paid", "series": "IT" }
            }));
            assert_eq!(filter_after(&series), r#"{ status: "paid", country: "IT" }"#);
            let options = ChartOptions {
                type_: ChartType::Bar,
                first: "createdAt".to_owned(),
                second: None,
                value: ChartValue::Count,
                series: None,
                unit: Some(DateUnit::Week),
                limit: 20.0,
            };
            let weeks = chart_data(
                &options,
                &[json!({ "_id": date("2024-03-10T00:00:00.000Z"), "total": int(1), "items": [{ "v": int(1) }] })],
            )
            .unwrap();
            let condition = weeks.conditions.first().cloned().unwrap_or(Json::Null);
            assert_eq!(
                filter_after(&mark_args(json!({
                    "chart": { "type": "bar", "first": "createdAt", "data": "filter" },
                    "mark": { "category": condition }
                }))),
                r#"{ createdAt: { $gte: ISODate("2024-03-10T00:00:00.000Z"), $lt: ISODate("2024-03-17T00:00:00.000Z") } }"#
            );
            assert_eq!(
                filter_after(&mark_args(json!({
                    "chart": { "type": "histogram", "first": "total", "data": "filter" },
                    "mark": { "category": { "$gte": 75, "$lte": 100 } }
                }))),
                "{ total: { $gte: 75, $lte: 100 } }"
            );
            assert_eq!(filter_after(&mark_args(json!({ "mark": { "category": null } }))), "{ status: null }");
            assert_eq!(
                filter_after(&mark_args(json!({
                    "chart": { "type": "bar", "first": "tags", "data": "filter" },
                    "mark": { "category": "a" }
                }))),
                r#"{ tags: "a" }"#
            );
        }

        #[test]
        fn plans_one_app_step_that_puts_the_filter_in_the_query_bar_of_the_tab_the_window_then_runs_the_query() {
            assert_eq!(
                planned(mark_args(json!({ "tab": "t-3", "mark": { "category": "paid" } }))),
                json!({
                    "kind": "run",
                    "plan": {
                        "title": "Show the documents",
                        "steps": [{
                            "kind": "app",
                            "text": "add status: \"paid\" to the filter of orders",
                            "action": "query.set-filter",
                            "args": {
                                "connection": "c-local",
                                "database": "shop",
                                "collection": "orders",
                                "tab": "t-3",
                                "filter": "{ status: \"paid\" }",
                                "filterJson": { "status": "paid" }
                            }
                        }],
                        "danger": { "kind": "none" },
                        "undo": { "cannot": "Nothing is written to a deployment, so nothing is recorded." },
                        "publishes": false,
                        "after": []
                    }
                })
            );
        }

        #[test]
        fn adds_the_condition_to_the_filter_total_gte_100() {
            let args = mark_args(json!({
                "filter": { "kind": "value", "value": { "total": { "$gte": int(100) } } },
                "mark": { "category": "paid" }
            }));
            assert_eq!(
                planned(args)["plan"]["steps"][0]["args"]["filter"],
                json!("{ total: { $gte: 100 }, status: \"paid\" }")
            );
        }

        #[test]
        fn reads_the_filter_of_the_bar_as_typed_and_refuses_one_that_does_not_parse() {
            let typed = mark_args(json!({ "mark": { "category": "paid" }, "filter": "{ total: { $gte: 100 } }" }));
            assert_eq!(
                planned(typed.clone())["plan"]["steps"][0]["args"]["filter"],
                json!("{ total: { $gte: 100 }, status: \"paid\" }")
            );
            let broken = mark_args(json!({ "mark": { "category": "paid" }, "filter": "{ status: " }));
            let refused = planned(broken);
            assert_eq!(refused["kind"], json!("refuse"));
            assert_eq!(refused["code"], json!("chart.filter-from-mark/invalid-filter"));
        }

        #[test]
        fn joins_operators_on_a_field_and_replaces_a_value() {
            let before = match json!({ "total": { "$gte": int(100) }, "status": "new" }) {
                Json::Object(before) => before,
                _ => unreachable!(),
            };
            let histogram = typed(&mark_args(json!({
                "chart": { "type": "histogram", "first": "total", "data": "filter" },
                "mark": { "category": { "$lt": 250 } }
            })));
            assert_eq!(
                mongosh_value(&Json::Object(filter_after_mark(&before, &histogram)), WHOLE_VALUE),
                r#"{ total: { $gte: 100, $lt: 250 }, status: "new" }"#
            );
            let paid = typed(&mark_args(json!({ "mark": { "category": "paid" } })));
            assert_eq!(
                mongosh_value(&Json::Object(filter_after_mark(&before, &paid)), WHOLE_VALUE),
                r#"{ total: { $gte: 100 }, status: "paid" }"#
            );
        }

        #[test]
        fn does_nothing_for_a_chart_of_a_pipeline_or_a_scatter() {
            assert!(!is_clickable(ChartType::Bar, ChartDataMode::Pipeline));
            assert!(!is_clickable(ChartType::Scatter, ChartDataMode::Filter));
            assert!(is_clickable(ChartType::Pie, ChartDataMode::Filter));
            for chart in [
                json!({ "type": "bar", "first": "status", "data": "pipeline" }),
                json!({ "type": "scatter", "first": "qty", "data": "filter" }),
            ] {
                let outcome = planned(mark_args(json!({ "chart": chart, "mark": { "category": "paid" } })));
                assert_eq!(outcome["plan"]["steps"], json!([]));
            }
        }

        #[test]
        fn refuses_a_filter_that_is_not_valid() {
            let args = mark_args(json!({
                "filter": { "kind": "invalid", "message": "Unexpected end of input" },
                "mark": { "category": "paid" }
            }));
            assert_eq!(
                planned(args),
                json!({
                    "kind": "refuse",
                    "code": "chart.filter-from-mark/invalid-filter",
                    "message": "Fix the filter first: Unexpected end of input"
                })
            );
        }

        #[test]
        fn does_nothing_for_a_click_on_an_empty_part_of_the_chart() {
            assert_eq!(planned(json!({ "collection": "orders" }))["plan"]["steps"], json!([]));
        }

        #[test]
        fn writes_nothing_to_a_deployment_so_it_is_allowed_on_a_read_only_connection() {
            let outcome = planned(mark_args(json!({ "mark": { "category": "paid" } })));
            let steps = outcome["plan"]["steps"].as_array().unwrap();
            assert!(steps.iter().all(|step| step["kind"] == json!("app")));
        }
    }
}
