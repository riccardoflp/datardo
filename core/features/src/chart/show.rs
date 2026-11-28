//! Ported from `src/features/chart/show.ts`
//! Feature: chart.show
//!
//! The Chart section of a collection tab: the type, its fields and options, **Draw**, the line of the chart and the
//! chart. The window draws the section (`src/features/chart/show.ts`); [`plan`] is what Go to starts: the active
//! collection tab shows its Chart section.

use super::options::first_input;
use super::text;
use super::types::{
    CHART_TYPES, CHART_VALUES, ChartInput, ChartType, ChartValue, DATE_UNITS, DateUnit, TypedLimit, chart_limit,
};
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::js::js_number_text;
use datardo_shared::state::Record;
use datardo_shared::state::tabs::{TabMemory, TabShows, active_tab_of};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The section's tab name, as `tab.activate` takes it.
pub const CHART_SECTION: &str = "chart";

/// **Data**: the documents of the filter, or the output of the pipeline.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ChartDataMode {
    Filter,
    Pipeline,
}

/// The limit as typed, as `String(limit)` writes it.
fn limit_text(limit: &TypedLimit) -> String {
    match limit {
        TypedLimit::Number(number) => js_number_text(*number),
        TypedLimit::Text(text) => text.clone(),
    }
}

/// The choices of the section as the tab keeps them (`TabMemory.choices`), by name.
#[must_use]
pub fn chart_choices(input: &ChartInput) -> Record<String> {
    let mut choices = Record::new();
    choices.insert("chartType", type_name(input.type_).to_owned());
    choices.insert("chartFirst", input.first.clone());
    choices.insert("chartSecond", input.second.clone());
    choices.insert("chartValue", input.value.name().to_owned());
    choices.insert("chartSeries", input.series.clone());
    choices.insert("chartUnit", input.unit.map_or_else(String::new, |unit| unit.name().to_owned()));
    choices.insert("chartLimit", limit_text(&input.limit));
    choices
}

/// The type as it is written: `bar`, `line`, `pie`, `scatter`, `histogram`.
fn type_name(type_: ChartType) -> &'static str {
    text::type_word(type_)
}

/// What the tab keeps once a chart is drawn: its other memory, with the choices of the section.
#[must_use]
pub fn kept_chart_memory(memory: Option<&TabMemory>, input: &ChartInput) -> TabMemory {
    let mut kept = memory.cloned().unwrap_or_default();
    let mut choices = kept.choices.take().unwrap_or_default();
    for (key, value) in chart_choices(input).iter() {
        choices.insert(key, value.clone());
    }
    kept.choices = Some(choices);
    kept
}

/// The input the tab kept, each choice that is missing or not valid as the section shows it at first.
#[must_use]
pub fn input_of_choices(choices: Option<&Record<String>>) -> ChartInput {
    let Some(choices) = choices.filter(|choices| choices.contains_key("chartType")) else {
        return first_input();
    };
    let named = |key: &str| choices.get(key).map(String::as_str);
    let type_ = CHART_TYPES
        .into_iter()
        .find(|each| Some(type_name(*each)) == named("chartType"))
        .unwrap_or(first_input().type_);
    let value =
        CHART_VALUES.into_iter().find(|each| Some(each.name()) == named("chartValue")).unwrap_or(ChartValue::Count);
    let unit: Option<DateUnit> = DATE_UNITS.into_iter().find(|each| Some(each.name()) == named("chartUnit"));
    ChartInput {
        type_,
        first: named("chartFirst").unwrap_or("").to_owned(),
        second: named("chartSecond").unwrap_or("").to_owned(),
        value,
        series: named("chartSeries").unwrap_or("").to_owned(),
        unit,
        limit: named("chartLimit")
            .map_or(TypedLimit::Number(chart_limit(type_).first), |limit| TypedLimit::Text(limit.to_owned())),
    }
}

fn show_plan(title: String, steps: Vec<Step>) -> Plan {
    Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after: Vec::new(),
    }
}

/// Feature: chart.show — Go to's **Chart**: the active collection tab shows its Chart section.
///
/// # Errors
///
/// Never: the plan is always decided.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let tab = active_tab_of(&context.state.tabs);
    let Some((tab, collection)) = tab.and_then(|tab| match &tab.shows {
        TabShows::Collection { collection, .. } => Some((tab, collection)),
        _ => None,
    }) else {
        return Ok(run(show_plan(text::SECTION.to_owned(), Vec::new())));
    };
    Ok(run(show_plan(
        text::show::plan(collection),
        vec![Step::App(AppStep {
            text: text::show::step(collection),
            on_failure: None,
            group: None,
            action: "tab.activate".to_owned(),
            args: json!({ "tab": tab.id.as_str(), "section": CHART_SECTION }),
        })],
    )))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "chart.show", plan };

#[cfg(test)]
mod tests {
    mod chart_show {
        use super::super::*;
        use crate::chart::options::first_input;
        use crate::chart::types::{ChartValue, DateUnit};
        use datardo_shared::feature::{Platform, StartedBy};
        use datardo_shared::ids::FeatureId;
        use datardo_shared::json::to_json;
        use datardo_shared::state::initial_state;
        use datardo_shared::state::tabs::Tab;
        use datardo_shared::target::Target;
        use serde_json::json;
        use std::sync::Arc;

        fn status_input() -> ChartInput {
            ChartInput { first: "status".to_owned(), ..first_input() }
        }

        fn context(with_tab: bool) -> Context {
            let mut state = initial_state();
            if with_tab {
                let tab: Tab = serde_json::from_value(json!({
                    "id": "t1",
                    "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                    "lastActive": 0,
                    "loaded": true
                }))
                .unwrap();
                state.tabs.active = Some(tab.id.clone());
                state.tabs.tabs = vec![tab];
            }
            Context {
                feature: FeatureId::from("chart.show"),
                now: 1_763_400_000_000.0,
                platform: Platform::Windows,
                started_by: StartedBy::User,
                place: None,
                target: Target::App,
                state: Arc::new(state),
                zone: datardo_shared::zone::LocalZone::UTC,
            }
        }

        #[test]
        fn shows_the_chart_section_of_the_active_collection_tab() {
            let outcome = to_json(&plan(&context(true), &Answers::new()).unwrap());
            assert_eq!(
                outcome["plan"]["steps"],
                json!([{
                    "kind": "app",
                    "text": "show the Chart section of orders",
                    "action": "tab.activate",
                    "args": { "tab": "t1", "section": "chart" }
                }])
            );
            let none = to_json(&plan(&context(false), &Answers::new()).unwrap());
            assert_eq!(none["plan"]["steps"], json!([]));
        }

        #[test]
        fn keeps_the_type_the_fields_and_the_options_with_the_tab_and_reads_them_back_the_same() {
            let input = ChartInput {
                type_: ChartType::Line,
                first: "createdAt".to_owned(),
                second: "total".to_owned(),
                value: ChartValue::Sum,
                series: "status".to_owned(),
                unit: Some(DateUnit::Month),
                limit: TypedLimit::Number(50.0),
            };
            let before = TabMemory {
                query: Some("{}".to_owned()),
                choices: Some(Record::new().with("codeLanguage", "go".to_owned())),
                ..TabMemory::default()
            };
            let memory = kept_chart_memory(Some(&before), &input);
            let choices = memory.choices.as_ref().unwrap();
            assert_eq!(choices.get("codeLanguage").map(String::as_str), Some("go"));
            assert_eq!(choices.get("chartType").map(String::as_str), Some("line"));
            assert_eq!(choices.get("chartUnit").map(String::as_str), Some("month"));
            assert_eq!(memory.query.as_deref(), Some("{}"));
            assert_eq!(
                input_of_choices(memory.choices.as_ref()),
                ChartInput { limit: TypedLimit::Text("50".to_owned()), ..input }
            );
            assert_eq!(
                input_of_choices(Some(&chart_choices(&status_input()))),
                ChartInput { limit: TypedLimit::Text("20".to_owned()), ..status_input() }
            );
            assert_eq!(input_of_choices(None), first_input());
            let donut = Record::new().with("chartType", "donut".to_owned());
            assert_eq!(input_of_choices(Some(&donut)).type_, ChartType::Bar);
        }
    }
}
