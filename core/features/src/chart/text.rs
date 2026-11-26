//! Ported from `src/features/chart/text.ts`
//! The text of the interface of the chart area, word for word as its cards write it (R10.1).

use super::types::{ChartType, ChartValue, DateUnit};
use datardo_shared::js::js_number_text;
use datardo_shared::text_units::group_thousands;

fn count(value: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(value), if value == 1.0 { one } else { many })
}

/// The name of the section.
pub const SECTION: &str = "Chart";
/// The name of a chart.
pub const CHART_NAME: &str = "Chart";
/// The name of the group of the types, for assistive technology.
pub const TYPES_LABEL: &str = "Chart type";
/// The name of the group of the options, for assistive technology.
pub const OPTIONS_LABEL: &str = "Fields and options";

/// The label and the hint of a type in the toolbar.
#[must_use]
pub fn type_label(type_: ChartType) -> (&'static str, &'static str) {
    match type_ {
        ChartType::Bar => ("Bar", "Count or measure per category"),
        ChartType::Line => ("Line", "Count or measure along a field, usually a date"),
        ChartType::Pie => ("Pie", "Share of each category"),
        ChartType::Scatter => ("Scatter", "Two number or date fields of a random sample of documents"),
        ChartType::Histogram => ("Histogram", "Distribution of a number or date field"),
    }
}

/// The type as a title of the Code section and a name of a picture says it: *bar chart*.
#[must_use]
pub fn type_word(type_: ChartType) -> &'static str {
    match type_ {
        ChartType::Bar => "bar",
        ChartType::Line => "line",
        ChartType::Pie => "pie",
        ChartType::Scatter => "scatter",
        ChartType::Histogram => "histogram",
    }
}

/// The control of the documents read.
pub mod data {
    /// Its label.
    pub const LABEL: &str = "Data";
    /// The filter.
    pub const FILTER: &str = "Filter";
    /// The pipeline.
    pub const PIPELINE: &str = "Pipeline";
}

/// `Aggregate: 3 stages (up to 2)`.
#[must_use]
pub fn pipeline_info(stages: f64, up_to: Option<f64>) -> String {
    if stages == 0.0 {
        return "Aggregate: no stages".to_owned();
    }
    let up_to = up_to.map_or_else(String::new, |up_to| format!(" (up to {})", js_number_text(up_to)));
    format!("Aggregate: {}{up_to}", count(stages, "stage", "stages"))
}

/// The Code section.
pub const CODE: &str = "Code";
/// The button that saves a picture.
pub const SAVE_PICTURE: &str = "Save picture…";
/// Its hint.
pub const SAVE_PICTURE_HINT: &str = "Save the chart as a PNG image";
/// The button that draws.
pub const DRAW: &str = "Draw";

/// The labels of the controls.
pub mod controls {
    /// The category.
    pub const CATEGORY: &str = "Category";
    /// The x axis.
    pub const X: &str = "X";
    /// The y axis.
    pub const Y: &str = "Y";
    /// The field measured.
    pub const FIELD: &str = "Field";
    /// The value.
    pub const VALUE: &str = "Value";
    /// The field of the value.
    pub const VALUE_FIELD: &str = "Field of the value";
    /// The unit of the dates.
    pub const UNIT: &str = "Unit of the dates";
    /// The series.
    pub const SERIES: &str = "Series";
    /// No series.
    pub const SERIES_NONE: &str = "none";
}

/// The choices of the unit; `None` is *exact values*.
#[must_use]
pub fn unit(unit: Option<DateUnit>) -> &'static str {
    match unit {
        None => "exact values",
        Some(DateUnit::Hour) => "by hour",
        Some(DateUnit::Day) => "by day",
        Some(DateUnit::Week) => "by week",
        Some(DateUnit::Month) => "by month",
        Some(DateUnit::Year) => "by year",
    }
}

/// The choices of **Value**.
#[must_use]
pub fn value(value: ChartValue) -> &'static str {
    match value {
        ChartValue::Count => "count",
        ChartValue::Sum => "sum of",
        ChartValue::Avg => "average of",
        ChartValue::Min => "minimum of",
        ChartValue::Max => "maximum of",
    }
}

/// What is wrong with the options.
pub mod wrong {
    use super::{ChartValue, js_number_text};

    /// No field of the categories.
    pub const CATEGORY: &str = "Choose the field of the categories";
    /// No field of the x axis.
    pub const X: &str = "Choose the field of the x axis";
    /// No field measured.
    pub const MEASURED: &str = "Choose the field to measure";
    /// No field of the y axis.
    pub const Y: &str = "Choose the field of the y axis";

    /// No field of the value; `count` needs none, and has the text of `sum`.
    #[must_use]
    pub fn value_field(value: ChartValue) -> &'static str {
        match value {
            ChartValue::Sum | ChartValue::Count => "Choose the field to sum",
            ChartValue::Avg => "Choose the field to average",
            ChartValue::Min => "Choose the field to min",
            ChartValue::Max => "Choose the field to max",
        }
    }

    /// The series field is not valid.
    pub const SERIES: &str = "The series field is not valid";

    /// `Top must be from 1 to 500`.
    #[must_use]
    pub fn limit(name: &str, most: f64) -> String {
        format!("{name} must be from 1 to {}", js_number_text(most))
    }
}

/// The states of the section.
pub mod states {
    /// Nothing drawn yet.
    pub const CHOOSE: &str = "Choose the fields of the chart, then Draw.";
    /// No documents.
    pub const NO_DOCUMENTS: &str = "No documents to chart.";

    /// No point of a Scatter.
    #[must_use]
    pub fn no_scatter(x: &str, y: &str) -> String {
        format!("No documents have numbers or dates in both {x} and {y}.")
    }

    /// No value of a Histogram.
    #[must_use]
    pub fn no_histogram(field: &str) -> String {
        format!("No documents have a number or a date in {field}.")
    }
}

/// The labels of values that are not there.
pub mod labels {
    /// No value.
    pub const NONE: &str = "(none)";
    /// An empty string.
    pub const EMPTY: &str = "(empty)";
}

/// The series of a count.
pub const DOCUMENTS: &str = "documents";

/// The series of a measure: `sum of total`; `count` has no measure, and is written `count of total`.
#[must_use]
pub fn measure(value: ChartValue, field: &str) -> String {
    format!("{} of {field}", value.name())
}

/// The title of an axis: `createdAt (month)`.
#[must_use]
pub fn axis(field: &str, unit: Option<DateUnit>) -> String {
    match unit {
        None => field.to_owned(),
        Some(unit) => format!("{field} ({})", unit.name()),
    }
}

/// The hint of a mark.
pub const CLICK_HINT: &str = "Click to show the documents";

/// The tips of the marks.
pub mod tips {
    use datardo_shared::js;

    /// What a slice of a pie says: its value and its share with one decimal, *700 (69.7%)*.
    #[must_use]
    pub fn slice(value: &str, share: f64) -> String {
        format!("{value} ({}%)", js::to_fixed(share, 1))
    }

    /// What a point of a scatter chart says, *qty 2, total 42.5*, with its series before it when there are several.
    #[must_use]
    pub fn point(x: &str, y: &str, series: Option<&str>) -> String {
        let series = series.map_or_else(String::new, |series| format!("{series}: "));
        format!("{series}{x}, {y}")
    }
}

/// The line of the chart.
pub mod line {
    use super::{count, group_thousands, js_number_text};

    /// `3 categories`, `20 categories (the top 20)`.
    #[must_use]
    pub fn categories(shown: f64, limit: f64) -> String {
        let top = if shown >= limit { format!(" (the top {})", group_thousands(limit)) } else { String::new() };
        format!("{}{top}", count(shown, "category", "categories"))
    }

    /// `3 points`, `500 points (the first 500)`.
    #[must_use]
    pub fn points(shown: f64, limit: f64) -> String {
        let first = if shown >= limit { format!(" (the first {})", group_thousands(limit)) } else { String::new() };
        format!("{}{first}", count(shown, "point", "points"))
    }

    /// `1,000 sampled documents`, `4 documents`.
    #[must_use]
    pub fn sampled(shown: f64, limit: f64) -> String {
        if shown >= limit {
            format!("{} sampled documents", group_thousands(shown))
        } else {
            count(shown, "document", "documents")
        }
    }

    /// `7 documents in 4 bins`.
    #[must_use]
    pub fn bins(documents: f64, bins: f64) -> String {
        format!("{} in {}", count(documents, "document", "documents"), count(bins, "bin", "bins"))
    }

    /// `2 more series not shown (the 12 largest are).`
    #[must_use]
    pub fn more_series(more: f64, most: f64) -> String {
        format!("{} more series not shown (the {} largest are).", group_thousands(more), js_number_text(most))
    }

    /// `31 ms`.
    #[must_use]
    pub fn time(milliseconds: f64) -> String {
        format!("{} ms", group_thousands(milliseconds))
    }
}

/// The refusals of the area.
pub mod refusals {
    use super::DateUnit;

    /// The filter does not parse.
    pub const INVALID_FILTER: &str = "Invalid query syntax — check the highlighted field.";

    /// A pipeline that writes.
    #[must_use]
    pub fn writes(stage: &str) -> String {
        format!("A pipeline ending with {stage} can't be charted: select an earlier stage.")
    }

    /// A Histogram before MongoDB 5.0.
    #[must_use]
    pub fn histogram_version(version: &str) -> String {
        format!("Histograms need MongoDB 5.0 or later: this deployment runs {version}.")
    }

    /// A unit of dates before MongoDB 5.0.
    #[must_use]
    pub fn unit_version(unit: DateUnit, version: &str) -> String {
        format!("Grouping dates by {} needs MongoDB 5.0 or later: this deployment runs {version}.", unit.name())
    }
}

/// Showing the documents of a mark.
pub mod mark {
    /// The plan's title.
    pub const TITLE: &str = "Show the documents";

    /// The filter is wrong.
    #[must_use]
    pub fn fix_filter(reason: &str) -> String {
        format!("Fix the filter first: {reason}")
    }

    /// The step.
    #[must_use]
    pub fn step(conditions: &str, collection: &str) -> String {
        format!("add {conditions} to the filter of {collection}")
    }
}

/// Saving the chart as a picture.
pub mod picture {
    /// The dialog's title.
    pub const TITLE: &str = "Save chart";
    /// The command's title.
    pub const COMMAND_TITLE: &str = "Save chart as picture…";
    /// The kind of file.
    pub const KIND: &str = "PNG image";
    /// The button.
    pub const BUTTON: &str = "Save";
    /// The plan's title.
    pub const PLAN: &str = "Save the chart as a picture";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "The file is written, and deleting it is up to the user.";

    /// It was saved.
    #[must_use]
    pub fn saved(path: &str) -> String {
        format!("Saved the chart to {path}.")
    }

    /// It could not be saved.
    #[must_use]
    pub fn could_not_save(reason: &str) -> String {
        format!("Could not save the chart: {reason}")
    }
}

/// Showing the section.
pub mod show {
    /// The plan's title.
    #[must_use]
    pub fn plan(collection: &str) -> String {
        format!("Show the Chart section of {collection}")
    }

    /// The step.
    #[must_use]
    pub fn step(collection: &str) -> String {
        format!("show the Chart section of {collection}")
    }
}

/// Why nothing is recorded.
pub const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";

/// The commands of the palette.
pub mod commands {
    /// Shows the section.
    pub const SHOW: &str = "Chart";
    /// Draws.
    pub const DRAW: &str = "Draw";
    /// Saves the picture.
    pub const SAVE_PICTURE: &str = "Save chart as picture…";
}
