//! Ported from `src/features/schema/histogram.ts`
//! Feature: schema.histogram
//!
//! Divides the numbers or the dates of one type of a field into about twelve ranges with round bounds: a width of 1,
//! 2, 2.5, 5 or 10 times a power of ten for numbers (never 2.5 and never below 1 for whole numbers), and a width of the
//! clock or the calendar for dates, counted from 1970-01-01 UTC.

use datardo_shared::js;
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::js::js_number_text;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The types a histogram is drawn of.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum HistogramType {
    Int,
    Long,
    Double,
    Decimal,
    Date,
}

/// One range: `from` included, `to` excluded, as numbers (dates as milliseconds), and how many values are in it.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct HistogramRange {
    /// The first bound, included.
    #[serde(serialize_with = "serialize_js_number")]
    pub from: f64,
    /// The last bound, excluded.
    #[serde(serialize_with = "serialize_js_number")]
    pub to: f64,
    /// The values in it.
    pub count: u64,
}

/// About this many ranges: the raw width is the span divided by it.
pub const RANGES_WANTED: f64 = 12.0;

const SECOND: f64 = 1000.0;
const MINUTE: f64 = 60.0 * SECOND;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;

/// The widths of a date histogram, in order; beyond the last, a whole number of times 365 days.
pub const DATE_WIDTHS: [f64; 20] = [
    SECOND,
    5.0 * SECOND,
    15.0 * SECOND,
    30.0 * SECOND,
    MINUTE,
    5.0 * MINUTE,
    15.0 * MINUTE,
    30.0 * MINUTE,
    HOUR,
    3.0 * HOUR,
    6.0 * HOUR,
    12.0 * HOUR,
    DAY,
    2.0 * DAY,
    7.0 * DAY,
    14.0 * DAY,
    30.0 * DAY,
    91.0 * DAY,
    182.0 * DAY,
    365.0 * DAY,
];

/// A number rounded to 12 significant digits, so that `0.30000000000000004` is `0.3`.
#[must_use]
pub fn rounded_bound(value: f64) -> f64 {
    js::string_to_number(&js::to_precision(value, 12))
}

fn is_whole(type_: HistogramType) -> bool {
    matches!(type_, HistogramType::Int | HistogramType::Long)
}

/// The width of the ranges for a raw width.
#[must_use]
pub fn range_width(raw: f64, type_: HistogramType) -> f64 {
    if type_ == HistogramType::Date {
        return DATE_WIDTHS
            .iter()
            .copied()
            .find(|width| *width >= raw)
            .unwrap_or_else(|| (raw / (365.0 * DAY)).ceil() * 365.0 * DAY);
    }
    let magnitude = 10_f64.powf(raw.log10().floor());
    let scaled = raw / magnitude;
    let whole = is_whole(type_);
    let factor =
        [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().find(|each| scaled <= *each && (*each != 2.5 || !whole)).unwrap_or(10.0);
    let width = rounded_bound(factor * magnitude);
    if whole { js::math_max(1.0, width.ceil()) } else { width }
}

/// The index of the range of a value: the one whose bounds hold it, a value equal to a bound in the one it starts.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn range_index(value: f64, bounds: &[f64]) -> usize {
    let last = bounds.len().saturating_sub(2);
    let first = bounds.first().copied().unwrap_or(0.0);
    let second = bounds.get(1).copied().unwrap_or(1.0);
    let guess = js::math_max(0.0, js::math_min(last as f64, ((value - first) / (second - first)).floor()));
    let mut index = if guess.is_nan() { 0 } else { guess as usize };
    while index < last && value >= bounds.get(index + 1).copied().unwrap_or(f64::INFINITY) {
        index += 1;
    }
    while index > 0 && value < bounds.get(index).copied().unwrap_or(f64::NEG_INFINITY) {
        index -= 1;
    }
    index
}

/// Feature: schema.histogram — the ranges of the values of one type of one field, as numbers (dates as milliseconds).
/// The values must have their smallest below their largest; otherwise there are no ranges.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
pub fn ranges(values: &[f64], type_: HistogramType) -> Vec<HistogramRange> {
    let mut smallest = f64::INFINITY;
    let mut largest = f64::NEG_INFINITY;
    for value in values {
        smallest = js::math_min(smallest, *value);
        largest = js::math_max(largest, *value);
    }
    if smallest.partial_cmp(&largest) != Some(std::cmp::Ordering::Less) || !(largest - smallest).is_finite() {
        return Vec::new();
    }
    let width = range_width((largest - smallest) / RANGES_WANTED, type_);
    let start = (smallest / width).floor() * width;
    let length = ((largest - start) / width).floor() as usize + 1;
    let bounds: Vec<f64> = (0..=length)
        .map(|index| {
            let bound = start + index as f64 * width;
            if type_ == HistogramType::Date { bound } else { rounded_bound(bound) }
        })
        .collect();
    let mut counts = vec![0_u64; length];
    for value in values {
        if let Some(count) = counts.get_mut(range_index(*value, &bounds)) {
            *count += 1;
        }
    }
    counts
        .into_iter()
        .enumerate()
        .map(|(index, count)| HistogramRange {
            from: bounds.get(index).copied().unwrap_or(0.0),
            to: bounds.get(index + 1).copied().unwrap_or(0.0),
            count,
        })
        .collect()
}

/// A bound as a value of the field's type, for a condition and for the Schema section: a date as a date, a whole number
/// as an `Int32` (or an `Int64` beyond it), any other number as a `Double`.
#[must_use]
pub fn bound_value(bound: f64, type_: HistogramType) -> Json {
    let written = js_number_text(bound);
    if type_ == HistogramType::Date {
        return json!({ "$date": { "$numberLong": written } });
    }
    if !(bound.is_finite() && bound.fract() == 0.0) {
        return json!({ "$numberDouble": written });
    }
    if bound.abs() <= 2_147_483_647.0 {
        return json!({ "$numberInt": written });
    }
    if bound.abs() <= 9_007_199_254_740_991.0 {
        json!({ "$numberLong": written })
    } else {
        json!({ "$numberDouble": written })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::float_cmp)]
mod tests {
    mod schema_histogram {
        use super::super::*;
        use datardo_shared::js::{date_utc, iso_string};

        /// `count` values spread evenly from `from` to `to`, both included.
        fn spread(from: f64, to: f64, count: u32, whole: bool) -> Vec<f64> {
            (0..count)
                .map(|index| {
                    let value = from + ((to - from) * f64::from(index)) / f64::from(count - 1);
                    if whole { js::math_round(value) } else { value }
                })
                .collect()
        }

        fn bounds(values: &[f64], type_: HistogramType) -> Vec<String> {
            ranges(values, type_)
                .iter()
                .map(|range| format!("{} – {}", js_number_text(range.from), js_number_text(range.to)))
                .collect()
        }

        fn date_bounds(values: &[f64]) -> Vec<String> {
            let iso = |value: f64| iso_string(value).unwrap()[..10].to_owned();
            ranges(values, HistogramType::Date)
                .iter()
                .map(|range| format!("{} – {}", iso(range.from), iso(range.to)))
                .collect()
        }

        fn total(values: &[f64], type_: HistogramType) -> u64 {
            ranges(values, type_).iter().map(|range| range.count).sum()
        }

        fn ends(found: &[String]) -> [String; 2] {
            [found.first().cloned().unwrap(), found.last().cloned().unwrap()]
        }

        #[test]
        fn gives_100_int_values_from_18_to_77_a_width_of_5_and_13_ranges_15_20_to_75_80() {
            let values = spread(18.0, 77.0, 100, true);
            assert_eq!(range_width((77.0 - 18.0) / 12.0, HistogramType::Int), 5.0);
            let found = bounds(&values, HistogramType::Int);
            assert_eq!(found.len(), 13);
            assert_eq!(ends(&found), ["15 – 20", "75 – 80"]);
        }

        #[test]
        fn gives_100_double_values_from_1_to_37_63_a_width_of_5_and_8_ranges_0_5_to_35_40() {
            let found = bounds(&spread(1.0, 37.63, 100, false), HistogramType::Double);
            assert_eq!(range_width((37.63 - 1.0) / 12.0, HistogramType::Double), 5.0);
            assert_eq!(found.len(), 8);
            assert_eq!(ends(&found), ["0 – 5", "35 – 40"]);
        }

        #[test]
        fn gives_int_values_from_1000_to_1300_a_width_of_50_and_the_same_as_double_a_width_of_25() {
            let values = spread(1000.0, 1300.0, 31, true);
            let as_int = bounds(&values, HistogramType::Int);
            assert_eq!(as_int.len(), 7);
            assert_eq!(ends(&as_int), ["1000 – 1050", "1300 – 1350"]);
            let as_double = bounds(&values, HistogramType::Double);
            assert_eq!(as_double.len(), 13);
            assert_eq!(ends(&as_double), ["1000 – 1025", "1300 – 1325"]);
        }

        #[test]
        fn gives_double_values_from_0_02_to_0_98_a_width_of_0_1_and_10_ranges_0_0_1_to_0_9_1() {
            let found = bounds(&spread(0.02, 0.98, 49, false), HistogramType::Double);
            assert_eq!(found.len(), 10);
            assert_eq!(ends(&found), ["0 – 0.1", "0.9 – 1"]);
            assert!(found.contains(&"0.2 – 0.3".to_owned()));
            assert!(found.contains(&"0.6 – 0.7".to_owned()));
        }

        #[test]
        fn gives_100_dates_from_2024_01_01_to_2024_10_24_a_width_of_30_days_and_11_ranges() {
            let values = spread(date_utc(2024, 0, 1, 0), date_utc(2024, 9, 24, 0), 100, false);
            let found = ranges(&values, HistogramType::Date);
            assert_eq!(found[0].to - found[0].from, 30.0 * DAY);
            let written = date_bounds(&values);
            assert_eq!(written.len(), 11);
            assert_eq!(ends(&written), ["2023-12-19 – 2024-01-18", "2024-10-14 – 2024-11-13"]);
        }

        #[test]
        fn gives_dates_from_10_00_00_to_10_09_00_of_one_day_10_ranges_of_one_minute() {
            let start = date_utc(2024, 2, 1, 10);
            let values = spread(start, start + 9.0 * 60_000.0, 10, false);
            let found = ranges(&values, HistogramType::Date);
            assert_eq!(found.len(), 10);
            assert!(found.iter().enumerate().all(|(index, range)| {
                range.from == start + f64::from(u32::try_from(index).unwrap()) * 60_000.0
                    && range.to - range.from == 60_000.0
            }));
            assert!(found.iter().all(|range| range.count == 1));
        }

        #[test]
        fn counts_every_value_in_exactly_one_range() {
            let cases: Vec<(Vec<f64>, HistogramType)> = vec![
                (spread(18.0, 77.0, 100, true), HistogramType::Int),
                (spread(1.0, 37.63, 100, false), HistogramType::Double),
                (spread(0.02, 0.98, 49, false), HistogramType::Double),
                (spread(date_utc(2024, 0, 1, 0), date_utc(2024, 9, 24, 0), 100, false), HistogramType::Date),
                (vec![0.1, 0.2, 0.300_000_000_000_000_04, 0.4, 1.7, -3.2, 8.8], HistogramType::Double),
            ];
            for (values, type_) in cases {
                assert_eq!(total(&values, type_), values.len() as u64);
            }
        }

        #[test]
        fn counts_a_value_equal_to_a_bound_in_the_range_that_starts_with_it() {
            let found = ranges(&[18.0, 20.0, 25.0, 77.0], HistogramType::Int);
            let count = |from: f64| found.iter().find(|range| range.from == from).map(|range| range.count);
            assert_eq!(count(20.0), Some(1));
            assert_eq!(count(15.0), Some(1));
            assert_eq!(count(25.0), Some(1));
        }

        #[test]
        fn keeps_a_range_without_values_with_the_count_0() {
            let found = ranges(&[0.0, 100.0], HistogramType::Int);
            assert!(found.iter().any(|range| range.count == 0));
            assert_eq!(total(&[0.0, 100.0], HistogramType::Int), 2);
        }

        #[test]
        fn gives_int_values_from_1_to_15_the_width_2_never_1_25_or_2_5() {
            let found = ranges(&spread(1.0, 15.0, 15, true), HistogramType::Int);
            assert!(found.iter().all(|range| range.to - range.from == 2.0));
            assert_eq!(range_width(14.0 / 12.0, HistogramType::Double), 2.0);
            assert_eq!(range_width(0.1, HistogramType::Int), 1.0);
            assert_eq!(range_width(2.2, HistogramType::Int), 5.0);
            assert_eq!(range_width(2.2, HistogramType::Double), 2.5);
        }

        #[test]
        fn writes_bounds_such_as_0_30000000000000004_as_0_3() {
            assert_eq!(rounded_bound(0.1 + 0.2), 0.3);
            let found = ranges(&spread(0.02, 0.98, 49, false), HistogramType::Double);
            assert!(found.iter().any(|range| range.from == 0.3));
            assert!(found.iter().all(|range| js_number_text(range.from).len() <= 4));
        }

        #[test]
        fn gives_dates_30_years_apart_ranges_of_1_095_days() {
            let found = ranges(&[date_utc(1990, 0, 1, 0), date_utc(2020, 0, 1, 0)], HistogramType::Date);
            assert_eq!((found[0].to - found[0].from) / DAY, 1095.0);
        }

        #[test]
        fn gives_no_ranges_when_the_smallest_value_is_not_below_the_largest() {
            assert_eq!(ranges(&[5.0, 5.0, 5.0], HistogramType::Int), vec![]);
            assert_eq!(ranges(&[], HistogramType::Double), vec![]);
        }

        #[test]
        fn gives_a_bound_as_a_value_of_its_type() {
            assert_eq!(bound_value(15.0, HistogramType::Int), json!({ "$numberInt": "15" }));
            assert_eq!(bound_value(0.3, HistogramType::Double), json!({ "$numberDouble": "0.3" }));
            assert_eq!(bound_value(5_000_000_000.0, HistogramType::Long), json!({ "$numberLong": "5000000000" }));
            assert_eq!(
                bound_value(date_utc(2024, 0, 18, 0), HistogramType::Date),
                json!({ "$date": { "$numberLong": "1705536000000" } })
            );
        }
    }
}
