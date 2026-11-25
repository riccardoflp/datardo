//! Ported from `src/features/chart/options.ts`
//! Feature: chart.options
//!
//! What a chart is made from, what each type uses of it, and what is wrong with it: the fields without the spaces
//! around them, what the type does not use dropped, and the first thing wrong with the control it marks.

use super::text;
use super::types::{
    ChartControl, ChartInput, ChartOptions, ChartType, ChartValue, TypedLimit, chart_limit, is_category_type,
};
use crate::schema::js;
use datardo_shared::text_units::{is_js_space, js_trim};
use serde::{Deserialize, Serialize};

/// The options of a chart, or the first thing wrong with them and the control it marks.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ChartOptionsResult {
    /// The options.
    Options {
        /// The options.
        options: ChartOptions,
    },
    /// What is wrong.
    Wrong {
        /// The message.
        message: String,
        /// The control it marks.
        control: ChartControl,
    },
}

/// A field is valid when it has no space in it and does not start with `$`: `address.city` is, `first name` is not.
#[must_use]
pub fn is_valid_field(field: &str) -> bool {
    let field = js_trim(field);
    let mut characters = field.chars();
    match characters.next() {
        Some(first) if first != '$' && !is_js_space(first) => characters.all(|each| !is_js_space(each)),
        _ => false,
    }
}

/// The limit as typed, as a number: `NaN` when the field is empty or holds no number.
fn limit_number(limit: &TypedLimit) -> f64 {
    match limit {
        TypedLimit::Number(number) => *number,
        TypedLimit::Text(text) => {
            if js_trim(text).is_empty() {
                f64::NAN
            } else {
                js::string_to_number(js_trim(text))
            }
        }
    }
}

fn first_field_message(type_: ChartType) -> &'static str {
    match type_ {
        ChartType::Histogram => text::wrong::MEASURED,
        ChartType::Scatter => text::wrong::X,
        ChartType::Bar | ChartType::Line | ChartType::Pie => text::wrong::CATEGORY,
    }
}

fn wrong(message: impl Into<String>, control: ChartControl) -> Option<ChartOptionsResult> {
    Some(ChartOptionsResult::Wrong { message: message.into(), control })
}

fn wrong_with(input: &ChartInput) -> Option<ChartOptionsResult> {
    let (type_, value) = (input.type_, input.value);
    if !is_valid_field(&input.first) {
        return wrong(first_field_message(type_), ChartControl::First);
    }
    if type_ == ChartType::Scatter && !is_valid_field(&input.second) {
        return wrong(text::wrong::Y, ChartControl::Second);
    }
    if is_category_type(type_) && value != ChartValue::Count && !is_valid_field(&input.second) {
        return wrong(text::wrong::value_field(value), ChartControl::Second);
    }
    let uses_series = type_ != ChartType::Pie && type_ != ChartType::Histogram;
    if uses_series && !js_trim(&input.series).is_empty() && !is_valid_field(&input.series) {
        return wrong(text::wrong::SERIES, ChartControl::Series);
    }
    let limit = limit_number(&input.limit);
    let limits = chart_limit(type_);
    if !(limit.is_finite() && limit.fract() == 0.0) || limit < 1.0 || limit > limits.most {
        return wrong(text::wrong::limit(limits.name, limits.most), ChartControl::Limit);
    }
    None
}

/// Feature: chart.options — the options the type uses, or the first thing wrong with them.
#[must_use]
pub fn chart_options(input: &ChartInput) -> ChartOptionsResult {
    if let Some(wrong) = wrong_with(input) {
        return wrong;
    }
    let type_ = input.type_;
    let category = is_category_type(type_);
    let value = if category { input.value } else { ChartValue::Count };
    let series = if type_ == ChartType::Pie || type_ == ChartType::Histogram { "" } else { js_trim(&input.series) };
    let uses_second = type_ == ChartType::Scatter || (category && value != ChartValue::Count);
    let uses_unit = type_ == ChartType::Bar || type_ == ChartType::Line;
    ChartOptionsResult::Options {
        options: ChartOptions {
            type_,
            first: js_trim(&input.first).to_owned(),
            second: uses_second.then(|| js_trim(&input.second).to_owned()),
            value,
            series: (!series.is_empty()).then(|| series.to_owned()),
            unit: if uses_unit { input.unit } else { None },
            limit: limit_number(&input.limit),
        },
    }
}

/// The limit after the type changes: the limit typed stays, unless it was the old type's first value, was empty, or is
/// above the new type's most; then it is the new type's first value.
#[must_use]
pub fn limit_for_type(limit: &TypedLimit, from: ChartType, to: ChartType) -> TypedLimit {
    let typed = limit_number(limit);
    let empty = matches!(limit, TypedLimit::Text(text) if js_trim(text).is_empty());
    if empty || typed == chart_limit(from).first || typed > chart_limit(to).most {
        return TypedLimit::Number(chart_limit(to).first);
    }
    limit.clone()
}

/// The input of a chart the section shows at first: a Bar, **Value** at *count*, **Top** at 20.
#[must_use]
pub fn first_input() -> ChartInput {
    ChartInput {
        type_: ChartType::Bar,
        first: String::new(),
        second: String::new(),
        value: ChartValue::Count,
        series: String::new(),
        unit: None,
        limit: TypedLimit::Number(chart_limit(ChartType::Bar).first),
    }
}

/// The input after the type is chosen: the same fields, the limit as [`limit_for_type`] keeps it.
#[must_use]
pub fn with_type(input: &ChartInput, type_: ChartType) -> ChartInput {
    ChartInput { type_, limit: limit_for_type(&input.limit, input.type_, type_), ..input.clone() }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod chart_options {
        use super::super::*;
        use datardo_shared::json::{Json, to_json};
        use serde_json::json;

        /// The first input with the fields given, as JSON.
        fn input(overrides: Json) -> ChartInput {
            let mut input = to_json(&first_input());
            for (key, value) in overrides.as_object().unwrap() {
                input[key] = value.clone();
            }
            serde_json::from_value(input).unwrap()
        }

        fn options_of(overrides: Json) -> Json {
            to_json(&chart_options(&input(overrides)))
        }

        /// What `toMatchObject` checks: every field of the expected object is in the actual one, alike.
        fn matches(actual: &Json, expected: &Json) -> bool {
            match (actual, expected) {
                (Json::Object(actual), Json::Object(expected)) => {
                    expected.iter().all(|(key, value)| actual.get(key).is_some_and(|found| matches(found, value)))
                }
                _ => actual == expected,
            }
        }

        #[test]
        fn drops_a_second_field_left_from_before_on_a_bar_of_count() {
            assert_eq!(
                options_of(json!({ "first": "status", "second": "total" })),
                json!({ "kind": "options", "options": { "type": "bar", "first": "status", "value": "count", "limit": 20 } })
            );
        }

        #[test]
        fn drops_the_series_and_the_unit_of_a_pie() {
            assert_eq!(
                options_of(
                    json!({ "type": "pie", "first": "status", "series": "country", "unit": "day", "limit": 10 })
                ),
                json!({ "kind": "options", "options": { "type": "pie", "first": "status", "value": "count", "limit": 10 } })
            );
        }

        #[test]
        fn takes_the_fields_without_the_spaces_around_them() {
            assert!(matches(&options_of(json!({ "first": " status " })), &json!({ "options": { "first": "status" } })));
        }

        #[test]
        fn refuses_a_field_that_starts_with() {
            assert_eq!(
                options_of(json!({ "first": "$status" })),
                json!({ "kind": "wrong", "message": "Choose the field of the categories", "control": "first" })
            );
        }

        #[test]
        fn asks_for_the_field_to_average() {
            assert_eq!(
                options_of(json!({ "first": "status", "value": "avg" })),
                json!({ "kind": "wrong", "message": "Choose the field to average", "control": "second" })
            );
        }

        #[test]
        fn says_the_limit_of_a_pie_is_from_1_to_50() {
            assert_eq!(
                options_of(json!({ "type": "pie", "first": "status", "limit": 51 })),
                json!({ "kind": "wrong", "message": "Top must be from 1 to 50", "control": "limit" })
            );
        }

        #[test]
        fn keeps_or_replaces_the_limit_when_the_type_changes() {
            assert_eq!(with_type(&input(json!({ "limit": 20 })), ChartType::Pie).limit, TypedLimit::Number(10.0));
            assert_eq!(with_type(&input(json!({ "limit": 30 })), ChartType::Pie).limit, TypedLimit::Number(30.0));
            assert_eq!(with_type(&input(json!({ "limit": 300 })), ChartType::Pie).limit, TypedLimit::Number(10.0));
            assert_eq!(
                limit_for_type(&TypedLimit::Text(String::new()), ChartType::Bar, ChartType::Line),
                TypedLimit::Number(500.0)
            );
        }

        #[test]
        fn gives_each_message_of_the_table_for_its_case_marking_its_control() {
            let cases = [
                (json!({ "type": "line" }), "Choose the field of the categories", "first"),
                (json!({ "type": "pie" }), "Choose the field of the categories", "first"),
                (json!({ "type": "scatter", "limit": 1000 }), "Choose the field of the x axis", "first"),
                (json!({ "type": "histogram" }), "Choose the field to measure", "first"),
                (
                    json!({ "type": "scatter", "first": "qty", "limit": 1000 }),
                    "Choose the field of the y axis",
                    "second",
                ),
                (json!({ "first": "status", "value": "sum" }), "Choose the field to sum", "second"),
                (json!({ "first": "status", "value": "min" }), "Choose the field to min", "second"),
                (json!({ "first": "status", "value": "max" }), "Choose the field to max", "second"),
                (json!({ "first": "status", "series": "$country" }), "The series field is not valid", "series"),
                (json!({ "first": "status", "limit": 501 }), "Top must be from 1 to 500", "limit"),
                (json!({ "type": "line", "first": "at", "limit": 5001 }), "Points must be from 1 to 5000", "limit"),
                (
                    json!({ "type": "scatter", "first": "qty", "second": "total", "limit": 20001 }),
                    "Sample must be from 1 to 20000",
                    "limit",
                ),
                (json!({ "type": "histogram", "first": "total", "limit": 201 }), "Bins must be from 1 to 200", "limit"),
            ];
            for (overrides, message, control) in cases {
                assert_eq!(
                    options_of(overrides),
                    json!({ "kind": "wrong", "message": message, "control": control }),
                    "{message}"
                );
            }
        }

        #[test]
        fn refuses_a_limit_of_0_of_2_5_or_left_empty() {
            for limit in [json!(0), json!(2.5), json!(""), json!("  ")] {
                assert!(matches(
                    &options_of(json!({ "first": "status", "limit": limit })),
                    &json!({ "kind": "wrong", "control": "limit" })
                ));
            }
            assert!(matches(
                &options_of(json!({ "first": "status", "limit": "30" })),
                &json!({ "options": { "limit": 30 } })
            ));
        }

        #[test]
        fn takes_address_city_as_a_field_and_not_first_name() {
            assert!(is_valid_field("address.city"));
            assert!(!is_valid_field("first name"));
            assert!(matches(
                &options_of(json!({ "first": "first name" })),
                &json!({ "kind": "wrong", "control": "first" })
            ));
        }

        #[test]
        fn never_gives_a_histogram_a_series() {
            let histogram = with_type(&input(json!({ "first": "total", "series": "country" })), ChartType::Histogram);
            assert_eq!(
                to_json(&chart_options(&histogram)),
                json!({
                    "kind": "options",
                    "options": { "type": "histogram", "first": "total", "value": "count", "limit": 20 }
                })
            );
            let not_valid = ChartInput { series: "$not valid".to_owned(), ..histogram };
            assert!(matches(&to_json(&chart_options(&not_valid)), &json!({ "kind": "options" })));
        }
    }
}
