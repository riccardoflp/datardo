//! Ported from `src/features/chart/data.ts`
//! Feature: chart.data
//!
//! From the documents the aggregation of `chart.pipeline` returns, in canonical Extended JSON, to what is drawn: the
//! labels, the series and their values or points, the condition of each mark for `chart.filter-from-mark`, and the
//! line of the chart.

use super::text;
use super::types::{ChartOptions, ChartType, ChartValue, DateUnit, JsonDocument};
use datardo_shared::feature::{Decided, Failure};
use datardo_shared::js;
use datardo_shared::js::js_number_text;
use datardo_shared::json::{Json, js_number};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::state::JsNumber;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use std::collections::HashMap;

/// At most this many series are drawn, the largest.
pub const MOST_SERIES: usize = 12;

/// Reads an optional JSON value that is there, `null` included: `{ "condition": null }` holds `Some(Json::Null)`.
fn present_json<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Json>, D::Error> {
    Json::deserialize(deserializer).map(Some)
}

/// One series of a Bar, Line or Pie: its name, its value for the filter, and a value per label.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ChartSeries {
    /// Its name.
    pub name: String,
    /// The condition on the series field of a mark of this series; absent without a series field.
    #[serde(default, deserialize_with = "present_json", skip_serializing_if = "Option::is_none")]
    pub condition: Option<Json>,
    /// `None` (`null`) where a Line has no point.
    pub values: Vec<Option<JsNumber>>,
}

/// A point of a Scatter, dates as their time.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Point {
    /// Along x.
    pub x: JsNumber,
    /// Along y.
    pub y: JsNumber,
}

/// One series of a Scatter: its points, dates as their time.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ScatterSeries {
    /// Its name.
    pub name: String,
    /// Its points.
    pub points: Vec<Point>,
}

/// What a chart draws: categories, or points.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ChartDataKind {
    Category,
    Scatter,
}

/// What is drawn.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartData {
    /// Categories or points.
    pub kind: ChartDataKind,
    /// The labels of the categories or of the ranges.
    pub labels: Vec<String>,
    /// The condition on the first field of the mark of each label, in canonical Extended JSON.
    pub conditions: Vec<Json>,
    /// The series of a Bar, Line, Pie or Histogram.
    pub series: Vec<ChartSeries>,
    /// The series of a Scatter.
    pub points: Vec<ScatterSeries>,
    /// Whether the categories (or x) read dates.
    pub x_dates: bool,
    /// Whether y reads dates.
    pub y_dates: bool,
    /// The line of the chart without its time: *3 categories*; empty when there is nothing to draw.
    pub summary: String,
    /// The text of the empty state, when there is nothing to draw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
}

const TYPED_KEYS: [&str; 16] = [
    "$oid",
    "$date",
    "$numberLong",
    "$numberDecimal",
    "$numberInt",
    "$numberDouble",
    "$binary",
    "$uuid",
    "$regularExpression",
    "$timestamp",
    "$minKey",
    "$maxKey",
    "$symbol",
    "$code",
    "$undefined",
    "$dbPointer",
];

/// The key of a value of a BSON type in Extended JSON (`$date`, `$oid`), or `None` for any other value.
#[must_use]
pub fn typed_key(value: Option<&Json>) -> Option<&str> {
    let Some(Json::Object(object)) = value else {
        return None;
    };
    // `Object.keys` puts the keys that are array indexes first, as JavaScript holds them.
    let first = js::js_keys(object).into_iter().next()?;
    (TYPED_KEYS.contains(&first.as_str()) && (object.len() == 1 || first == "$code")).then_some(first.as_str())
}

/// A number from a value: numbers of every type, a date as its time; `NaN` for anything else.
#[must_use]
pub fn number_of(value: Option<&Json>) -> f64 {
    if let Some(Json::Number(number)) = value {
        return number.as_f64().unwrap_or(f64::NAN);
    }
    let (Some(key), Some(Json::Object(object))) = (typed_key(value), value) else {
        return f64::NAN;
    };
    let inner = object.get(key);
    match key {
        "$date" => match inner {
            Some(Json::String(text)) => js::date_parse(text),
            Some(Json::Object(inner)) => js::json_to_number(inner.get("$numberLong")),
            inner => js::json_to_number(inner),
        },
        "$numberInt" | "$numberLong" | "$numberDouble" | "$numberDecimal" => js::json_to_number(inner),
        _ => f64::NAN,
    }
}

fn is_date(value: Option<&Json>) -> bool {
    typed_key(value) == Some("$date")
}

/// A date in canonical Extended JSON.
#[must_use]
pub fn date_value(time: f64) -> Json {
    json!({ "$date": { "$numberLong": js_number_text(time) } })
}

/// The ASCII text from one index to another, as JavaScript's `slice` cuts it.
fn slice(text: &str, from: usize, to: usize) -> &str {
    text.get(from.min(text.len())..to.min(text.len())).unwrap_or_default()
}

/// A date as a label: by its unit, or without one as the day at midnight UTC, else with the time. It fails where
/// JavaScript's `toISOString` throws: a time a `Date` does not hold.
///
/// # Errors
/// The time is not one a `Date` holds.
pub fn date_label(time: f64, unit: Option<DateUnit>) -> Decided<String> {
    let iso = js::iso_string(time).ok_or_else(|| Failure::new("Invalid time value"))?;
    Ok(match unit {
        Some(DateUnit::Year) => slice(&iso, 0, 4).to_owned(),
        Some(DateUnit::Month) => slice(&iso, 0, 7).to_owned(),
        Some(DateUnit::Week | DateUnit::Day) => slice(&iso, 0, 10).to_owned(),
        Some(DateUnit::Hour) => format!("{} {}", slice(&iso, 0, 10), slice(&iso, 11, 16)),
        None => {
            if iso.ends_with("T00:00:00.000Z") {
                slice(&iso, 0, 10).to_owned()
            } else {
                let spaced = iso.replacen('T', " ", 1);
                let cut = spaced.strip_suffix(":00.000Z").or_else(|| spaced.strip_suffix(".000Z")).unwrap_or(&spaced);
                cut.strip_suffix('Z').unwrap_or(cut).to_owned()
            }
        }
    })
}

/// A category or a series value as a label: *(none)*, *(empty)*, a string, a date by the unit, or mongosh syntax.
///
/// # Errors
/// A date beyond what a `Date` holds.
pub fn value_label(value: Option<&Json>, unit: Option<DateUnit>) -> Decided<String> {
    match value {
        None | Some(Json::Null) => Ok(text::labels::NONE.to_owned()),
        Some(Json::String(text)) => Ok(if text.is_empty() { text::labels::EMPTY.to_owned() } else { text.clone() }),
        Some(other) => {
            let time = number_of(value);
            if is_date(value) && time.is_finite() {
                date_label(time, unit)
            } else {
                Ok(mongosh_value(other, WHOLE_VALUE))
            }
        }
    }
}

/// The start of the next period, for a period of a unit that starts at `time` (UTC, weeks from Sunday).
#[must_use]
pub fn next_period(time: f64, unit: DateUnit) -> f64 {
    let valid = time.is_finite() && time.abs() <= 8.64e15;
    match unit {
        DateUnit::Year | DateUnit::Month if !valid => f64::NAN,
        DateUnit::Year => js::date_utc(js::utc_year_month(time).0 + 1, 0, 1, 0),
        DateUnit::Month => {
            let (year, month) = js::utc_year_month(time);
            js::date_utc(year, month + 1, 1, 0)
        }
        DateUnit::Week => time + 7.0 * 86_400_000.0,
        DateUnit::Day => time + 86_400_000.0,
        DateUnit::Hour => time + 3_600_000.0,
    }
}

/// The condition of a category: its value, `null` for *(none)*, or with a unit its period.
fn category_condition(value: Option<&Json>, unit: Option<DateUnit>) -> Json {
    let time = number_of(value);
    match unit {
        Some(unit) if is_date(value) && time.is_finite() => {
            json!({ "$gte": date_value(time), "$lt": date_value(next_period(time, unit)) })
        }
        _ => value.cloned().unwrap_or(Json::Null),
    }
}

/// A number of a range of a histogram: four significant digits, or as `1.23e+9` from a billion and below a thousandth.
#[must_use]
pub fn range_number(value: f64) -> String {
    let size = value.abs();
    if size != 0.0 && (size >= 1e9 || size < 1e-3) {
        return js::to_exponential(value, 2);
    }
    js::locale_significant(value, 4)
}

fn documents_of(rows: &[Json]) -> Vec<&JsonDocument> {
    rows.iter().filter_map(Json::as_object).collect()
}

/// Feature: chart.data — what is drawn for these options from the rows of the aggregation.
///
/// # Errors
/// A date beyond what a `Date` holds, as a label.
pub fn chart_data(options: &ChartOptions, rows: &[Json]) -> Decided<ChartData> {
    let documents = documents_of(rows);
    match options.type_ {
        ChartType::Histogram => histogram_data(options, &documents),
        ChartType::Scatter => scatter_data(options, &documents),
        ChartType::Bar | ChartType::Line | ChartType::Pie => category_data(options, &documents),
    }
}

fn nothing() -> ChartData {
    ChartData {
        kind: ChartDataKind::Category,
        labels: Vec::new(),
        conditions: Vec::new(),
        series: Vec::new(),
        points: Vec::new(),
        x_dates: false,
        y_dates: false,
        summary: String::new(),
        empty: None,
    }
}

fn numbers(values: &[f64]) -> Vec<Option<JsNumber>> {
    values.iter().map(|value| Some(JsNumber(*value))).collect()
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn histogram_data(options: &ChartOptions, rows: &[&JsonDocument]) -> Decided<ChartData> {
    let Some(first) = rows.first() else {
        return Ok(ChartData { empty: Some(text::states::no_histogram(&options.first)), ..nothing() });
    };
    let min = number_of(first.get("min"));
    let max = number_of(first.get("max"));
    let bins = options.limit;
    let width = (max - min) / bins;
    let length = if bins.is_finite() && bins > 0.0 { bins.floor() as usize } else { 0 };
    let mut counts = vec![0.0; length];
    for row in rows {
        let bin = number_of(row.get("_id"));
        if bin >= 0.0
            && bin < bins
            && bin.fract() == 0.0
            && let Some(count) = counts.get_mut(bin as usize)
        {
            *count = number_of(row.get("count"));
        }
    }
    let dates = first.get("dates") == Some(&Json::Bool(true));
    let label = |value: f64| -> Decided<String> {
        if dates {
            date_label(value, Some(if width >= 86_400_000.0 { DateUnit::Day } else { DateUnit::Hour }))
        } else {
            Ok(range_number(value))
        }
    };
    let bound = |value: f64| -> Json { if dates { date_value(value) } else { js_number(value) } };
    let documents: f64 = counts.iter().sum();
    let base = ChartData { x_dates: dates, ..nothing() };
    if width == 0.0 {
        return Ok(ChartData {
            labels: vec![label(min)?],
            conditions: vec![bound(min)],
            series: vec![ChartSeries {
                name: text::DOCUMENTS.to_owned(),
                condition: None,
                values: numbers(&[documents]),
            }],
            summary: text::line::bins(documents, 1.0),
            ..base
        });
    }
    let start = |index: usize| min + index as f64 * width;
    let last = length.saturating_sub(1);
    let mut labels = Vec::with_capacity(length);
    let mut conditions = Vec::with_capacity(length);
    for index in 0..length {
        let end = if index == last { max } else { start(index + 1) };
        labels.push(format!("{} – {}", label(start(index))?, label(end)?));
        conditions.push(if index == last {
            json!({ "$gte": bound(start(index)), "$lte": bound(max) })
        } else {
            json!({ "$gte": bound(start(index)), "$lt": bound(start(index + 1)) })
        });
    }
    Ok(ChartData {
        labels,
        conditions,
        series: vec![ChartSeries { name: text::DOCUMENTS.to_owned(), condition: None, values: numbers(&counts) }],
        summary: text::line::bins(documents, bins),
        ..base
    })
}

#[allow(clippy::cast_precision_loss)]
fn series_note(count: usize) -> Option<String> {
    (count > MOST_SERIES).then(|| text::line::more_series((count - MOST_SERIES) as f64, MOST_SERIES as f64))
}

fn joined(parts: &[Option<&str>]) -> String {
    parts.iter().flatten().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

#[allow(clippy::cast_precision_loss)]
fn scatter_data(options: &ChartOptions, rows: &[&JsonDocument]) -> Decided<ChartData> {
    let y = options.second.as_deref().unwrap_or_default();
    let mut groups: Vec<(String, Vec<Point>)> = Vec::new();
    let (mut x_dates, mut y_dates) = (false, false);
    for row in rows {
        let point = Point { x: JsNumber(number_of(row.get("x"))), y: JsNumber(number_of(row.get("y"))) };
        if !point.x.0.is_finite() || !point.y.0.is_finite() {
            continue;
        }
        x_dates = x_dates || is_date(row.get("x"));
        y_dates = y_dates || is_date(row.get("y"));
        let name = if options.series.is_none() { y.to_owned() } else { value_label(row.get("s"), None)? };
        match groups.iter_mut().find(|(each, _)| *each == name) {
            Some((_, points)) => points.push(point),
            None => groups.push((name, vec![point])),
        }
    }
    if groups.is_empty() {
        return Ok(ChartData {
            kind: ChartDataKind::Scatter,
            empty: Some(text::states::no_scatter(&options.first, y)),
            ..nothing()
        });
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.1.len()));
    let sampled = text::line::sampled(rows.len() as f64, options.limit);
    let note = series_note(groups.len());
    let summary = joined(&[Some(&sampled), note.as_deref()]);
    let points = groups.into_iter().take(MOST_SERIES).map(|(name, points)| ScatterSeries { name, points }).collect();
    Ok(ChartData { kind: ChartDataKind::Scatter, points, x_dates, y_dates, summary, ..nothing() })
}

/// The condition and the total of a series.
struct SeriesTotal {
    condition: Json,
    total: f64,
}

/// The totals of the series, in the order first seen.
#[derive(Default)]
struct Totals {
    entries: Vec<(String, SeriesTotal)>,
    index: HashMap<String, usize>,
}

#[allow(clippy::cast_precision_loss)]
fn category_data(options: &ChartOptions, rows: &[&JsonDocument]) -> Decided<ChartData> {
    if rows.is_empty() {
        return Ok(ChartData { empty: Some(text::states::NO_DOCUMENTS.to_owned()), ..nothing() });
    }
    let mut totals = Totals::default();
    let by_category = rows.iter().map(|row| category_values(options, row, &mut totals)).collect::<Decided<Vec<_>>>()?;
    let mut names: Vec<&(String, SeriesTotal)> = totals.entries.iter().collect();
    names.sort_by(|a, b| b.1.total.partial_cmp(&a.1.total).unwrap_or(std::cmp::Ordering::Equal));
    let measure = if options.value == ChartValue::Count {
        text::DOCUMENTS.to_owned()
    } else {
        text::measure(options.value, options.second.as_deref().unwrap_or_default())
    };
    let missing = if options.type_ == ChartType::Line { None } else { Some(JsNumber(0.0)) };
    let values_of = |name: &str| -> Vec<Option<JsNumber>> {
        by_category.iter().map(|values| values.get(name).map(|value| JsNumber(*value)).or(missing)).collect()
    };
    let series = if options.series.is_none() {
        vec![ChartSeries { name: measure, condition: None, values: values_of("") }]
    } else {
        names
            .iter()
            .take(MOST_SERIES)
            .map(|(name, total)| ChartSeries {
                name: name.clone(),
                condition: Some(total.condition.clone()),
                values: values_of(name),
            })
            .collect()
    };
    let shown = rows.len() as f64;
    let count = if options.type_ == ChartType::Line {
        text::line::points(shown, options.limit)
    } else {
        text::line::categories(shown, options.limit)
    };
    let note = if options.series.is_none() { None } else { series_note(names.len()) };
    Ok(ChartData {
        labels: rows.iter().map(|row| value_label(row.get("_id"), options.unit)).collect::<Decided<Vec<_>>>()?,
        conditions: rows.iter().map(|row| category_condition(row.get("_id"), options.unit)).collect(),
        series,
        x_dates: rows.iter().any(|row| is_date(row.get("_id"))),
        summary: joined(&[Some(&count), note.as_deref()]),
        ..nothing()
    })
}

/// The values of one category by series name (`""` without a series field), adding to the totals of the series.
fn category_values(options: &ChartOptions, row: &JsonDocument, totals: &mut Totals) -> Decided<HashMap<String, f64>> {
    let mut values = HashMap::new();
    let items = match row.get("items") {
        Some(Json::Array(items)) => items.as_slice(),
        _ => &[],
    };
    for item in items {
        let Json::Object(item) = item else {
            continue;
        };
        let value = number_of(item.get("v"));
        if !value.is_finite() {
            continue;
        }
        let name = if options.series.is_none() { String::new() } else { value_label(item.get("s"), None)? };
        values.insert(name.clone(), value);
        let at = match totals.index.get(&name) {
            Some(at) => *at,
            None => {
                let condition = item.get("s").cloned().unwrap_or(Json::Null);
                totals.index.insert(name.clone(), totals.entries.len());
                totals.entries.push((name, SeriesTotal { condition, total: 0.0 }));
                totals.entries.len() - 1
            }
        };
        if let Some((_, total)) = totals.entries.get_mut(at) {
            total.total += value.abs();
        }
    }
    Ok(values)
}

/// The line of the chart: what was drawn, the note about series, and the time, joined by ` · `.
#[must_use]
pub fn chart_line(data: &ChartData, milliseconds: f64) -> String {
    let time = text::line::time(milliseconds);
    joined(&[Some(&data.summary), Some(&time)])
}

#[cfg(test)]
mod tests {
    mod chart_data {
        use super::super::*;
        use crate::chart::testing::{chart_rows, date, int};
        use datardo_shared::json::to_json;

        fn options(value: Json) -> ChartOptions {
            serde_json::from_value(value).unwrap()
        }

        fn bar_of_status() -> Json {
            json!({ "type": "bar", "first": "status", "value": "count", "limit": 20 })
        }

        /// The options of a Bar of status, with the fields given.
        fn bar_with(overrides: Json) -> ChartOptions {
            let mut base = bar_of_status();
            for (key, value) in overrides.as_object().unwrap() {
                base[key] = value.clone();
            }
            options(base)
        }

        fn row(id: Json, total: i64, items: Json) -> Json {
            json!({ "_id": id, "total": int(total), "items": items })
        }

        fn data(options: &ChartOptions, rows: &[Json]) -> ChartData {
            chart_data(options, rows).unwrap()
        }

        fn conditions(options: &ChartOptions, rows: &[Json]) -> Vec<String> {
            data(options, rows).conditions.iter().map(|each| mongosh_value(each, WHOLE_VALUE)).collect()
        }

        fn series_values(data: &ChartData, index: usize) -> Json {
            to_json(&data.series[index].values)
        }

        #[test]
        fn draws_a_bar_of_status_labels_one_series_of_documents_conditions_and_the_line() {
            let rows = [
                row(json!("paid"), 700, json!([{ "v": int(700) }])),
                row(json!("new"), 300, json!([{ "v": int(300) }])),
                row(Json::Null, 4, json!([{ "v": int(4) }])),
            ];
            let data = data(&options(bar_of_status()), &rows);
            assert_eq!(data.labels, ["paid", "new", "(none)"]);
            assert_eq!(to_json(&data.series), json!([{ "name": "documents", "values": [700, 300, 4] }]));
            assert_eq!(data.conditions, [json!("paid"), json!("new"), Json::Null]);
            assert_eq!(data.summary, "3 categories");
        }

        #[test]
        fn labels_a_month_and_gives_its_period_as_the_condition() {
            let options = bar_with(json!({ "first": "createdAt", "unit": "month" }));
            let rows = [row(date("2024-01-01T00:00:00.000Z"), 12, json!([{ "v": int(12) }]))];
            assert_eq!(data(&options, &rows).labels, ["2024-01"]);
            assert_eq!(
                conditions(&options, &rows),
                [r#"{ $gte: ISODate("2024-01-01T00:00:00.000Z"), $lt: ISODate("2024-02-01T00:00:00.000Z") }"#]
            );
        }

        #[test]
        fn gives_one_series_per_value_of_the_series_field_the_largest_first() {
            let options = bar_with(json!({ "value": "sum", "second": "total", "series": "country" }));
            let rows = [
                row(json!("paid"), 90, json!([{ "s": "IT", "v": int(60) }, { "s": "FR", "v": int(30) }])),
                row(json!("new"), 5, json!([{ "s": "FR", "v": int(5) }])),
            ];
            let data = data(&options, &rows);
            assert_eq!(data.labels, ["paid", "new"]);
            assert_eq!(
                to_json(&data.series),
                json!([
                    { "name": "IT", "condition": "IT", "values": [60, 0] },
                    { "name": "FR", "condition": "FR", "values": [30, 5] },
                ])
            );
        }

        #[test]
        fn labels_the_4_ranges_of_a_histogram_over_0_to_100_with_their_conditions() {
            let options = options(json!({ "type": "histogram", "first": "total", "value": "count", "limit": 4 }));
            let rows = [
                json!({ "_id": int(0), "count": int(5), "min": int(0), "max": int(100), "dates": false }),
                json!({ "_id": int(3), "count": int(2), "min": int(0), "max": int(100), "dates": false }),
            ];
            let data = data(&options, &rows);
            assert_eq!(data.labels, ["0 – 25", "25 – 50", "50 – 75", "75 – 100"]);
            assert_eq!(series_values(&data, 0), json!([5, 0, 0, 2]));
            assert_eq!(
                conditions(&options, &rows),
                ["{ $gte: 0, $lt: 25 }", "{ $gte: 25, $lt: 50 }", "{ $gte: 50, $lt: 75 }", "{ $gte: 75, $lte: 100 }"]
            );
            assert_eq!(data.summary, "7 documents in 4 bins");
        }

        #[test]
        fn draws_one_bar_labelled_with_the_value_when_the_smallest_and_the_largest_are_equal() {
            let options = options(json!({ "type": "histogram", "first": "total", "value": "count", "limit": 4 }));
            let data = data(
                &options,
                &[json!({ "_id": int(0), "count": int(7), "min": int(5), "max": int(5), "dates": false })],
            );
            assert_eq!(data.labels, ["5"]);
            assert_eq!(series_values(&data, 0), json!([7]));
            assert_eq!(data.conditions, [json!(5)]);
            assert_eq!(data.summary, "7 documents in 1 bin");
        }

        #[test]
        fn ends_the_period_of_an_hour_an_hour_later_and_that_of_december_on_the_first_of_january() {
            let iso = |time: f64| js::iso_string(time).unwrap();
            let hour = js::date_parse("2024-03-10T13:00:00.000Z");
            assert_eq!(iso(next_period(hour, DateUnit::Hour)), "2024-03-10T14:00:00.000Z");
            let december = js::date_parse("2024-12-01T00:00:00.000Z");
            assert_eq!(iso(next_period(december, DateUnit::Month)), "2025-01-01T00:00:00.000Z");
            let week = js::date_parse("2024-03-10T00:00:00.000Z");
            assert_eq!(iso(next_period(week, DateUnit::Week)), "2024-03-17T00:00:00.000Z");
        }

        #[test]
        fn draws_the_12_largest_of_14_series_and_says_so_in_the_line() {
            let options = bar_with(json!({ "series": "country" }));
            let items: Vec<Json> =
                (0..14).map(|index| json!({ "s": format!("c{index}"), "v": int(index + 1) })).collect();
            let data = data(&options, &[row(json!("paid"), 105, Json::Array(items))]);
            assert_eq!(data.series.len(), 12);
            assert_eq!(data.series[0].name, "c13");
            assert_eq!(chart_line(&data, 31.0), "1 category · 2 more series not shown (the 12 largest are). · 31 ms");
        }

        #[test]
        fn leaves_no_point_of_a_line_where_a_series_has_no_value_and_a_bar_of_0_for_a_bar() {
            let line = json!({
                "type": "line", "first": "day", "value": "sum", "second": "total", "series": "country", "limit": 500,
            });
            let rows = chart_rows("line-series");
            let it_of = |data: &ChartData| to_json(&data.series.iter().find(|each| each.name == "IT").unwrap().values);
            assert_eq!(it_of(&data(&options(line.clone()), &rows)), json!([10, null, 12]));
            let mut bar = line;
            bar["type"] = json!("bar");
            assert_eq!(it_of(&data(&options(bar), &rows)), json!([10, 0, 12]));
        }

        #[test]
        fn leaves_out_a_row_of_a_scatter_whose_y_is_a_string_and_reads_dates_on_an_axis_at_their_time() {
            let options = options(
                json!({ "type": "scatter", "first": "qty", "second": "total", "value": "count", "limit": 1000 }),
            );
            let mut rows = chart_rows("scatter");
            rows.push(json!({ "x": int(4), "y": "not a number" }));
            let data = data(&options, &rows);
            assert_eq!(
                to_json(&data.points),
                json!([{
                    "name": "total",
                    "points": [
                        { "x": 3, "y": 30 },
                        { "x": js_number(js::date_parse("2024-01-01T00:00:00Z")), "y": 5 },
                        { "x": 2, "y": 42.5 },
                    ],
                }])
            );
            assert!(data.x_dates);
            assert!(!data.y_dates);
            assert_eq!(data.summary, "4 documents");
        }

        #[test]
        fn names_the_series_of_a_scatter_by_the_series_field_the_largest_first() {
            let options = options(json!({
                "type": "scatter", "first": "qty", "second": "total", "value": "count", "series": "status", "limit": 3,
            }));
            let data = data(&options, &chart_rows("scatter"));
            let names: Vec<&str> = data.points.iter().map(|each| each.name.as_str()).collect();
            assert_eq!(names, ["paid", "new"]);
            assert_eq!(data.summary, "3 sampled documents");
        }

        #[test]
        fn gives_a_long_a_decimal128_and_a_double_of_the_same_amount_the_same_height() {
            let options = bar_with(json!({ "first": "kind", "value": "sum", "second": "amount" }));
            let data = data(&options, &chart_rows("bar-amounts"));
            assert_eq!(data.labels, ["decimal", "double", "long"]);
            assert_eq!(to_json(&data.series), json!([{ "name": "sum of amount", "values": [5, 5, 5] }]));
        }

        #[test]
        fn reads_20_rows_of_the_limit_20_as_the_top_20_and_19_rows_as_19_categories() {
            let rows = |count: usize| -> Vec<Json> {
                (0..count).map(|index| row(json!(format!("s{index}")), 1, json!([{ "v": int(1) }]))).collect()
            };
            let bar = options(bar_of_status());
            assert_eq!(data(&bar, &rows(20)).summary, "20 categories (the top 20)");
            assert_eq!(data(&bar, &rows(19)).summary, "19 categories");
            assert_eq!(chart_line(&data(&bar, &rows(20)), 31.0), "20 categories (the top 20) · 31 ms");
        }

        #[test]
        fn gives_no_labels_and_the_text_of_the_empty_state_for_no_rows() {
            let bar = options(bar_of_status());
            let empty = data(&bar, &[]);
            assert!(empty.labels.is_empty());
            assert_eq!(empty.empty.as_deref(), Some("No documents to chart."));
            assert_eq!(chart_line(&data(&bar, &[]), 12.0), "12 ms");
            let scatter =
                options(json!({ "type": "scatter", "first": "qty", "second": "total", "value": "count", "limit": 10 }));
            assert_eq!(
                data(&scatter, &[]).empty.as_deref(),
                Some("No documents have numbers or dates in both qty and total.")
            );
            let histogram = options(json!({ "type": "histogram", "first": "total", "value": "count", "limit": 10 }));
            assert_eq!(data(&histogram, &[]).empty.as_deref(), Some("No documents have a number or a date in total."));
        }

        #[test]
        fn labels_values_of_every_kind_recorded_from_mongodb_8_2() {
            assert_eq!(
                data(&options(bar_of_status()), &chart_rows("bar-status")).labels,
                ["paid", "(none)", "(empty)", "new", r#"ObjectId("65f1c0de9a1b2c3d4e5f6a7b")"#, "true"]
            );
            let label = |value: Json, unit: Option<DateUnit>| value_label(Some(&value), unit).unwrap();
            assert_eq!(label(int(42), None), "42");
            assert_eq!(label(json!({}), None), "{}");
            assert_eq!(label(date("2024-03-10T00:00:00Z"), None), "2024-03-10");
            assert_eq!(label(date("2024-03-10T13:05:00Z"), None), "2024-03-10 13:05");
            assert_eq!(label(date("2024-03-10T13:00:00Z"), Some(DateUnit::Hour)), "2024-03-10 13:00");
            assert_eq!(label(date("2024-03-10T00:00:00Z"), Some(DateUnit::Year)), "2024");
        }

        #[test]
        fn writes_the_numbers_of_ranges_with_four_significant_digits_or_as_1_23e_9() {
            assert_eq!(range_number(1234.5), "1,235");
            assert_eq!(range_number(1_234_567_890.0), "1.23e+9");
            assert_eq!(range_number(0.0001), "1.00e-4");
            assert_eq!(range_number(0.0), "0");
        }

        #[test]
        fn labels_ranges_of_dates_as_days_when_a_range_is_a_day_or_more_recorded_from_mongodb_8_2() {
            let options = options(json!({ "type": "histogram", "first": "at", "value": "count", "limit": 2 }));
            let data = data(&options, &chart_rows("histogram-dates"));
            assert_eq!(data.labels, ["2024-01-01 – 2024-01-05", "2024-01-05 – 2024-01-09"]);
            assert!(data.x_dates);
            assert_eq!(
                data.conditions[1],
                json!({
                    "$gte": date_value(js::date_parse("2024-01-05T00:00:00Z")),
                    "$lte": date_value(js::date_parse("2024-01-09T00:00:00Z")),
                })
            );
        }
    }

    mod typed_key_order {
        use super::super::*;

        #[test]
        fn a_key_that_is_an_array_index_comes_first_as_object_keys_gives_it() {
            let value = json!({ "$code": "f()", "1": "x" });
            assert_eq!(typed_key(Some(&value)), None);
            let value = json!({ "$code": "f()", "$scope": {} });
            assert_eq!(typed_key(Some(&value)), Some("$code"));
        }
    }
}
