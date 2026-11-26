//! Ported from `src/features/schema/view/cells.ts`
//! The cells of a row of the Schema section (`schema.show`): the types of a field and what is shown of each type's
//! values: a histogram, the most frequent values, *all distinct, e.g.*, the lengths and elements of arrays, the fields
//! of objects. Each control that filters carries the click `schema.filter-from-value` is started with.

use crate::aggregate::mongosh::format::{Layout, formatted_value};
use crate::schema::filter_from_value::SchemaClick;
use crate::schema::share::share;
use crate::schema::text;
use crate::schema::types::{BsonType, FieldSummary, TypeSummary, is_number_type};
use datardo_shared::js;
use datardo_shared::js::js_keys;
use datardo_shared::json::{Json, serialize_js_number, to_json};
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};

/// A control of the table that adds a condition to the filter.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FilterControl {
    /// Always `schema.filter-from-value@table`.
    pub element: String,
    /// The path of the field.
    pub path: String,
    /// What was clicked.
    pub click: SchemaClick,
}

/// A type of a field: its part of the bar (with several types), its name and share, and its explanation.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TypeChip {
    /// The type.
    #[serde(rename = "type")]
    pub type_: BsonType,
    /// `double 50%` with several types; the name alone with one.
    pub label: String,
    /// The part of the values of the field that have it, from 0 to 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub part: f64,
    /// Its explanation.
    pub hint: String,
    /// What a click on it adds to the filter.
    pub filter: FilterControl,
}

/// The types of a field: the bar divided by type when there are several, and the names.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TypesCell {
    /// Whether the bar is divided by type.
    pub bar: bool,
    /// The types.
    pub chips: Vec<TypeChip>,
}

/// One bar of a histogram, the tallest at full height.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct HistogramBar {
    /// Its height, from 0 to 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub height: f64,
    /// The values in its range.
    pub count: u64,
    /// Its explanation.
    pub hint: String,
    /// An empty range cannot be clicked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<FilterControl>,
}

/// A value shown, with its share of the values of its type unless all are distinct.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ValueChip {
    /// The value as written.
    pub text: String,
    /// Its share.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
    /// Its explanation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// What a click on it adds to the filter.
    pub filter: FilterControl,
}

/// What is shown of the values of one type.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ValuesContent {
    /// A histogram.
    Histogram {
        /// Its bars.
        bars: Vec<HistogramBar>,
        /// The smallest value, under its first bar.
        smallest: String,
        /// The largest value, under its last bar.
        largest: String,
    },
    /// The most frequent values.
    Values {
        /// The values.
        values: Vec<ValueChip>,
        /// `+12 more`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        more: Option<String>,
    },
    /// Three of values that are all distinct.
    AllDistinct {
        /// *all distinct, e.g.*
        label: String,
        /// The values.
        values: Vec<ValueChip>,
    },
    /// Arrays.
    Array {
        /// Their lengths.
        lengths: String,
        /// Their elements.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        elements: Option<Box<ElementsCell>>,
    },
    /// Objects.
    Object {
        /// `{ 3 fields }`.
        fields: String,
    },
}

/// The values of one type, under its name when the field shows several.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TypeValues {
    /// The type, when the field shows several.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<BsonType>,
    /// What is shown.
    pub content: ValuesContent,
}

/// The elements of an array: their types and values, as for a field.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ElementsCell {
    /// Their types.
    pub types: TypesCell,
    /// Their values.
    pub values: Vec<TypeValues>,
}

/// A date as the Schema section writes it: the day at midnight UTC, else with the time.
#[must_use]
pub fn date_text(milliseconds: f64) -> String {
    let Some(iso) = js::iso_string(milliseconds) else {
        return js_number_text(milliseconds);
    };
    if let Some(day) = iso.strip_suffix("T00:00:00.000Z") {
        return day.to_owned();
    }
    let spaced = iso.replacen('T', " ", 1);
    let cut = if let Some(minutes) = spaced.strip_suffix(":00.000Z") {
        minutes.to_owned()
    } else if let Some(seconds) = spaced.strip_suffix(".000Z") {
        seconds.to_owned()
    } else {
        spaced
    };
    cut.strip_suffix('Z').map_or_else(|| cut.clone(), str::to_owned)
}

/// The name of a type, as `$type` takes it.
fn type_name(type_: BsonType) -> String {
    to_json(&type_).as_str().unwrap_or_default().to_owned()
}

/// A value as the Schema section writes it: numbers as numbers, dates short, any other value in mongosh syntax.
#[must_use]
pub fn value_text(value: &Json, type_: BsonType) -> String {
    let inner = value.as_object().and_then(|object| js_keys(object).first().and_then(|key| object.get(*key)));
    if is_number_type(type_)
        && let Some(Json::String(inner)) = inner
    {
        return if type_ == BsonType::Double { js_number_text(js::string_to_number(inner)) } else { inner.clone() };
    }
    if type_ == BsonType::Date
        && let Some(Json::Object(inner)) = inner
    {
        return date_text(js::json_to_number(inner.get("$numberLong")));
    }
    formatted_value(value, Layout::OneLine)
}

fn filter_of(path: &str, click: SchemaClick) -> FilterControl {
    FilterControl { element: "schema.filter-from-value@table".to_owned(), path: path.to_owned(), click }
}

#[allow(clippy::cast_precision_loss)]
fn number(count: u64) -> f64 {
    count as f64
}

/// The types of a field.
#[must_use]
pub fn types_cell(field: &FieldSummary) -> TypesCell {
    let several = field.types.len() > 1;
    TypesCell {
        bar: several,
        chips: field
            .types
            .iter()
            .map(|type_| {
                let name = type_name(type_.type_);
                TypeChip {
                    type_: type_.type_,
                    label: if several {
                        format!("{name} {}", share(number(type_.count), number(field.count)))
                    } else {
                        name.clone()
                    },
                    part: if field.count == 0 { 0.0 } else { number(type_.count) / number(field.count) },
                    hint: text::type_hint(&field.path, &name),
                    filter: filter_of(&field.path, SchemaClick::Type { type_: type_.type_ }),
                }
            })
            .collect(),
    }
}

fn histogram(field: &FieldSummary, type_: &TypeSummary) -> ValuesContent {
    let ranges = type_.ranges.as_deref().unwrap_or_default();
    let tallest = ranges.iter().map(|range| number(range.count)).fold(1.0, f64::max);
    let bars = ranges
        .iter()
        .map(|range| HistogramBar {
            height: number(range.count) / tallest,
            count: range.count,
            hint: text::range_hint(
                &value_text(&range.from, type_.type_),
                &value_text(&range.to, type_.type_),
                number(range.count),
            ),
            filter: (range.count != 0)
                .then(|| filter_of(&field.path, SchemaClick::Range { from: range.from.clone(), to: range.to.clone() })),
        })
        .collect();
    let bound = |value: Option<&Json>| value.map_or_else(String::new, |value| value_text(value, type_.type_));
    ValuesContent::Histogram { bars, smallest: bound(type_.smallest.as_ref()), largest: bound(type_.largest.as_ref()) }
}

fn frequent_values(field: &FieldSummary, type_: &TypeSummary) -> ValuesContent {
    let values = type_.values.as_deref().unwrap_or_default();
    let distinct = type_.distinct.unwrap_or(values.len() as u64);
    let more_uncounted = type_.more == Some(true);
    let chip = |value: &Json| ValueChip {
        text: value_text(value, type_.type_),
        share: None,
        hint: None,
        filter: filter_of(&field.path, SchemaClick::Value { value: value.clone() }),
    };
    if !more_uncounted && distinct == type_.count && type_.count > 1 {
        return ValuesContent::AllDistinct {
            label: text::ALL_DISTINCT.to_owned(),
            values: values.iter().take(3).map(|each| chip(&each.value)).collect(),
        };
    }
    let shown: Vec<ValueChip> = values
        .iter()
        .map(|each| ValueChip {
            share: Some(share(number(each.count), number(type_.count))),
            hint: Some(text::value_hint(
                &formatted_value(&each.value, Layout::OneLine),
                number(each.count),
                number(type_.count),
            )),
            ..chip(&each.value)
        })
        .collect();
    let more = number(distinct) - shown.len() as f64;
    if more > 0.0 || more_uncounted {
        ValuesContent::Values { values: shown, more: Some(text::more(more.max(0.0), more_uncounted)) }
    } else {
        ValuesContent::Values { values: shown, more: None }
    }
}

fn content_of(field: &FieldSummary, type_: &TypeSummary) -> Option<ValuesContent> {
    if type_.ranges.is_some() {
        return Some(histogram(field, type_));
    }
    if type_.values.is_some() {
        return Some(frequent_values(field, type_));
    }
    if let Some(lengths) = &type_.lengths {
        let lengths_text = text::lengths(lengths.smallest, lengths.largest, lengths.average);
        return Some(ValuesContent::Array {
            lengths: lengths_text,
            elements: type_.elements.as_deref().map(|elements| Box::new(elements_cell(elements))),
        });
    }
    let fields = field.fields.as_ref().map_or(0, Vec::len);
    (type_.type_ == BsonType::Object && fields > 0)
        .then(|| ValuesContent::Object { fields: text::object_fields(fields as f64) })
}

/// What is shown of the values of each type of a field that has something to show.
#[must_use]
pub fn values_cell(field: &FieldSummary) -> Vec<TypeValues> {
    let shown: Vec<TypeValues> = field
        .types
        .iter()
        .filter_map(|type_| content_of(field, type_).map(|content| TypeValues { type_: Some(type_.type_), content }))
        .collect();
    if shown.len() > 1 {
        shown
    } else {
        shown.into_iter().map(|each| TypeValues { type_: None, content: each.content }).collect()
    }
}

fn elements_cell(elements: &FieldSummary) -> ElementsCell {
    ElementsCell { types: types_cell(elements), values: values_cell(elements) }
}
