//! Ported from `src/features/chart/show.ts`
//! Feature: chart.show
//!
//! The Chart section of a collection tab: the type, its fields and options, **Draw**, the line of the chart and the
//! chart. [`view`] says what the section shows from its state; [`plan`] is what Go to starts: the active collection
//! tab shows its Chart section.

use super::data::{ChartData, ChartDataKind, chart_line, typed_key};
use super::filter_from_mark::is_clickable;
use super::options::{ChartOptionsResult, chart_options, first_input};
use super::text;
use super::types::{
    CHART_TYPES, CHART_VALUES, ChartControl, ChartInput, ChartOptions, ChartType, ChartValue, DATE_UNITS, DateUnit,
    TypedLimit, chart_limit,
};
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::js::{js_entries, js_number_text};
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::state::Record;
use datardo_shared::state::tabs::{TabMemory, TabShows, active_tab_of};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;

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

/// A chart drawn: its options, what was drawn, how long it took, and **Data** when it was drawn.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DrawnChart {
    /// Its options.
    pub options: ChartOptions,
    /// What was drawn.
    pub data: ChartData,
    /// How long it took.
    #[serde(serialize_with = "serialize_js_number")]
    pub milliseconds: f64,
    /// **Data** when it was drawn.
    pub mode: ChartDataMode,
}

/// The enabled stages of the pipeline, and the stage shown when it is not the last (1 for the first).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionPipeline {
    /// The enabled stages.
    #[serde(serialize_with = "serialize_js_number")]
    pub enabled: f64,
    /// The stage shown, when it is not the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_to: Option<f64>,
}

/// What the section is drawn from: what the tab keeps, the pipeline of the tab, and the last draw.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ChartSectionState {
    /// What the controls hold.
    pub input: ChartInput,
    /// **Data**.
    pub mode: ChartDataMode,
    /// The pipeline of the tab.
    pub pipeline: SectionPipeline,
    /// The last draw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn: Option<DrawnChart>,
    /// Whether the aggregation runs now.
    pub running: bool,
    /// The message of the server's error of the last draw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Whether a draw was asked for with options that are wrong: the message is then shown and the control marked.
    pub checked: bool,
}

/// The control of a [`ControlView`]: a control `chart.options` marks, or the unit or the value.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ControlName {
    First,
    Second,
    Series,
    Limit,
    Unit,
    Value,
}

impl From<ChartControl> for ControlName {
    fn from(control: ChartControl) -> Self {
        match control {
            ChartControl::First => Self::First,
            ChartControl::Second => Self::Second,
            ChartControl::Series => Self::Series,
            ChartControl::Limit => Self::Limit,
        }
    }
}

/// What a control is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ControlKind {
    Field,
    Choice,
    Number,
}

/// A choice of a control.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ControlChoice {
    /// The value.
    pub value: String,
    /// What is shown.
    pub label: String,
}

/// A control of the second row.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ControlView {
    /// The control.
    pub control: ControlName,
    /// Its label.
    pub label: String,
    /// What it is.
    pub kind: ControlKind,
    /// What it holds.
    pub value: String,
    /// Its choices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<ControlChoice>>,
    /// Its placeholder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// Its hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Whether it is marked.
    pub marked: bool,
}

/// Where the legend is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Legend {
    None,
    Top,
    Right,
}

/// The role of the chart for assistive technology: always `img`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ChartRole {
    Img,
}

/// The chart as it is drawn.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartView {
    /// What is drawn.
    pub data: ChartData,
    /// The type.
    #[serde(rename = "type")]
    pub type_: ChartType,
    /// `img`.
    pub role: ChartRole,
    /// Its name.
    pub name: String,
    /// The title of the category axis.
    pub category_axis: String,
    /// The title of the value axis.
    pub value_axis: String,
    /// Where the legend is.
    pub legend: Legend,
    /// Whether its marks can be clicked.
    pub clickable: bool,
    /// The hint of a mark, when they can be clicked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click_hint: Option<String>,
    /// Whether it is dimmed.
    pub dimmed: bool,
}

/// A type of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TypeView {
    /// The type.
    #[serde(rename = "type")]
    pub type_: ChartType,
    /// Its label.
    pub label: String,
    /// Its hint.
    pub hint: String,
    /// Whether it is chosen.
    pub chosen: bool,
}

/// A choice of **Data**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DataChoice {
    /// The mode.
    pub mode: ChartDataMode,
    /// Its label.
    pub label: String,
    /// Whether it is chosen.
    pub chosen: bool,
}

/// The control **Data**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DataView {
    /// Its label.
    pub label: String,
    /// Its choices.
    pub choices: Vec<DataChoice>,
    /// What the pipeline is, with **Pipeline**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<String>,
}

/// **Code**: the card of `codegen.show` names no place for it yet, so it carries no element.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CodeView {
    /// Its label.
    pub label: String,
}

/// **Save picture…**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SavePictureView {
    /// Its label.
    pub label: String,
    /// Its hint.
    pub hint: String,
    /// Whether it is enabled.
    pub enabled: bool,
    /// `chart.save-picture@toolbar`.
    pub element: String,
}

/// **Draw**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DrawView {
    /// Its label.
    pub label: String,
    /// `chart.draw@toolbar`.
    pub element: String,
}

/// What the Chart section shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartSectionView {
    /// The types.
    pub types: Vec<TypeView>,
    /// **Data**.
    pub data: DataView,
    /// **Code**.
    pub code: CodeView,
    /// **Save picture…**.
    pub save_picture: SavePictureView,
    /// The controls of the second row.
    pub controls: Vec<ControlView>,
    /// **Draw**.
    pub draw: DrawView,
    /// The message of the options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The line of the chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// The text shown in place of the chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<ChartView>,
}

/// **Data** as the section is shown: **Pipeline** coming from **Aggregate**, **Filter** coming from **Find**.
#[must_use]
pub fn mode_of_query_bar(query_mode: &str) -> ChartDataMode {
    if query_mode == "aggregate" { ChartDataMode::Pipeline } else { ChartDataMode::Filter }
}

/// Whether a change draws again without **Draw**: the options are complete.
#[must_use]
pub fn is_complete(input: &ChartInput) -> bool {
    matches!(chart_options(input), ChartOptionsResult::Options { .. })
}

fn field_control(control: ChartControl, label: &str, value: &str, marked: Option<ChartControl>) -> ControlView {
    ControlView {
        control: control.into(),
        label: label.to_owned(),
        kind: ControlKind::Field,
        value: value.to_owned(),
        choices: None,
        placeholder: None,
        hint: None,
        marked: marked == Some(control),
    }
}

fn unit_control(input: &ChartInput) -> ControlView {
    let choices = std::iter::once(ControlChoice { value: String::new(), label: text::unit(None).to_owned() })
        .chain(
            DATE_UNITS
                .iter()
                .map(|unit| ControlChoice { value: unit.name().to_owned(), label: text::unit(Some(*unit)).to_owned() }),
        )
        .collect();
    ControlView {
        control: ControlName::Unit,
        label: text::controls::UNIT.to_owned(),
        kind: ControlKind::Choice,
        value: input.unit.map_or_else(String::new, |unit| unit.name().to_owned()),
        choices: Some(choices),
        placeholder: None,
        hint: None,
        marked: false,
    }
}

fn value_controls(input: &ChartInput, marked: Option<ChartControl>) -> Vec<ControlView> {
    let choices = CHART_VALUES
        .iter()
        .map(|value| ControlChoice { value: value.name().to_owned(), label: text::value(*value).to_owned() })
        .collect();
    let value = ControlView {
        control: ControlName::Value,
        label: text::controls::VALUE.to_owned(),
        kind: ControlKind::Choice,
        value: input.value.name().to_owned(),
        choices: Some(choices),
        placeholder: None,
        hint: None,
        marked: false,
    };
    if input.value == ChartValue::Count {
        vec![value]
    } else {
        vec![value, field_control(ChartControl::Second, text::controls::VALUE_FIELD, &input.second, marked)]
    }
}

fn series_control(input: &ChartInput, marked: Option<ChartControl>) -> ControlView {
    ControlView {
        placeholder: Some(text::controls::SERIES_NONE.to_owned()),
        ..field_control(ChartControl::Series, text::controls::SERIES, &input.series, marked)
    }
}

/// The limit as typed, as `String(limit)` writes it.
fn limit_text(limit: &TypedLimit) -> String {
    match limit {
        TypedLimit::Number(number) => js_number_text(*number),
        TypedLimit::Text(text) => text.clone(),
    }
}

fn limit_control(input: &ChartInput, marked: Option<ChartControl>) -> ControlView {
    let limit = chart_limit(input.type_);
    ControlView {
        control: ControlName::Limit,
        label: limit.name.to_owned(),
        kind: ControlKind::Number,
        value: limit_text(&input.limit),
        choices: None,
        placeholder: None,
        hint: Some(limit.hint.to_owned()),
        marked: marked == Some(ChartControl::Limit),
    }
}

/// The controls of the second row, in the order of the type.
#[must_use]
pub fn controls_of(input: &ChartInput, marked: Option<ChartControl>) -> Vec<ControlView> {
    match input.type_ {
        ChartType::Bar | ChartType::Line => {
            let mut controls = vec![
                field_control(ChartControl::First, text::controls::CATEGORY, &input.first, marked),
                unit_control(input),
            ];
            controls.extend(value_controls(input, marked));
            controls.push(series_control(input, marked));
            controls.push(limit_control(input, marked));
            controls
        }
        ChartType::Pie => {
            let mut controls = vec![field_control(ChartControl::First, text::controls::CATEGORY, &input.first, marked)];
            controls.extend(value_controls(input, marked));
            controls.push(limit_control(input, marked));
            controls
        }
        ChartType::Scatter => vec![
            field_control(ChartControl::First, text::controls::X, &input.first, marked),
            field_control(ChartControl::Second, text::controls::Y, &input.second, marked),
            series_control(input, marked),
            limit_control(input, marked),
        ],
        ChartType::Histogram => vec![
            field_control(ChartControl::First, text::controls::FIELD, &input.first, marked),
            limit_control(input, marked),
        ],
    }
}

fn legend_of(drawn: &DrawnChart) -> Legend {
    if drawn.options.type_ == ChartType::Pie {
        return Legend::Right;
    }
    let count =
        if drawn.data.kind == ChartDataKind::Scatter { drawn.data.points.len() } else { drawn.data.series.len() };
    if count > 1 { Legend::Top } else { Legend::None }
}

fn chart_view(drawn: &DrawnChart, dimmed: bool) -> ChartView {
    let options = &drawn.options;
    let clickable = is_clickable(options.type_, drawn.mode);
    let measure = if options.value == ChartValue::Count {
        text::DOCUMENTS.to_owned()
    } else {
        text::measure(options.value, options.second.as_deref().unwrap_or(""))
    };
    ChartView {
        data: drawn.data.clone(),
        type_: options.type_,
        role: ChartRole::Img,
        name: text::CHART_NAME.to_owned(),
        category_axis: text::axis(&options.first, options.unit),
        value_axis: if options.type_ == ChartType::Scatter {
            options.second.clone().unwrap_or_default()
        } else {
            measure
        },
        legend: legend_of(drawn),
        clickable,
        click_hint: clickable.then(|| text::CLICK_HINT.to_owned()),
        dimmed,
    }
}

fn pipeline_info(state: &ChartSectionState) -> Option<String> {
    (state.mode == ChartDataMode::Pipeline).then(|| text::pipeline_info(state.pipeline.enabled, state.pipeline.up_to))
}

/// What is shown under the controls: the message of the options, the line, and the text or the chart.
struct DrawnPart {
    message: Option<String>,
    line: Option<String>,
    state: Option<String>,
    chart: Option<ChartView>,
}

fn drawn_part(state: &ChartSectionState) -> DrawnPart {
    let message = match chart_options(&state.input) {
        ChartOptionsResult::Wrong { message, .. } if state.checked => Some(message),
        _ => None,
    };
    let Some(drawn) = &state.drawn else {
        let shown = (!state.running).then(|| state.error.clone().unwrap_or_else(|| text::states::CHOOSE.to_owned()));
        return DrawnPart { message, line: None, state: shown, chart: None };
    };
    let dimmed = state.running || state.error.is_some();
    let line = Some(chart_line(&drawn.data, drawn.milliseconds));
    match (&drawn.data.empty, &state.error) {
        (None, error) => DrawnPart { message, line, state: error.clone(), chart: Some(chart_view(drawn, dimmed)) },
        (Some(empty), None) => DrawnPart { message, line, state: Some(empty.clone()), chart: None },
        (Some(_), Some(error)) => DrawnPart { message, line, state: Some(error.clone()), chart: None },
    }
}

/// Feature: chart.show — what the Chart section shows.
#[must_use]
pub fn view(state: &ChartSectionState) -> ChartSectionView {
    let marked = match chart_options(&state.input) {
        ChartOptionsResult::Wrong { control, .. } if state.checked => Some(control),
        _ => None,
    };
    let DrawnPart { message, line, state: shown, chart } = drawn_part(state);
    ChartSectionView {
        types: CHART_TYPES
            .iter()
            .map(|type_| {
                let (label, hint) = text::type_label(*type_);
                TypeView {
                    type_: *type_,
                    label: label.to_owned(),
                    hint: hint.to_owned(),
                    chosen: *type_ == state.input.type_,
                }
            })
            .collect(),
        data: DataView {
            label: text::data::LABEL.to_owned(),
            choices: vec![
                DataChoice {
                    mode: ChartDataMode::Filter,
                    label: text::data::FILTER.to_owned(),
                    chosen: state.mode == ChartDataMode::Filter,
                },
                DataChoice {
                    mode: ChartDataMode::Pipeline,
                    label: text::data::PIPELINE.to_owned(),
                    chosen: state.mode == ChartDataMode::Pipeline,
                },
            ],
            info: pipeline_info(state),
        },
        code: CodeView { label: text::CODE.to_owned() },
        save_picture: SavePictureView {
            label: text::SAVE_PICTURE.to_owned(),
            hint: text::SAVE_PICTURE_HINT.to_owned(),
            enabled: state.drawn.as_ref().is_some_and(|drawn| drawn.data.empty.is_none()),
            element: "chart.save-picture@toolbar".to_owned(),
        },
        controls: controls_of(&state.input, marked),
        draw: DrawView { label: text::DRAW.to_owned(), element: "chart.draw@toolbar".to_owned() },
        message,
        line,
        state: shown,
        chart,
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

/// The paths seen, in the order they were first seen, and whether each held only documents.
#[derive(Default)]
struct SeenPaths {
    order: Vec<String>,
    only_documents: HashMap<String, bool>,
}

fn paths_of(value: &Json, prefix: &str, seen: &mut SeenPaths, depth: usize) {
    if depth > 4 {
        return;
    }
    match value {
        Json::Array(items) => {
            for each in items {
                paths_of(each, prefix, seen, depth + 1);
            }
        }
        Json::Object(object) => {
            for (key, inner) in js_entries(object) {
                let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                let document = is_plain_document(inner);
                let before = match seen.only_documents.get(&path) {
                    Some(before) => *before,
                    None => {
                        seen.order.push(path.clone());
                        true
                    }
                };
                seen.only_documents.insert(path.clone(), before && document);
                if document || inner.is_array() {
                    paths_of(inner, &path, seen, depth + 1);
                }
            }
        }
        _ => {}
    }
}

fn is_plain_document(value: &Json) -> bool {
    value.is_object() && typed_key(Some(value)).is_none()
}

/// What the section reads of a field of `query.field-hints`: its path and the names of the types seen.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct HintedField {
    /// The path.
    pub path: String,
    /// The types seen.
    pub types: Vec<String>,
}

/// The fields suggested in the section: with **Filter** those of the collection (`query.field-hints`), with
/// **Pipeline** those of the documents the stage shown puts out; never a field that holds only objects.
#[must_use]
pub fn suggested_fields(mode: ChartDataMode, hints: &[HintedField], documents: &[Json]) -> Vec<String> {
    if mode == ChartDataMode::Filter {
        return hints
            .iter()
            .filter(|hint| hint.types.iter().any(|type_| type_ != "object"))
            .map(|hint| hint.path.clone())
            .collect();
    }
    let mut seen = SeenPaths::default();
    for document in documents {
        paths_of(document, "", &mut seen, 0);
    }
    seen.order.into_iter().filter(|path| seen.only_documents.get(path) == Some(&false)).collect()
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
        use crate::chart::data::chart_data;
        use crate::chart::testing::int;
        use datardo_shared::feature::{Platform, StartedBy};
        use datardo_shared::ids::FeatureId;
        use datardo_shared::json::to_json;
        use datardo_shared::state::initial_state;
        use datardo_shared::state::tabs::Tab;
        use datardo_shared::target::Target;
        use std::sync::Arc;

        fn first() -> ChartSectionState {
            ChartSectionState {
                input: first_input(),
                mode: ChartDataMode::Filter,
                pipeline: SectionPipeline { enabled: 0.0, up_to: None },
                drawn: None,
                running: false,
                error: None,
                checked: false,
            }
        }

        fn status_input() -> ChartInput {
            ChartInput { first: "status".to_owned(), ..first_input() }
        }

        fn status_options() -> ChartOptions {
            ChartOptions {
                type_: ChartType::Bar,
                first: "status".to_owned(),
                second: None,
                value: ChartValue::Count,
                series: None,
                unit: None,
                limit: 20.0,
            }
        }

        fn drawn_state(mode: ChartDataMode) -> ChartSectionState {
            let data =
                chart_data(&status_options(), &[json!({ "_id": "paid", "total": int(7), "items": [{ "v": int(7) }] })])
                    .unwrap();
            ChartSectionState {
                input: status_input(),
                mode,
                drawn: Some(DrawnChart { options: status_options(), data, milliseconds: 31.0, mode }),
                ..first()
            }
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

        fn names(controls: &[ControlView]) -> Vec<Json> {
            controls.iter().map(|each| to_json(&each.control)).collect()
        }

        fn control(shown: &ChartSectionView, name: ControlName) -> Option<&ControlView> {
            shown.controls.iter().find(|each| each.control == name)
        }

        #[test]
        fn first_shows_a_bar_of_count_top_20_and_the_text_of_the_empty_state() {
            let shown = view(&first());
            assert_eq!(shown.types.iter().find(|each| each.chosen).map(|each| each.label.as_str()), Some("Bar"));
            assert_eq!(
                names(&shown.controls),
                [json!("first"), json!("unit"), json!("value"), json!("series"), json!("limit")]
            );
            assert_eq!(control(&shown, ControlName::Value).map(|each| each.value.as_str()), Some("count"));
            let limit = control(&shown, ControlName::Limit).unwrap();
            assert_eq!((limit.label.as_str(), limit.value.as_str()), ("Top", "20"));
            assert_eq!(shown.state.as_deref(), Some("Choose the fields of the chart, then Draw."));
            assert_eq!(shown.message, None);
            assert_eq!(shown.chart, None);
        }

        #[test]
        fn shows_the_field_of_the_value_only_when_the_value_is_not_count() {
            let count = ChartInput { value: ChartValue::Count, ..status_input() };
            assert!(!controls_of(&count, None).iter().any(|each| each.control == ControlName::Second));
            let sum = ChartInput { value: ChartValue::Sum, ..status_input() };
            assert_eq!(
                names(&controls_of(&sum, None)),
                [json!("first"), json!("unit"), json!("value"), json!("second"), json!("series"), json!("limit")]
            );
        }

        #[test]
        fn shows_the_controls_of_a_pie_a_scatter_and_a_histogram() {
            let pie = ChartInput { type_: ChartType::Pie, limit: TypedLimit::Number(10.0), ..status_input() };
            assert_eq!(names(&controls_of(&pie, None)), [json!("first"), json!("value"), json!("limit")]);
            let labels = |input: &ChartInput| -> Vec<String> {
                controls_of(input, None).into_iter().map(|each| each.label).collect()
            };
            let scatter = ChartInput { type_: ChartType::Scatter, limit: TypedLimit::Number(1000.0), ..status_input() };
            assert_eq!(labels(&scatter), ["X", "Y", "Series", "Sample"]);
            let histogram =
                ChartInput { type_: ChartType::Histogram, limit: TypedLimit::Number(20.0), ..status_input() };
            assert_eq!(labels(&histogram), ["Field", "Bins"]);
        }

        #[test]
        fn sets_data_to_pipeline_coming_from_aggregate_and_to_filter_coming_from_find() {
            assert_eq!(mode_of_query_bar("aggregate"), ChartDataMode::Pipeline);
            assert_eq!(mode_of_query_bar("find"), ChartDataMode::Filter);
        }

        #[test]
        fn draws_again_without_draw_only_when_the_options_are_complete() {
            assert!(!is_complete(&first_input()));
            assert!(is_complete(&status_input()));
        }

        #[test]
        fn shows_the_message_and_marks_the_control_of_options_that_are_wrong_once_draw_was_asked_for() {
            let shown = view(&ChartSectionState { checked: true, ..first() });
            assert_eq!(shown.message.as_deref(), Some("Choose the field of the categories"));
            assert_eq!(control(&shown, ControlName::First).map(|each| each.marked), Some(true));
        }

        #[test]
        fn enables_save_picture_once_a_chart_is_drawn() {
            let shown = view(&first());
            assert!(!shown.save_picture.enabled);
            assert_eq!(shown.save_picture.element, "chart.save-picture@toolbar");
            assert!(view(&drawn_state(ChartDataMode::Filter)).save_picture.enabled);
        }

        #[test]
        fn draws_the_chart_as_an_image_named_chart_with_its_line_clickable_for_a_filter() {
            let shown = view(&drawn_state(ChartDataMode::Filter));
            let chart = to_json(&shown.chart);
            assert_eq!(chart["role"], json!("img"));
            assert_eq!(chart["name"], json!("Chart"));
            assert_eq!(chart["clickable"], json!(true));
            assert_eq!(chart["legend"], json!("none"));
            assert_eq!(chart["dimmed"], json!(false));
            assert_eq!(chart["clickHint"], json!("Click to show the documents"));
            assert_eq!(shown.line.as_deref(), Some("1 category · 31 ms"));
            assert_eq!(shown.state, None);
            assert_eq!(view(&drawn_state(ChartDataMode::Pipeline)).chart.map(|chart| chart.clickable), Some(false));
        }

        #[test]
        fn dims_the_chart_while_it_is_drawn_again_and_shows_the_error_of_the_server() {
            let running = view(&ChartSectionState { running: true, ..drawn_state(ChartDataMode::Filter) });
            assert_eq!(running.chart.map(|chart| chart.dimmed), Some(true));
            let failed = view(&ChartSectionState {
                error: Some("PlanExecutor error: exceeded time limit".to_owned()),
                ..drawn_state(ChartDataMode::Filter)
            });
            assert_eq!(failed.state.as_deref(), Some("PlanExecutor error: exceeded time limit"));
            assert_eq!(failed.chart.map(|chart| chart.dimmed), Some(true));
        }

        #[test]
        fn shows_the_code_and_draw_buttons_by_their_elements() {
            let shown = view(&first());
            assert_eq!(to_json(&shown.code), json!({ "label": "Code" }));
            assert_eq!(to_json(&shown.draw), json!({ "label": "Draw", "element": "chart.draw@toolbar" }));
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
        fn shows_the_error_of_a_first_draw_in_place_of_the_text_of_the_empty_state() {
            let shown = view(&ChartSectionState { error: Some("not connected".to_owned()), ..first() });
            assert_eq!(shown.state.as_deref(), Some("not connected"));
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

        #[test]
        fn suggests_the_fields_of_the_collection_with_filter_and_those_of_the_stage_shown_with_pipeline_never_objects()
        {
            let hint = |path: &str, types: &[&str]| HintedField {
                path: path.to_owned(),
                types: types.iter().map(|each| (*each).to_owned()).collect(),
            };
            let hints = [
                hint("status", &["string"]),
                hint("address", &["object"]),
                hint("address.city", &["string"]),
                hint("mixed", &["object", "null"]),
            ];
            assert_eq!(suggested_fields(ChartDataMode::Filter, &hints, &[]), ["status", "address.city", "mixed"]);
            let documents =
                [json!({ "_id": "paid", "count": int(3), "by": { "city": "Rome" }, "items": [{ "sku": "a" }] })];
            assert_eq!(
                suggested_fields(ChartDataMode::Pipeline, &hints, &documents),
                ["_id", "count", "by.city", "items", "items.sku"]
            );
        }
    }
}
