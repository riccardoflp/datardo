//! Ported from `src/features/transfer/generate/sample.ts`
//! A stand-in for `schema.analyze` (milestone M23) with details, so that **Generate test documents…** started from the
//! tree has an analysis of its sample: fields in the order they first appear, their presence, their types by count,
//! every value when they are few, the range of numbers and dates, the lengths of strings and arrays. It has no
//! histogram (the range is used whole). When `schema/analyze.ts › schemaSummary(documents, { details: true })` is in
//! the code, `transfer.generate` calls it instead and this module goes.

use super::analysis::{BsonType, FieldSchema, SchemaSummary, TypeDetails, TypeSchema, ValueCount, to_number};
use super::strings::Lengths;
use crate::transfer::types::{JsonDocument, is_wrapper};
use datardo_shared::js::{is_integer, js_entries, js_keys, js_number_text, json_text, utf16_length};
use datardo_shared::json::{Json, js_number};
use std::collections::HashMap;
use std::hash::Hash;

/// The distinct values kept of a type, beyond which only the range is (Datardo's choice for the stand-in).
const MOST_VALUES: usize = 50;

/// A map that keeps the order its keys were first set in, as a JavaScript `Map` does.
struct Ordered<K, V> {
    entries: Vec<(K, V)>,
    at: HashMap<K, usize>,
}

impl<K: Clone + Eq + Hash, V> Ordered<K, V> {
    fn new() -> Self {
        Self { entries: Vec::new(), at: HashMap::new() }
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn get(&self, key: &K) -> Option<&V> {
        self.at.get(key).and_then(|index| self.entries.get(*index)).map(|(_, value)| value)
    }

    /// The value of the key, set first to `fresh()` when it has none.
    fn entry(&mut self, key: &K, fresh: impl FnOnce() -> V) -> &mut V {
        let index = if let Some(index) = self.at.get(key) {
            *index
        } else {
            self.at.insert(key.clone(), self.entries.len());
            self.entries.push((key.clone(), fresh()));
            self.entries.len() - 1
        };
        // Every index kept in `at` is that of an entry, and entries are never removed.
        &mut self.entries[index].1
    }
}

/// The type of each Extended JSON wrapper the analysis tells apart.
fn wrapper_type(key: &str) -> Option<BsonType> {
    let type_ = match key {
        "$oid" => BsonType::ObjectId,
        "$date" => BsonType::Date,
        "$numberInt" => BsonType::Int,
        "$numberLong" => BsonType::Long,
        "$numberDouble" => BsonType::Double,
        "$numberDecimal" => BsonType::Decimal,
        "$binary" => BsonType::BinData,
        "$regularExpression" => BsonType::Regex,
        "$timestamp" => BsonType::Timestamp,
        "$code" => BsonType::Javascript,
        "$symbol" => BsonType::Symbol,
        "$minKey" => BsonType::MinKey,
        "$maxKey" => BsonType::MaxKey,
        "$undefined" => BsonType::Undefined,
        "$dbPointer" => BsonType::DbPointer,
        _ => return None,
    };
    Some(type_)
}

/// The BSON type of a value of canonical Extended JSON.
#[must_use]
pub fn bson_type(value: &Json) -> BsonType {
    match value {
        Json::Null => BsonType::Null,
        Json::Array(_) => BsonType::Array,
        Json::String(_) => BsonType::String,
        Json::Bool(_) => BsonType::Bool,
        Json::Number(number) => {
            if is_integer(number.as_f64().unwrap_or(f64::NAN)) {
                BsonType::Int
            } else {
                BsonType::Double
            }
        }
        Json::Object(object) => {
            if !is_wrapper(value) {
                return BsonType::Object;
            }
            js_keys(object).first().and_then(|key| wrapper_type(key)).unwrap_or(BsonType::Object)
        }
    }
}

/// The lengths of strings seen: the shortest, the longest, and their sum.
struct Chars {
    min: f64,
    max: f64,
    sum: f64,
}

struct TypeTally {
    count: f64,
    values: Ordered<String, (Json, f64)>,
    min: Option<f64>,
    max: Option<f64>,
    min_value: Option<Json>,
    max_value: Option<Json>,
    decimals: f64,
    date_only: bool,
    chars: Option<Chars>,
    /// The lengths of the arrays, by length.
    lengths: Ordered<usize, f64>,
    elements: Option<FieldTally>,
    fields: Option<Ordered<String, FieldTally>>,
    objects: f64,
    example: Option<Json>,
}

impl TypeTally {
    fn new() -> Self {
        Self {
            count: 0.0,
            values: Ordered::new(),
            min: None,
            max: None,
            min_value: None,
            max_value: None,
            decimals: 0.0,
            date_only: true,
            chars: None,
            lengths: Ordered::new(),
            elements: None,
            fields: None,
            objects: 0.0,
            example: None,
        }
    }
}

struct FieldTally {
    count: f64,
    types: Ordered<BsonType, TypeTally>,
}

impl FieldTally {
    fn new() -> Self {
        Self { count: 0.0, types: Ordered::new() }
    }
}

/// The decimals of the number a value holds, as the first `.` followed by digits of its text says.
#[allow(clippy::cast_precision_loss)]
fn decimals_of(value: &Json) -> f64 {
    let inner = match value {
        Json::Object(object) => js_entries(object).first().map(|(_, inner)| *inner),
        other => Some(other),
    };
    let text = match inner {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Number(number)) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        _ => String::new(),
    };
    let bytes = text.as_bytes();
    bytes
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'.')
        .map(|(at, _)| bytes.iter().skip(at + 1).take_while(|byte| byte.is_ascii_digit()).count())
        .find(|digits| *digits > 0)
        .unwrap_or(0) as f64
}

#[allow(clippy::cast_precision_loss)]
fn tally_scalar(tally: &mut TypeTally, type_: BsonType, value: &Json) {
    let key = json_text(value);
    let size = tally.values.len();
    if tally.values.get(&key).is_some() || size <= MOST_VALUES {
        let counted = tally.values.entry(&key, || (value.clone(), 0.0));
        counted.1 += 1.0;
    }
    if tally.example.as_ref().is_none_or(Json::is_null) {
        tally.example = Some(value.clone());
    }
    let number = if type_ == BsonType::String { None } else { to_number(value) };
    if let Some(number) = number.filter(|number| !number.is_nan()) {
        if tally.min.is_none_or(|min| number < min) {
            tally.min = Some(number);
            tally.min_value = Some(value.clone());
        }
        if tally.max.is_none_or(|max| number > max) {
            tally.max = Some(number);
            tally.max_value = Some(value.clone());
        }
        tally.decimals = tally.decimals.max(decimals_of(value));
        tally.date_only = tally.date_only && (type_ != BsonType::Date || number % 86_400_000.0 == 0.0);
    }
    if let Json::String(text) = value {
        let length = utf16_length(text) as f64;
        let chars = tally.chars.take().unwrap_or(Chars { min: length, max: length, sum: 0.0 });
        tally.chars = Some(Chars { min: chars.min.min(length), max: chars.max.max(length), sum: chars.sum + length });
    }
}

fn tally_value(field: &mut FieldTally, value: &Json) {
    let type_ = bson_type(value);
    let tally = field.types.entry(&type_, TypeTally::new);
    tally.count += 1.0;
    match value {
        Json::Object(document) if type_ == BsonType::Object => {
            tally.objects += 1.0;
            tally_document(tally.fields.get_or_insert_with(Ordered::new), document);
        }
        Json::Array(items) => {
            *tally.lengths.entry(&items.len(), || 0.0) += 1.0;
            let elements = tally.elements.get_or_insert_with(FieldTally::new);
            for element in items {
                elements.count += 1.0;
                tally_value(elements, element);
            }
        }
        _ => tally_scalar(tally, type_, value),
    }
}

fn tally_document(fields: &mut Ordered<String, FieldTally>, document: &JsonDocument) {
    for (name, value) in js_entries(document) {
        let field = fields.entry(name, FieldTally::new);
        field.count += 1.0;
        tally_value(field, value);
    }
}

#[allow(clippy::cast_precision_loss)]
fn type_schema(type_: BsonType, tally: &TypeTally, name: &str) -> TypeSchema {
    let values: Vec<ValueCount> = tally
        .values
        .entries
        .iter()
        .map(|(_, (value, count))| ValueCount { value: value.clone(), count: *count })
        .collect();
    let lengths: Vec<ValueCount> = tally
        .lengths
        .entries
        .iter()
        .map(|(length, count)| ValueCount { value: js_number(*length as f64), count: *count })
        .collect();
    let counted: f64 = tally.lengths.entries.iter().fold(0.0, |sum, (length, count)| sum + *length as f64 * count);
    let all = values.len() <= MOST_VALUES;
    let (min, max) = match &tally.min_value {
        Some(min) => (Some(min.clone()), tally.max_value.clone()),
        None => (None, None),
    };
    let range = (!lengths.is_empty()).then(|| Lengths {
        min: tally.lengths.entries.iter().map(|(length, _)| *length as f64).fold(f64::INFINITY, f64::min),
        max: tally.lengths.entries.iter().map(|(length, _)| *length as f64).fold(f64::NEG_INFINITY, f64::max),
        avg: counted / tally.count,
    });
    TypeSchema {
        type_,
        count: tally.count,
        top: None,
        distinct: None,
        distinct_capped: None,
        min,
        max,
        bins: None,
        lengths: range,
        elements: tally
            .elements
            .as_ref()
            .map(|elements| Box::new(field_schema(&format!("{name}[]"), elements, counted))),
        details: Some(TypeDetails {
            values: all.then_some(values),
            chars: tally.chars.as_ref().map(|chars| Lengths {
                min: chars.min,
                max: chars.max,
                avg: chars.sum / tally.count,
            }),
            decimals: Some(tally.decimals),
            date_only: Some(type_ == BsonType::Date && tally.date_only),
            lengths: (!lengths.is_empty()).then_some(lengths),
            example: tally.example.clone(),
        }),
    }
}

fn field_schema(name: &str, tally: &FieldTally, of: f64) -> FieldSchema {
    let mut types: Vec<&(BsonType, TypeTally)> = tally.types.entries.iter().collect();
    types.sort_by(|one, other| other.1.count.total_cmp(&one.1.count));
    let objects = tally.types.get(&BsonType::Object);
    FieldSchema {
        name: name.to_owned(),
        path: None,
        label: None,
        count: tally.count,
        of,
        types: types.iter().map(|(type_, type_tally)| type_schema(*type_, type_tally, name)).collect(),
        fields: objects.and_then(|objects| objects.fields.as_ref().map(|fields| fields_of(fields, objects.objects))),
    }
}

fn fields_of(fields: &Ordered<String, FieldTally>, of: f64) -> Vec<FieldSchema> {
    fields.entries.iter().map(|(name, tally)| field_schema(name, tally, of)).collect()
}

/// The analysis of documents of canonical Extended JSON, with details.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn analyze_sample(documents: &[JsonDocument]) -> SchemaSummary {
    let mut fields = Ordered::new();
    for document in documents {
        tally_document(&mut fields, document);
    }
    SchemaSummary { sampled: documents.len() as f64, fields: fields_of(&fields, documents.len() as f64) }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "what a test does not expect fails it")]
    use super::*;
    use crate::transfer::testing::generate_values_fixture;
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[test]
    fn analyzes_each_sample_as_the_typescript_does() {
        let fixture = generate_values_fixture();
        let samples = fixture["samples"].as_object().unwrap();
        assert_eq!(samples.len(), 12);
        for (name, documents) in samples {
            let documents: Vec<JsonDocument> =
                documents.as_array().unwrap().iter().map(|each| each.as_object().unwrap().clone()).collect();
            let made = serde_json::to_string(&to_json(&analyze_sample(&documents))).unwrap();
            let expected = serde_json::to_string(&fixture["analyses"][name]).unwrap();
            assert_eq!(made, expected, "{name}");
        }
    }

    #[test]
    fn tells_the_bson_types_of_canonical_extended_json() {
        let types: Vec<BsonType> = [
            json!(null),
            json!([1]),
            json!("a"),
            json!(true),
            json!(3),
            json!(1.5),
            json!({ "$oid": "64b000000000000000000001" }),
            json!({ "$uuid": "0f8fad5b" }),
            json!({ "$code": "f()", "$scope": {} }),
            json!({ "a": 1 }),
        ]
        .iter()
        .map(bson_type)
        .collect();
        let expected = [
            BsonType::Null,
            BsonType::Array,
            BsonType::String,
            BsonType::Bool,
            BsonType::Int,
            BsonType::Double,
            BsonType::ObjectId,
            BsonType::Object,
            BsonType::Javascript,
            BsonType::Object,
        ];
        assert_eq!(types, expected);
    }
}
