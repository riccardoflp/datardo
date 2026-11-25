//! Ported from `src/features/chart/types.ts`
//! What the chart area decides from and gives: the types of chart, what a chart is made from (`chart.options`), the
//! documents it reads (**Data**), and the texts of the query bar and of the pipeline as `query.parse` gives them.

use datardo_shared::json::{Json, JsonObject, js_number, serialize_js_number};
use serde::{Deserialize, Serialize, Serializer};

/// The types of chart, in the order of the toolbar.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ChartType {
    Bar,
    Line,
    Pie,
    Scatter,
    Histogram,
}

/// Every type of chart, in the order of the toolbar.
pub const CHART_TYPES: [ChartType; 5] =
    [ChartType::Bar, ChartType::Line, ChartType::Pie, ChartType::Scatter, ChartType::Histogram];

/// The value of each category: how many documents, or a measure of a field.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ChartValue {
    Count,
    Sum,
    Avg,
    Min,
    Max,
}

/// Every value, in the order of **Value**.
pub const CHART_VALUES: [ChartValue; 5] =
    [ChartValue::Count, ChartValue::Sum, ChartValue::Avg, ChartValue::Min, ChartValue::Max];

impl ChartValue {
    /// The value as it is written: `count`, `sum`, `avg`, `min`, `max`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Sum => "sum",
            Self::Avg => "avg",
            Self::Min => "min",
            Self::Max => "max",
        }
    }
}

/// The unit dates of the category are grouped by (`$dateTrunc`): UTC, weeks from Sunday.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum DateUnit {
    Hour,
    Day,
    Week,
    Month,
    Year,
}

/// Every unit, in the order of the control; *exact values* is no unit.
pub const DATE_UNITS: [DateUnit; 5] = [DateUnit::Hour, DateUnit::Day, DateUnit::Week, DateUnit::Month, DateUnit::Year];

impl DateUnit {
    /// The unit as it is written: `hour`, `day`, `week`, `month`, `year`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }
}

/// **Top**, **Points**, **Sample** or **Bins**, as typed: a number, or the text of the field.
#[derive(Clone, PartialEq, Debug, Deserialize)]
#[serde(untagged)]
pub enum TypedLimit {
    /// A number.
    Number(f64),
    /// The text of the field.
    Text(String),
}

impl Serialize for TypedLimit {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Number(number) => js_number(*number).serialize(serializer),
            Self::Text(text) => text.serialize(serializer),
        }
    }
}

/// What the controls of the section hold, as typed: the input of `chart.options`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ChartInput {
    /// The type.
    #[serde(rename = "type")]
    pub type_: ChartType,
    /// The category (Bar, Line, Pie), the x axis (Scatter) or the field measured (Histogram).
    pub first: String,
    /// The field of the value (Bar, Line, Pie), or the y axis (Scatter).
    pub second: String,
    /// The value.
    pub value: ChartValue,
    /// The series field.
    pub series: String,
    /// Absent for *exact values*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<DateUnit>,
    /// **Top**, **Points**, **Sample** or **Bins**, as typed.
    pub limit: TypedLimit,
}

/// The options a type uses, every field valid (`chart.options`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ChartOptions {
    /// The type.
    #[serde(rename = "type")]
    pub type_: ChartType,
    /// The category, the x axis or the field measured.
    pub first: String,
    /// Only for Scatter, and for a value other than `count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<String>,
    /// `count` for Scatter and Histogram.
    pub value: ChartValue,
    /// Never for Pie and Histogram.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    /// Only for Bar and Line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<DateUnit>,
    /// The limit.
    #[serde(serialize_with = "serialize_js_number")]
    pub limit: f64,
}

/// The limit of a type: its name, its first value, its most, and what it limits.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct ChartLimit {
    /// Its name.
    pub name: &'static str,
    /// Its first value.
    #[serde(serialize_with = "serialize_js_number")]
    pub first: f64,
    /// Its most.
    #[serde(serialize_with = "serialize_js_number")]
    pub most: f64,
    /// What it limits.
    pub hint: &'static str,
}

/// The limit of a type (`chart.options`).
#[must_use]
pub fn chart_limit(type_: ChartType) -> ChartLimit {
    match type_ {
        ChartType::Bar => {
            ChartLimit { name: "Top", first: 20.0, most: 500.0, hint: "The categories with the largest values" }
        }
        ChartType::Pie => {
            ChartLimit { name: "Top", first: 10.0, most: 50.0, hint: "The categories with the largest values" }
        }
        ChartType::Line => {
            ChartLimit { name: "Points", first: 500.0, most: 5000.0, hint: "The first points along the category" }
        }
        ChartType::Scatter => {
            ChartLimit { name: "Sample", first: 1000.0, most: 20000.0, hint: "Documents in the random sample" }
        }
        ChartType::Histogram => ChartLimit { name: "Bins", first: 20.0, most: 200.0, hint: "Number of bins" },
    }
}

/// Whether a type groups documents by a category: Bar, Line and Pie.
#[must_use]
pub fn is_category_type(type_: ChartType) -> bool {
    matches!(type_, ChartType::Bar | ChartType::Line | ChartType::Pie)
}

/// A text of the query bar or the body of a stage, as `query.parse` gives it: nothing typed, a value in canonical
/// Extended JSON, or the parser's message.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ParsedText {
    /// Nothing typed.
    Empty,
    /// A value.
    Value {
        /// The value, canonical Extended JSON.
        value: Json,
    },
    /// What the parser says.
    Invalid {
        /// The message.
        message: String,
    },
}

/// A stage of the pipeline editor: its name (`$match`), its body as parsed, and whether it is enabled.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct EditorStage {
    /// Its name.
    pub name: String,
    /// Its body as parsed.
    pub body: ParsedText,
    /// Whether it is enabled.
    pub enabled: bool,
}

/// The documents a chart reads (**Data**): those of the filter of the query bar, or the output of the pipeline of the
/// tab up to the stage shown (an index of `stages`, disabled stages included).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ChartSource {
    /// The filter of the query bar.
    Filter {
        /// The filter as parsed.
        filter: ParsedText,
    },
    /// The pipeline of the tab.
    Pipeline {
        /// Its stages.
        stages: Vec<EditorStage>,
        /// The stage shown.
        shown: u32,
    },
}

/// The control of the section a message of `chart.options` marks.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ChartControl {
    First,
    Second,
    Series,
    Limit,
}

/// A document of Extended JSON.
pub type JsonDocument = JsonObject;

/// Whether a value is a document of Extended JSON (not an array, not null).
#[must_use]
pub fn is_json_document(value: Option<&Json>) -> bool {
    matches!(value, Some(Json::Object(_)))
}
