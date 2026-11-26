//! Ported from `src/features/table/format-field.ts`
//! Feature: table.format-field
//!
//! Which color a value of the field gets from a field rule (green and red for booleans, a place on a scale for numbers
//! and dates, a color per value with the values pinned to a color and the palette of the others), and what the rule's
//! legend shows for a page.

use super::text;
use super::types::Document;
use crate::js_like::{number_of_text, serialize_opt_js_number};
use crate::query::format::{Layout, formatted_value};
use crate::query::mongosh::ejson::{BsonType, bson_type, date_milliseconds, number_of, subdocument};
use datardo_shared::formatting_rules::{FieldMode, FieldPalette, FieldRule, PRESET_COLORS, PresetColor};
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// A scale between two presets: `share` of the second, from 0 to 1, mixed into the first.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Toward {
    /// The second color.
    pub color: PresetColor,
    /// How much of it, from 0 to 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub share: f64,
}

/// What a rule gives a row or a cell.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct FormatPaint {
    /// The color.
    pub color: PresetColor,
    /// How strong the color is, from 0 to 1; absent: the usual share of a row or a cell.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub strength: Option<f64>,
    /// A scale between two presets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toward: Option<Toward>,
    /// A pinned value among the shades of its own color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outlined: Option<bool>,
}

impl FormatPaint {
    /// A color alone.
    #[must_use]
    pub const fn of(color: PresetColor) -> Self {
        Self { color, strength: None, toward: None, outlined: None }
    }

    /// A color of a strength.
    #[must_use]
    pub const fn strong(color: PresetColor, strength: f64) -> Self {
        Self { color, strength: Some(strength), toward: None, outlined: None }
    }
}

/// The colors of the palette `all`: the presets but gray, which reads as no color.
#[must_use]
pub fn value_colors() -> Vec<PresetColor> {
    PRESET_COLORS.into_iter().filter(|color| *color != PresetColor::Gray).collect()
}

/// The strengths of the five shades of one color, from the faintest.
pub const SHADES: [f64; 5] = [0.1, 0.325, 0.55, 0.775, 1.0];

/// The values a legend lists at most *(as in Mongoster)*; the others are still colored.
pub const MOST_LEGEND_ENTRIES: usize = 60;

/// The strength of a scale between two colors, and of true and false.
const FLAT_STRENGTH: f64 = 0.6;

/// A field rule on a page: `auto` decided, and the ends of a scale, the rule's own or the page's.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct FieldOnPage {
    /// The mode.
    pub mode: FieldMode,
    /// The low end of the scale.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// The high end of the scale.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// The values of the scale are dates, and its ends their milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dates: Option<bool>,
}

fn number_value(value: &Json) -> Option<f64> {
    let number = match bson_type(value) {
        BsonType::Int | BsonType::Long | BsonType::Double | BsonType::Decimal => number_of(Some(value)),
        _ => None,
    };
    number.filter(|number| number.is_finite())
}

fn date_value(value: &Json) -> Option<f64> {
    let milliseconds = if bson_type(value) == BsonType::Date {
        date_milliseconds(value).map_or(f64::NAN, |digits| number_of_text(&digits))
    } else {
        f64::NAN
    };
    milliseconds.is_finite().then_some(milliseconds)
}

/// What a scale places: a number, or a date as its milliseconds.
#[must_use]
pub fn scalar_of(value: &Json) -> Option<f64> {
    number_value(value).or_else(|| date_value(value))
}

fn walk(value: &Json, path: &[&str], found: &mut Vec<Json>) {
    match path.split_first() {
        None => {
            if !value.is_null() {
                found.push(value.clone());
            }
        }
        Some((segment, rest)) => {
            if let Json::Array(elements) = value {
                for element in elements {
                    walk(element, path, found);
                }
            } else if let Some(inner) = subdocument(Some(value)).and_then(|document| document.get(*segment)) {
                walk(inner, rest, found);
            }
        }
    }
}

/// The values of a field in a document: through sub-documents and through arrays, one value per element, as the table
/// shows them once the array is expanded; an array that is the field's value is one value; missing and `null` are
/// left out.
#[must_use]
pub fn values_of_field(document: &Json, field: &str) -> Vec<Json> {
    let path: Vec<&str> = field.split('.').collect();
    let mut found = Vec::new();
    walk(document, &path, &mut found);
    found
}

/// The mode `auto` takes for values: all booleans `boolean`, all numbers or all dates `scale`, else `values`.
#[must_use]
pub fn auto_mode(values: &[Json]) -> FieldMode {
    if values.is_empty() {
        return FieldMode::Values;
    }
    if values.iter().all(Json::is_boolean) {
        return FieldMode::Boolean;
    }
    let scale = values.iter().all(|value| number_value(value).is_some())
        || values.iter().all(|value| date_value(value).is_some());
    if scale { FieldMode::Scale } else { FieldMode::Values }
}

fn page_values(rule: &FieldRule, documents: &[Document]) -> Vec<Json> {
    documents.iter().flat_map(|document| values_of_field(&Json::Object(document.clone()), &rule.field)).collect()
}

/// A field rule on a page of documents: its mode, and the ends of its scale it does not have taken from the page.
#[must_use]
pub fn field_on_page(rule: &FieldRule, documents: &[Document]) -> FieldOnPage {
    let values = page_values(rule, documents);
    let mode = rule.mode.field_mode().unwrap_or_else(|| auto_mode(&values));
    if mode != FieldMode::Scale {
        return FieldOnPage { mode, min: None, max: None, dates: None };
    }
    let scalars: Vec<f64> = values.iter().filter_map(scalar_of).collect();
    let dates =
        values.iter().any(|each| date_value(each).is_some()) && !values.iter().any(|each| number_value(each).is_some());
    let lowest = scalars.iter().copied().reduce(f64::min);
    let highest = scalars.iter().copied().reduce(f64::max);
    FieldOnPage { mode, min: rule.min.or(lowest), max: rule.max.or(highest), dates: dates.then_some(true) }
}

/// FNV-1a of 32 bits over the UTF-16 code units of a text: the same color for the same value everywhere.
#[must_use]
pub fn hash_of_text(written: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for unit in written.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// The colors the values that are not pinned take: the shades of the palette's color, or the ten less the pinned
/// ones'.
#[must_use]
pub fn palette_of(rule: &FieldRule) -> Vec<FormatPaint> {
    if let Some(FieldPalette::Preset(color)) = rule.palette {
        return SHADES.into_iter().map(|strength| FormatPaint::strong(color, strength)).collect();
    }
    let pinned = rule.pinned.as_deref().unwrap_or_default();
    let free: Vec<PresetColor> =
        value_colors().into_iter().filter(|color| !pinned.iter().any(|pin| pin.color == *color)).collect();
    let colors = if free.is_empty() { value_colors() } else { free };
    colors.into_iter().map(FormatPaint::of).collect()
}

/// The text a value is known by in a rule and shown with in its legend: its mongosh syntax on one line.
#[must_use]
pub fn value_text(value: &Json) -> String {
    formatted_value(value, Layout::OneLine, None)
}

fn paint_of_text(rule: &FieldRule, written: &str, palette: &[FormatPaint]) -> FormatPaint {
    if let Some(pin) = rule.pinned.as_deref().unwrap_or_default().iter().find(|each| each.value == written) {
        let outlined = (rule.palette == Some(FieldPalette::Preset(pin.color))).then_some(true);
        return FormatPaint { outlined, ..FormatPaint::strong(pin.color, 1.0) };
    }
    if palette.is_empty() {
        return FormatPaint::of(PresetColor::Red);
    }
    let at = usize::try_from(hash_of_text(written)).unwrap_or_default() % palette.len();
    palette.get(at).copied().unwrap_or(FormatPaint::of(PresetColor::Red))
}

/// A place on a scale between two colors through yellow, the first and the last without a second color.
fn two_color_paint(from: PresetColor, to: PresetColor, place: f64) -> FormatPaint {
    let (color, toward, share) = if place < 0.5 {
        (from, PresetColor::Yellow, place * 2.0)
    } else {
        (PresetColor::Yellow, to, (place - 0.5) * 2.0)
    };
    if share <= 0.0 || share >= 1.0 {
        return FormatPaint::strong(if share >= 1.0 { toward } else { color }, FLAT_STRENGTH);
    }
    FormatPaint { toward: Some(Toward { color: toward, share }), ..FormatPaint::strong(color, FLAT_STRENGTH) }
}

fn scale_paint(rule: &FieldRule, page: &FieldOnPage, value: &Json) -> Option<FormatPaint> {
    let (scalar, min, max) = (scalar_of(value)?, page.min?, page.max?);
    let place = if max > min { ((scalar - min) / (max - min)).clamp(0.0, 1.0) } else { 1.0 };
    let to = rule.scale.map_or(PresetColor::Blue, |scale| scale.to);
    match rule.scale.and_then(|scale| scale.from) {
        None => Some(FormatPaint::strong(to, place)),
        Some(from) => Some(two_color_paint(from, to, place)),
    }
}

/// Feature: table.format-field
///
/// The color a field rule gives a value on a page, or none: for a missing or `null` value, a value of another type
/// than the mode's, a scale without ends.
#[must_use]
pub fn color_of_value(rule: &FieldRule, page: &FieldOnPage, value: Option<&Json>) -> Option<FormatPaint> {
    let value = value.filter(|value| !value.is_null())?;
    match page.mode {
        FieldMode::Boolean => {
            let Json::Bool(flag) = value else {
                return None;
            };
            let color = if *flag {
                rule.scale.map_or(PresetColor::Green, |scale| scale.to)
            } else {
                rule.scale.and_then(|scale| scale.from).unwrap_or(PresetColor::Red)
            };
            Some(FormatPaint::strong(color, FLAT_STRENGTH))
        }
        FieldMode::Scale => scale_paint(rule, page, value),
        FieldMode::Values => Some(paint_of_text(rule, &value_text(value), &palette_of(rule))),
    }
}

/// A value of a legend: its text, how many values of the page are it, its color, whether it is pinned.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LegendEntry {
    /// Its text.
    pub text: String,
    /// How many values of the page are it.
    pub count: usize,
    /// Its color.
    pub paint: FormatPaint,
    /// Whether it is pinned.
    pub pinned: bool,
}

/// What a field rule shows of itself for a page: its values with their colors, or the ends of its scale.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Legend {
    /// The rule on the page.
    #[serde(flatten)]
    pub page: FieldOnPage,
    /// The pinned values first, then the page's by how many there are: 60 at most; none for a scale.
    pub entries: Vec<LegendEntry>,
    /// How many colors the values that are not pinned share.
    pub colors: usize,
    /// Said when the page has more values that are not pinned than colors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeats: Option<String>,
}

/// The texts of the values of the page and how many are each, in the order they are first met.
fn counts_of(rule: &FieldRule, documents: &[Document], mode: FieldMode) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for value in page_values(rule, documents) {
        if mode != FieldMode::Boolean || value.is_boolean() {
            let written = value_text(&value);
            match counts.iter_mut().find(|(known, _)| *known == written) {
                Some((_, count)) => *count += 1,
                None => counts.push((written, 1)),
            }
        }
    }
    counts
}

fn count_of(counts: &[(String, usize)], written: &str) -> usize {
    counts.iter().find(|(known, _)| known == written).map_or(0, |(_, count)| *count)
}

/// Two texts compared as JavaScript's `<` compares them: by their UTF-16 code units.
fn compare_texts(first: &str, second: &str) -> Ordering {
    first.encode_utf16().cmp(second.encode_utf16())
}

fn values_legend(rule: &FieldRule, page: FieldOnPage, counts: &[(String, usize)]) -> Legend {
    let palette = palette_of(rule);
    let pins = rule.pinned.as_deref().unwrap_or_default();
    let entry = |written: &str, pinned: bool| LegendEntry {
        text: written.to_owned(),
        count: count_of(counts, written),
        paint: paint_of_text(rule, written, &palette),
        pinned,
    };
    let mut others: Vec<&(String, usize)> =
        counts.iter().filter(|(written, _)| !pins.iter().any(|pin| pin.value == *written)).collect();
    others.sort_by(|first, second| second.1.cmp(&first.1).then_with(|| compare_texts(&first.0, &second.0)));
    let repeats = (others.len() > palette.len()).then(|| text::legend::repeats(&rule.field, others.len() as f64));
    let entries: Vec<LegendEntry> = pins
        .iter()
        .map(|pin| entry(&pin.value, true))
        .chain(others.iter().map(|(written, _)| entry(written, false)))
        .take(MOST_LEGEND_ENTRIES)
        .collect();
    Legend { page, entries, colors: palette.len(), repeats }
}

/// Feature: table.format-field
///
/// The legend of a field rule for a page: for `values`, the pinned values first, then the page's by how many rows
/// have each; for `boolean`, `true` then `false`; for `scale`, its two ends and whether they are dates.
#[must_use]
pub fn legend_of_rule(rule: &FieldRule, documents: &[Document]) -> Legend {
    let page = field_on_page(rule, documents);
    if page.mode == FieldMode::Scale {
        return Legend { page, entries: vec![], colors: 0, repeats: None };
    }
    let counts = counts_of(rule, documents, page.mode);
    if page.mode == FieldMode::Values {
        return values_legend(rule, page, &counts);
    }
    let entries = [true, false]
        .into_iter()
        .map(|flag| {
            let written = flag.to_string();
            let fallback = FormatPaint::of(if flag { PresetColor::Green } else { PresetColor::Red });
            LegendEntry {
                count: count_of(&counts, &written),
                paint: color_of_value(rule, &page, Some(&Json::Bool(flag))).unwrap_or(fallback),
                text: written,
                pinned: false,
            }
        })
        .collect();
    Legend { page, entries, colors: 2, repeats: None }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_format_field {
        use super::super::*;
        use crate::table::testing::{by_field, documents, value};
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn paint(rule: &FieldRule, page: &FieldOnPage, written: &str) -> Option<Json> {
            color_of_value(rule, page, Some(&value(written))).map(|paint| to_json(&paint))
        }

        #[test]
        fn decides_auto_from_the_values_of_the_page() {
            let values = |written: &[&str]| written.iter().map(|each| value(each)).collect::<Vec<_>>();
            assert_eq!(auto_mode(&[json!(true), json!(false)]), FieldMode::Boolean);
            assert_eq!(auto_mode(&values(&["1", "NumberLong(5)", "NumberDecimal(\"2.5\")"])), FieldMode::Scale);
            assert_eq!(auto_mode(&values(&["ISODate(\"2024-01-01\")", "ISODate(\"2025-01-01\")"])), FieldMode::Scale);
            assert_eq!(auto_mode(&values(&["1", "ISODate(\"2024-01-01\")"])), FieldMode::Values);
            assert_eq!(auto_mode(&values(&["\"a\"", "1"])), FieldMode::Values);
            assert_eq!(auto_mode(&[]), FieldMode::Values);
        }

        #[test]
        fn places_a_value_between_the_ends_0_and_200_of_one_color() {
            let rule =
                by_field("r", "n", &json!({ "mode": "scale", "min": 0, "max": 200, "scale": { "to": "orange" } }));
            let page = field_on_page(&rule, &[]);
            assert_eq!(paint(&rule, &page, "50"), Some(json!({ "color": "orange", "strength": 0.25 })));
            assert_eq!(paint(&rule, &page, "900"), Some(json!({ "color": "orange", "strength": 1 })));
            assert_eq!(paint(&rule, &page, "-5"), Some(json!({ "color": "orange", "strength": 0 })));
            assert_eq!(paint(&rule, &page, "\"abc\""), None);
        }

        #[test]
        fn goes_from_red_through_yellow_to_green_between_0_and_100() {
            let rule = by_field(
                "r",
                "n",
                &json!({ "mode": "scale", "min": 0, "max": 100, "scale": { "from": "red", "to": "green" } }),
            );
            let page = field_on_page(&rule, &[]);
            assert_eq!(
                paint(&rule, &page, "25"),
                Some(json!({ "color": "red", "toward": { "color": "yellow", "share": 0.5 }, "strength": 0.6 }))
            );
            assert_eq!(paint(&rule, &page, "100"), Some(json!({ "color": "green", "strength": 0.6 })));
            assert_eq!(paint(&rule, &page, "0"), Some(json!({ "color": "red", "strength": 0.6 })));
        }

        #[test]
        fn takes_the_ends_it_does_not_have_from_the_page() {
            let page = documents(&["{ n: 10 }", "{ n: 30 }", "{ n: null }", "{ m: 1 }"]);
            assert_eq!(
                to_json(&field_on_page(&by_field("r", "n", &json!({})), &page)),
                json!({ "mode": "scale", "min": 10, "max": 30 })
            );
            assert_eq!(
                to_json(&field_on_page(&by_field("r", "n", &json!({ "min": 0, "max": 100 })), &page)),
                json!({ "mode": "scale", "min": 0, "max": 100 })
            );
            assert_eq!(
                to_json(&field_on_page(
                    &by_field("r", "d", &json!({})),
                    &documents(&["{ d: ISODate(\"1970-01-01T00:00:01Z\") }"])
                )),
                json!({ "mode": "scale", "min": 1000, "max": 1000, "dates": true })
            );
        }

        #[test]
        fn gives_a_pinned_value_its_color_which_no_other_value_takes() {
            let rule = by_field(
                "r",
                "place",
                &json!({ "mode": "values", "pinned": [{ "value": "\"home\"", "color": "green" }] }),
            );
            let page = field_on_page(&rule, &[]);
            assert_eq!(paint(&rule, &page, "\"home\""), Some(json!({ "color": "green", "strength": 1 })));
            let others: Vec<_> =
                (0..200).map(|index| color_of_value(&rule, &page, Some(&json!(format!("place {index}"))))).collect();
            assert!(!others.iter().any(|paint| paint.is_some_and(|paint| paint.color == PresetColor::Green)));
        }

        #[test]
        fn colors_with_shades_of_gray_and_outlines_a_value_pinned_to_gray() {
            let rule = by_field(
                "r",
                "place",
                &json!({ "mode": "values", "palette": "gray", "pinned": [
                    { "value": "\"home\"", "color": "green" },
                    { "value": "\"away\"", "color": "gray" },
                ] }),
            );
            let page = field_on_page(&rule, &[]);
            let others: Vec<_> = ["\"a\"", "\"b\"", "\"c\"", "\"d\""]
                .iter()
                .map(|each| color_of_value(&rule, &page, Some(&value(each))))
                .collect();
            assert!(
                others.iter().all(
                    |paint| paint.is_some_and(|paint| paint.color == PresetColor::Gray && paint.strength.is_some())
                )
            );
            assert_eq!(paint(&rule, &page, "\"home\""), Some(json!({ "color": "green", "strength": 1 })));
            assert_eq!(
                paint(&rule, &page, "\"away\""),
                Some(json!({ "color": "gray", "strength": 1, "outlined": true }))
            );
        }

        #[test]
        fn colors_true_green_and_false_red_swapped_by_the_scale_from_green_to_red() {
            let rule = by_field("r", "flag", &json!({}));
            let page = field_on_page(&rule, &documents(&["{ flag: true }", "{ flag: false }"]));
            let of = |rule: &FieldRule, flag: bool| {
                color_of_value(rule, &page, Some(&json!(flag))).map(|paint| to_json(&paint))
            };
            assert_eq!(of(&rule, true), Some(json!({ "color": "green", "strength": 0.6 })));
            assert_eq!(of(&rule, false), Some(json!({ "color": "red", "strength": 0.6 })));
            assert_eq!(paint(&rule, &page, "1"), None);
            let swapped = by_field("r", "flag", &json!({ "scale": { "from": "green", "to": "red" } }));
            assert_eq!(
                color_of_value(&swapped, &page, Some(&json!(true))).map(|paint| paint.color),
                Some(PresetColor::Red)
            );
        }

        #[test]
        fn lists_the_pinned_values_first_then_the_values_of_the_page_by_count() {
            let rule = by_field(
                "r",
                "status",
                &json!({ "mode": "values", "pinned": [{ "value": "\"gone\"", "color": "red" }] }),
            );
            let legend = legend_of_rule(
                &rule,
                &documents(&["{ status: \"ok\" }", "{ status: \"ok\" }", "{ status: \"failed\" }", "{ other: 1 }"]),
            );
            let entries: Vec<_> =
                legend.entries.iter().map(|entry| (entry.text.as_str(), entry.count, entry.pinned)).collect();
            assert_eq!(entries, [("\"gone\"", 0, true), ("\"ok\"", 2, false), ("\"failed\"", 1, false)]);
            assert_eq!(legend.colors, 9);
            assert_eq!(legend.repeats, None);
        }

        #[test]
        fn knows_5_and_number_long_5_as_two_values_each_with_its_own_color() {
            let rule = by_field("r", "n", &json!({ "mode": "values" }));
            let legend = legend_of_rule(&rule, &documents(&["{ n: 5 }", "{ n: NumberLong(5) }"]));
            let texts: Vec<&str> = legend.entries.iter().map(|entry| entry.text.as_str()).collect();
            assert_eq!(texts, ["5", "NumberLong(5)"]);
            assert_ne!(legend.entries[0].paint.color, legend.entries[1].paint.color);
        }

        #[test]
        fn gives_the_text_failed_the_same_color_in_two_collections_and_on_two_pages() {
            let first = by_field("a", "status", &json!({ "mode": "values" }));
            let second = by_field("b", "state", &json!({ "mode": "values" }));
            let failed = json!("failed");
            let one =
                color_of_value(&first, &field_on_page(&first, &documents(&["{ status: \"ok\" }"])), Some(&failed));
            let two = color_of_value(
                &second,
                &field_on_page(&second, &documents(&["{ state: 1 }", "{ state: \"x\" }"])),
                Some(&failed),
            );
            assert_eq!(one, two);
            assert!(value_colors().contains(&one.unwrap().color));
        }

        #[test]
        fn says_when_the_colors_repeat_and_lists_60_values_at_most() {
            let page: Vec<String> = (0..70).map(|index| format!("{{ n: \"v{index}\" }}")).collect();
            let written: Vec<&str> = page.iter().map(String::as_str).collect();
            let legend = legend_of_rule(&by_field("r", "n", &json!({})), &documents(&written));
            assert_eq!(legend.entries.len(), 60);
            assert_eq!(legend.repeats.as_deref(), Some("n has 70 values on this page: the colors repeat."));
        }

        #[test]
        fn takes_one_value_per_element_through_arrays_and_an_array_that_is_the_value_as_one() {
            let document =
                value("{ items: [ { qty: 1 }, { qty: null }, { other: 2 }, { qty: 3 } ], tags: [\"a\", \"b\"] }");
            assert_eq!(values_of_field(&document, "items.qty"), [value("1"), value("3")]);
            assert_eq!(values_of_field(&document, "tags"), [json!(["a", "b"])]);
        }

        #[test]
        fn gives_a_missing_or_null_value_no_color_in_any_mode() {
            for mode in ["boolean", "scale", "values"] {
                let rule = by_field("r", "n", &json!({ "mode": mode, "min": 0, "max": 1 }));
                assert_eq!(color_of_value(&rule, &field_on_page(&rule, &[]), None), None);
                assert_eq!(color_of_value(&rule, &field_on_page(&rule, &[]), Some(&Json::Null)), None);
            }
        }
    }
}
