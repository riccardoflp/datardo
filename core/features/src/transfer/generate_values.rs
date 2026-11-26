//! Ported from `src/features/transfer/generate-values.ts`
//! Feature: transfer.generate-values
//!
//! Fake documents that look like those of a schema analysis: each field as often as it was seen, with the same mix of
//! BSON types, values drawn again from the frequent ones or from the ranges and histograms seen, and strings shaped
//! after the field's name and its examples. The documents are canonical Extended JSON, `_id` first; the same analysis,
//! seed and `now` give the same documents. Ported from Mongoster's `src/shared/generate.ts`.
//!
//! The draws are those of the TypeScript, in the same order, so that the same seed gives the same documents. Where
//! the TypeScript gave `undefined` (a pick among no values), the field is left out of its document and an element of
//! an array is `null`, as `JSON.stringify` writes them; where it threw (a field without types, decimals out of the
//! range of `toFixed`), a [`Failure`] is returned.

use crate::transfer::generate::analysis::{
    BsonType, FieldSchema, MOST_DECIMALS, SchemaSummary, TypeSchema, canonical_of, pool_of, to_number, to_number_of,
};
use crate::transfer::generate::draw::{Draw, hex, pick_weighted};
use crate::transfer::generate::strings::{Lengths, Make, Strings, lengths_of, name_key};
use crate::transfer::types::JsonDocument;
use crate::transfer::values::canonical::double_text;
use datardo_shared::feature::{Decided, Failure};
use datardo_shared::js::{
    base64_encode, js_number_text, js_ordered, json_text_of, json_to_number, math_max, math_min, math_round,
    parse_int_hex, string_to_number, to_fixed, utf16_slice,
};
use datardo_shared::json::{Json, JsonObject, js_number, serialize_js_number};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};

pub use crate::transfer::generate::draw::{Random, seeded_random};

/// What documents are generated with: the seed of the random source, the time, the first integer `_id`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateOptions {
    /// The seed's text: the one typed, or one the runner drew.
    pub seed: String,
    /// The time of new `ObjectId`s and timestamps, in milliseconds.
    #[serde(serialize_with = "serialize_js_number")]
    pub now: f64,
    /// The first integer `_id`, counting up: the destination's largest plus 1; the largest analyzed plus 1 without.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "datardo_shared::js::serialize_opt_js_number"
    )]
    pub next_id: Option<f64>,
}

const DAY: f64 = 86_400_000.0;
const SMALLEST_INT32: f64 = -2_147_483_648.0;
const LARGEST_INT32: f64 = 2_147_483_647.0;
/// Numbers and dates with more distinct values follow their histogram.
const NUMBER_POOL: usize = 50;
/// `0x1000000`, the values of the counter of an `ObjectId`.
const COUNTER_VALUES: f64 = 16_777_216.0;

fn is_numeric(type_: BsonType) -> bool {
    matches!(type_, BsonType::Int | BsonType::Long | BsonType::Decimal | BsonType::Double)
}

/// The range numbers or dates are drawn in: the smallest and the largest seen, and the histogram.
struct NumberRange {
    min: f64,
    max: f64,
    /// Each bin: where it starts, where it ends, how many values are in it.
    bins: Vec<(Option<f64>, Option<f64>, f64)>,
}

impl NumberRange {
    fn of(type_: &TypeSchema) -> Self {
        let min = to_number_of(type_.min.as_ref()).unwrap_or(0.0);
        let max = to_number_of(type_.max.as_ref()).unwrap_or(min);
        let bins =
            type_.bins.iter().flatten().map(|bin| (to_number(&bin.from), to_number(&bin.to), bin.count)).collect();
        Self { min, max, bins }
    }
}

/// How the values of one type of a field are made.
enum Plan {
    /// One of the values seen, as often as it was.
    Pick { values: Vec<Json>, weights: Vec<f64> },
    /// An `Int32` in the range.
    Int(NumberRange),
    /// An `Int64` in the range.
    Long(NumberRange),
    /// A `Decimal128` in the range, with so many decimals.
    Decimal(NumberRange, Option<f64>),
    /// A `Double` in the range, with the decimals seen.
    Double(NumberRange, Option<f64>),
    /// A date in the range, at UTC midnight when every one seen was.
    Date(NumberRange, bool),
    /// A string, empty as often as one was.
    Text(Make, f64),
    /// A new `ObjectId` created between two times, in seconds.
    ObjectId(f64, f64),
    /// `true` or `false`.
    Bool,
    /// A timestamp of now, counting up.
    Timestamp,
    /// Random bytes of a size and subtype.
    Binary(String, usize),
    /// The example seen, or `null`.
    Constant(Json),
}

/// `ToLength` of a number: what `Array.from({ length })` makes of it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_length(length: f64) -> usize {
    if length.is_nan() || length <= 0.0 { 0 } else { length.floor().min(9_007_199_254_740_991.0) as usize }
}

/// The digits `toFixed` is given, or its `RangeError`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn fixed_digits(digits: f64) -> Decided<usize> {
    let digits = if digits.is_nan() { 0.0 } else { digits.trunc() };
    if !(0.0..=100.0).contains(&digits) {
        return Err(Failure::new("toFixed() digits argument must be between 0 and 100"));
    }
    Ok(digits as usize)
}

/// What `pickWeighted` picks for a draw already made: the item where `at` of the total weight falls.
fn pick_at<T>(at: f64, items: &[T], weight: impl Fn(&T) -> f64) -> Option<&T> {
    let total = items.iter().fold(0.0, |sum, item| sum + weight(item));
    let mut left = at * total;
    for item in items {
        left -= weight(item);
        if left < 0.0 {
            return Some(item);
        }
    }
    items.last()
}

/// The `TypeError` of a field without types, as the TypeScript threw it.
fn no_type() -> Failure {
    Failure::new("Cannot read properties of undefined (reading 'type')")
}

/// What a generator changes as it draws: the draws, the plans of the types met, the counters, the `_id`s made.
struct Generating {
    draw: Draw,
    strings: Strings,
    now: f64,
    /// The plans, by the address of their type in the analysis the generator owns (the TypeScript's `Map` by
    /// object): a type is planned once, however often it is met.
    plans: HashMap<usize, Plan>,
    object_id_counter: f64,
    timestamp_counter: f64,
    next_id: Option<f64>,
    /// The `_id`s generated that are neither `ObjectId`s nor counted, so that none repeats.
    ids: HashSet<String>,
}

/// A new `ObjectId` at a time, in seconds: its counter goes up by one.
fn object_id(draw: &mut Draw, counter: &mut f64, seconds: f64) -> String {
    *counter = (*counter + 1.0) % COUNTER_VALUES;
    let time = hex(seconds.floor(), 8);
    format!("{time}{}{}", draw.hex_chars(10), hex(*counter, 6))
}

impl Generating {
    fn object<'s>(&mut self, fields: impl IntoIterator<Item = &'s FieldSchema>) -> Decided<JsonDocument> {
        let mut document = JsonObject::new();
        for field in fields {
            if field.of > 0.0 && self.draw.random() < field.count / field.of {
                let type_ = self.pick_type(field)?;
                if let Some(value) = self.value(type_, field, &field.name)? {
                    document.insert(field.name.clone(), value);
                }
            }
        }
        Ok(js_ordered(document))
    }

    fn pick_type<'s>(&mut self, field: &'s FieldSchema) -> Decided<&'s TypeSchema> {
        if let [only] = field.types.as_slice() {
            return Ok(only);
        }
        pick_weighted(&mut self.draw.random, &field.types, |type_, _| type_.count).ok_or_else(no_type)
    }

    fn value(&mut self, type_: &TypeSchema, field: &FieldSchema, name: &str) -> Decided<Option<Json>> {
        match type_.type_ {
            BsonType::Object => Ok(Some(Json::Object(self.object(field.fields.iter().flatten())?))),
            BsonType::Array => {
                let length = self.array_length(type_);
                let Some(elements) = type_.elements.as_deref() else {
                    return Ok(Some(Json::Array(Vec::new())));
                };
                let mut items = Vec::new();
                for _ in 0..to_length(length) {
                    let element = self.pick_type(elements)?;
                    items.push(self.value(element, elements, name)?.unwrap_or(Json::Null));
                }
                Ok(Some(Json::Array(items)))
            }
            BsonType::Null => Ok(Some(Json::Null)),
            _ => {
                let key = std::ptr::from_ref(type_).addr();
                if !self.plans.contains_key(&key) {
                    let plan = self.plan(type_, name);
                    self.plans.insert(key, plan);
                }
                self.run(key)
            }
        }
    }

    fn array_length(&mut self, type_: &TypeSchema) -> f64 {
        let lengths = type_.lengths.unwrap_or(Lengths { min: 0.0, max: 0.0, avg: 0.0 });
        let counts = type_.details.as_ref().and_then(|details| details.lengths.as_deref()).unwrap_or_default();
        if !counts.is_empty() {
            let covered = counts.iter().fold(0.0, |sum, each| sum + each.count);
            let drawn = self.draw.random() * math_max(type_.count, covered);
            if drawn < covered {
                let picked = pick_at(drawn / covered, counts, |each| each.count);
                return json_to_number(picked.map(|each| &each.value));
            }
        }
        lengths.min + self.draw.below(lengths.max - lengths.min + 1.0)
    }

    /// An `_id`: a new `ObjectId`, a number counting up, or a value like the field's that does not repeat.
    fn id(&mut self, field: &FieldSchema) -> Decided<Option<Json>> {
        let type_ = self.pick_type(field)?;
        if type_.type_ == BsonType::ObjectId {
            let seconds = self.now / 1000.0;
            return Ok(Some(json!({ "$oid": object_id(&mut self.draw, &mut self.object_id_counter, seconds) })));
        }
        if matches!(type_.type_, BsonType::Int | BsonType::Long) {
            let next = self.next_id.unwrap_or_else(|| to_number_of(type_.max.as_ref()).unwrap_or(0.0).floor() + 1.0);
            self.next_id = Some(next + 1.0);
            let text = js_number_text(next);
            return Ok(Some(if type_.type_ == BsonType::Int && next <= LARGEST_INT32 {
                json!({ "$numberInt": text })
            } else {
                json!({ "$numberLong": text })
            }));
        }
        let mut value = Some(Json::Null);
        for _ in 0..20 {
            value = self.value(type_, field, "_id")?;
            if self.ids.insert(json_text_of(value.as_ref())) {
                break;
            }
        }
        Ok(value)
    }

    /// How the values of one type of a field are made.
    #[allow(clippy::cast_precision_loss)]
    fn plan(&self, type_: &TypeSchema, name: &str) -> Plan {
        let pool = pool_of(type_);
        let date_or_number = is_numeric(type_.type_) || type_.type_ == BsonType::Date;
        if let Some(pool) = pool
            && (pool.len() <= NUMBER_POOL || !date_or_number)
            && name != "_id"
            && (type_.type_ == BsonType::Bool || pool.len() <= 1 || type_.count >= 2.0 * pool.len() as f64)
        {
            let values = pool.iter().map(|each| canonical_of(&each.value, type_.type_)).collect();
            return Plan::Pick { values, weights: pool.iter().map(|each| each.count).collect() };
        }
        let decimals = type_.details.as_ref().and_then(|details| details.decimals);
        match type_.type_ {
            BsonType::Int => Plan::Int(NumberRange::of(type_)),
            BsonType::Long => Plan::Long(NumberRange::of(type_)),
            BsonType::Decimal => Plan::Decimal(NumberRange::of(type_), decimals),
            BsonType::Double => Plan::Double(NumberRange::of(type_), decimals),
            BsonType::Date => {
                let date_only = type_.details.as_ref().and_then(|details| details.date_only) == Some(true);
                Plan::Date(NumberRange::of(type_), date_only)
            }
            BsonType::String => self.string_plan(type_, name),
            BsonType::ObjectId => self.object_id_plan(type_),
            BsonType::Bool => Plan::Bool,
            _ => self.other_plan(type_),
        }
    }

    /// A number in the range seen, following the histogram; integers stay integers.
    fn draw_number(draw: &mut Draw, range: &NumberRange, integer: bool) -> f64 {
        let (min, max) = (range.min, range.max);
        let top = if integer { max + 1.0 } else { max };
        let mut low = min;
        let mut high = top;
        if !range.bins.is_empty()
            && let Some((from, to, _)) = pick_weighted(&mut draw.random, &range.bins, |each, _| each.2)
        {
            low = math_max(min, from.unwrap_or(min));
            high = math_max(low, math_min(top, to.unwrap_or(top)));
        }
        let drawn = low + draw.random() * (high - low);
        if integer { math_min(max, drawn.floor()) } else { math_min(max, drawn) }
    }

    fn run(&mut self, key: usize) -> Decided<Option<Json>> {
        let Self { draw, plans, object_id_counter, timestamp_counter, now, .. } = self;
        let Some(plan) = plans.get(&key) else {
            return Ok(None);
        };
        let value = match plan {
            Plan::Pick { values, weights } => {
                let weight = |_: &Json, index: usize| weights.get(index).copied().unwrap_or(0.0);
                return Ok(pick_weighted(&mut draw.random, values, weight).cloned());
            }
            Plan::Int(range) => {
                let drawn = Self::draw_number(draw, range, true);
                json!({ "$numberInt": js_number_text(math_max(SMALLEST_INT32, math_min(LARGEST_INT32, drawn))) })
            }
            Plan::Long(range) => json!({ "$numberLong": js_number_text(Self::draw_number(draw, range, true)) }),
            Plan::Decimal(range, decimals) => {
                let drawn = Self::draw_number(draw, range, false);
                let digits = fixed_digits(math_min(decimals.unwrap_or(2.0), 20.0))?;
                json!({ "$numberDecimal": to_fixed(drawn, digits) })
            }
            Plan::Double(range, decimals) => {
                let drawn = Self::draw_number(draw, range, false);
                let value = match decimals {
                    Some(decimals) if *decimals < MOST_DECIMALS => {
                        string_to_number(&to_fixed(drawn, fixed_digits(*decimals)?))
                    }
                    _ => drawn,
                };
                json!({ "$numberDouble": double_text(value) })
            }
            Plan::Date(range, date_only) => {
                let milliseconds = math_round(Self::draw_number(draw, range, false));
                let at = if *date_only { (milliseconds / DAY).floor() * DAY } else { milliseconds };
                json!({ "$date": { "$numberLong": js_number_text(at) } })
            }
            Plan::Text(make, empty_share) => {
                if *empty_share > 0.0 && draw.random() < *empty_share {
                    Json::String(String::new())
                } else {
                    Json::String(make(draw))
                }
            }
            Plan::ObjectId(from, to) => {
                let seconds = from + draw.random() * (to - from);
                json!({ "$oid": object_id(draw, object_id_counter, seconds) })
            }
            Plan::Bool => Json::Bool(draw.random() < 0.5),
            Plan::Timestamp => {
                *timestamp_counter += 1.0;
                json!({ "$timestamp": { "t": js_number((*now / 1000.0).floor()), "i": js_number(*timestamp_counter) } })
            }
            Plan::Binary(sub_type, size) => {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let mut bytes: Vec<u8> = (0..*size).map(|_| draw.below(256.0) as u8).collect();
                if sub_type == "04" && *size == 16 {
                    bytes[6] = (bytes[6] & 0x0f) | 0x40;
                    bytes[8] = (bytes[8] & 0x3f) | 0x80;
                }
                json!({ "$binary": { "base64": base64_encode(&bytes), "subType": sub_type } })
            }
            Plan::Constant(example) => example.clone(),
        };
        Ok(Some(value))
    }

    /// New `ObjectId`s created between the earliest and the latest time of those seen.
    fn object_id_plan(&self, type_: &TypeSchema) -> Plan {
        let times: Vec<f64> = pool_of(type_)
            .or(type_.top.as_deref())
            .unwrap_or_default()
            .iter()
            .filter_map(|each| each.value.as_object().and_then(|value| value.get("$oid")).and_then(Json::as_str))
            .map(|oid| parse_int_hex(&utf16_slice(oid, 0.0, 8.0)))
            .filter(|seconds| !seconds.is_nan())
            .collect();
        if times.is_empty() {
            return Plan::ObjectId(self.now / 1000.0, self.now / 1000.0);
        }
        let from = times.iter().copied().fold(f64::INFINITY, f64::min);
        let to = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        Plan::ObjectId(from, to)
    }

    fn other_plan(&self, type_: &TypeSchema) -> Plan {
        let example = type_.details.as_ref().and_then(|details| details.example.clone());
        let binary = example.as_ref().and_then(|example| example.get("$binary")).and_then(Json::as_object);
        if type_.type_ == BsonType::BinData
            && let Some(binary) = binary
        {
            return Self::binary_plan(binary);
        }
        if type_.type_ == BsonType::Timestamp {
            return Plan::Timestamp;
        }
        Plan::Constant(example.unwrap_or(Json::Null))
    }

    /// Random bytes of the example's size and subtype; 16 bytes of subtype 4 are a version-4 UUID.
    #[allow(clippy::cast_precision_loss)]
    fn binary_plan(binary: &JsonObject) -> Plan {
        let sub_type = binary.get("subType").and_then(Json::as_str).unwrap_or("00").to_owned();
        let base64 = binary.get("base64").and_then(Json::as_str).unwrap_or_default();
        let padding = if base64.ends_with("==") {
            2.0
        } else if base64.ends_with('=') {
            1.0
        } else {
            0.0
        };
        let length = datardo_shared::js::utf16_length(base64) as f64;
        let size = math_max(0.0, (length * 3.0 / 4.0).floor() - padding);
        Plan::Binary(sub_type, to_length(size))
    }

    fn string_plan(&self, type_: &TypeSchema, name: &str) -> Plan {
        let seen: Vec<(&str, f64)> = pool_of(type_)
            .or(type_.top.as_deref())
            .unwrap_or_default()
            .iter()
            .filter_map(|each| each.value.as_str().map(|value| (value, each.count)))
            .collect();
        let examples: Vec<String> =
            seen.iter().filter(|(value, _)| !value.is_empty()).map(|(value, _)| (*value).to_owned()).collect();
        let empty = seen.iter().find(|(value, _)| value.is_empty()).map_or(0.0, |(_, count)| *count);
        let chars = type_.details.as_ref().and_then(|details| details.chars).unwrap_or_else(|| lengths_of(&examples));
        let length = self.strings.length_plan(&examples, chars);
        let make = self.strings.kind(&name_key(name), &examples, length);
        let empty_share = if type_.count > 0.0 { empty / type_.count } else { 0.0 };
        Plan::Text(make, empty_share)
    }
}

/// Generates documents one at a time, so that any number can be inserted batch by batch.
pub struct DocumentGenerator {
    /// The analysis, owned so that its types keep their addresses while the generator plans them.
    schema: SchemaSummary,
    generating: Generating,
}

impl DocumentGenerator {
    /// A generator of documents like those of the analysis.
    #[must_use]
    pub fn new(schema: SchemaSummary, options: &GenerateOptions) -> Self {
        let mut draw = Draw::new(seeded_random(&options.seed));
        let object_id_counter = draw.below(COUNTER_VALUES);
        let generating = Generating {
            draw,
            strings: Strings::new(options.now),
            now: options.now,
            plans: HashMap::new(),
            object_id_counter,
            timestamp_counter: 0.0,
            next_id: options.next_id,
            ids: HashSet::new(),
        };
        Self { schema, generating }
    }

    /// The next document.
    ///
    /// # Errors
    /// What the TypeScript threw: a field of the analysis without types, decimals `toFixed` refuses.
    pub fn next_document(&mut self) -> Decided<JsonDocument> {
        let Self { schema, generating } = self;
        let id = schema.fields.iter().find(|field| field.name == "_id");
        let id_value = match id {
            None => {
                let seconds = generating.now / 1000.0;
                Some(json!({ "$oid": object_id(&mut generating.draw, &mut generating.object_id_counter, seconds) }))
            }
            Some(id) => generating.id(id)?,
        };
        let rest = schema.fields.iter().filter(|field| id.is_none_or(|id| !std::ptr::eq(*field, id)));
        let mut document = JsonObject::new();
        if let Some(id_value) = id_value {
            document.insert("_id".to_owned(), id_value);
        }
        for (name, value) in generating.object(rest)? {
            document.insert(name, value);
        }
        Ok(js_ordered(document))
    }
}

/// A generator of documents like those of the analysis.
#[must_use]
pub fn document_generator(schema: SchemaSummary, options: &GenerateOptions) -> DocumentGenerator {
    DocumentGenerator::new(schema, options)
}

/// Feature: transfer.generate-values — the next document of a generator.
///
/// # Errors
/// As [`DocumentGenerator::next_document`].
pub fn next_document(generator: &mut DocumentGenerator) -> Decided<JsonDocument> {
    generator.next_document()
}

/// `count` documents at once.
///
/// # Errors
/// As [`DocumentGenerator::next_document`].
pub fn generate_documents(
    schema: &SchemaSummary,
    count: usize,
    options: &GenerateOptions,
) -> Decided<Vec<JsonDocument>> {
    let mut generator = document_generator(schema.clone(), options);
    (0..count).map(|_| next_document(&mut generator)).collect()
}

/// `count` new `ObjectId`s, all different, with the time `now` and a counter, their other bytes drawn from `salt`: an
/// import gives its documents without `_id` one, so that the undo can delete them.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn new_object_ids(count: usize, now: f64, salt: &str) -> Vec<Json> {
    let mut draw = Draw::new(seeded_random(&format!("{}\n{salt}", js_number_text(now))));
    let seconds = hex((now / 1000.0).floor(), 8);
    let middle = draw.hex_chars(10);
    let start = draw.below(COUNTER_VALUES);
    (0..count)
        .map(|index| json!({ "$oid": format!("{seconds}{middle}{}", hex((start + index as f64) % COUNTER_VALUES, 6)) }))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "what a test does not expect fails it")]
    use super::*;
    use crate::transfer::generate::sample::analyze_sample;
    use crate::transfer::testing::generate_values_fixture;

    /// `Date.UTC(2026, 10, 19, 12, 0, 0)`.
    const NOW: f64 = 1_795_089_600_000.0;

    fn options() -> GenerateOptions {
        GenerateOptions { seed: "42".to_owned(), now: NOW, next_id: None }
    }

    fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    fn documents_of(values: Vec<Json>) -> Vec<JsonDocument> {
        values.into_iter().map(|value| value.as_object().unwrap().clone()).collect()
    }

    fn analysis_of(values: Vec<Json>) -> SchemaSummary {
        analyze_sample(&documents_of(values))
    }

    fn generated(analysis: &SchemaSummary, count: usize, options: &GenerateOptions) -> Vec<JsonDocument> {
        generate_documents(analysis, count, options).unwrap()
    }

    #[allow(clippy::cast_precision_loss)]
    fn share(documents: &[JsonDocument], test: impl Fn(&JsonDocument) -> bool) -> f64 {
        documents.iter().filter(|document| test(document)).count() as f64 / documents.len() as f64
    }

    /// `expect(value).toBeCloseTo(expected, 1)`.
    fn close_to(value: f64, expected: f64) -> bool {
        (value - expected).abs() < 0.05
    }

    #[test]
    fn gives_the_documents_of_the_typescript_for_each_analysis_seed_and_time() {
        let fixture = generate_values_fixture();
        let generations = fixture["generations"].as_array().unwrap();
        assert_eq!(generations.len(), 42);
        for each in generations {
            let name = each["analysis"].as_str().unwrap();
            let analysis = if fixture["analyses"].get(name).is_some() {
                &fixture["analyses"][name]
            } else {
                &fixture["written"][name]
            };
            let analysis: SchemaSummary = serde_json::from_value(analysis.clone()).unwrap();
            let options = GenerateOptions {
                seed: each["seed"].as_str().unwrap().to_owned(),
                now: each["now"].as_f64().unwrap(),
                next_id: each["nextId"].as_f64(),
            };
            let expected = each["documents"].as_array().unwrap();
            let made: Vec<Json> =
                generated(&analysis, expected.len(), &options).into_iter().map(Json::Object).collect();
            assert_eq!(
                serde_json::to_string(&made).unwrap(),
                serde_json::to_string(expected).unwrap(),
                "{name} with the seed {:?}",
                options.seed
            );
        }
    }

    #[test]
    fn gives_the_object_ids_of_the_typescript() {
        let fixture = generate_values_fixture();
        for each in fixture["objectIds"].as_array().unwrap() {
            let count = usize::try_from(each["count"].as_u64().unwrap()).unwrap();
            let ids = new_object_ids(count, each["now"].as_f64().unwrap(), each["salt"].as_str().unwrap());
            assert_eq!(Json::Array(ids), each["ids"]);
        }
    }

    mod transfer_generate_values {
        use super::*;
        use datardo_shared::js::{base64_decode, base64_encode, parse_int_hex};
        use std::collections::HashSet;

        #[test]
        fn counts_integer_ids_up_from_the_largest_analyzed_or_from_next_id_an_int_beyond_32_bits_is_a_long() {
            let analysis =
                analysis_of(vec![json!({ "_id": int(1) }), json!({ "_id": int(7) }), json!({ "_id": int(3) })]);
            let ids = |documents: Vec<JsonDocument>| -> Vec<Json> {
                documents.into_iter().map(|document| document["_id"].clone()).collect()
            };
            assert_eq!(ids(generated(&analysis, 3, &options())), [int(8), int(9), int(10)]);
            let from_100 = GenerateOptions { next_id: Some(100.0), ..options() };
            assert_eq!(ids(generated(&analysis, 2, &from_100)), [int(100), int(101)]);
            let beyond = GenerateOptions { next_id: Some(2_147_483_648.0), ..options() };
            assert_eq!(ids(generated(&analysis, 1, &beyond)), [json!({ "$numberLong": "2147483648" })]);
        }

        #[test]
        fn makes_300_different_string_ids_shaped_like_ord_1000_ord_1007() {
            let analysis =
                analysis_of((0..50).map(|index| json!({ "_id": format!("ORD-{}", 1000 + index * 7) })).collect());
            let ids: Vec<Json> =
                generated(&analysis, 300, &options()).into_iter().map(|document| document["_id"].clone()).collect();
            let distinct: HashSet<String> = ids.iter().map(ToString::to_string).collect();
            assert_eq!(distinct.len(), 300);
            assert!(ids.iter().all(|id| id.as_str().is_some_and(|id| {
                id.len() == 8 && id.starts_with("ORD-") && id[4..].chars().all(|character| character.is_ascii_digit())
            })));
        }

        #[test]
        fn uses_the_few_values_seen_in_about_the_same_shares() {
            let statuses: Vec<Json> = std::iter::repeat_n("active", 60)
                .chain(std::iter::repeat_n("pending", 30))
                .chain(std::iter::repeat_n("closed", 10))
                .map(|status| json!({ "status": status }))
                .collect();
            let documents = generated(&analysis_of(statuses), 3000, &options());
            assert!(close_to(share(&documents, |document| document["status"] == "active"), 0.6));
            assert!(close_to(share(&documents, |document| document["status"] == "pending"), 0.3));
            assert!(close_to(share(&documents, |document| document["status"] == "closed"), 0.1));
        }

        #[test]
        fn ends_every_email_with_the_domain_seen() {
            let names = ["ada", "lin", "joe", "kim", "max", "sam", "tom", "eva"];
            let analysis =
                analysis_of(names.iter().map(|name| json!({ "email": format!("{name}@example.org") })).collect());
            let documents = generated(&analysis, 200, &options());
            assert!(
                documents
                    .iter()
                    .all(|document| document["email"].as_str().is_some_and(|email| email.ends_with("@example.org")))
            );
        }

        #[test]
        #[allow(clippy::cast_precision_loss)]
        fn draws_doubles_with_at_most_2_decimals_between_1_and_99() {
            let prices = (0..80)
                .map(|index| json!({ "price": { "$numberDouble": to_fixed(1.0 + f64::from(index) * 1.2375, 2) } }))
                .collect();
            for document in generated(&analysis_of(prices), 500, &options()) {
                let price = document["price"]["$numberDouble"].as_str().unwrap();
                let number = string_to_number(price);
                assert!((1.0..=99.0).contains(&number), "{price}");
                let (whole, fraction) = price.split_once('.').unwrap();
                assert!(!whole.is_empty() && whole.chars().all(|character| character.is_ascii_digit()), "{price}");
                assert!(
                    (1..=2).contains(&fraction.len()) && fraction.chars().all(|character| character.is_ascii_digit())
                );
            }
        }

        #[test]
        fn gives_an_int32_field_seen_in_half_of_the_documents_to_about_half() {
            let analysis = analysis_of(
                (0..100).map(|index| if index % 2 == 0 { json!({ "qty": int(index) }) } else { json!({}) }).collect(),
            );
            let documents = generated(&analysis, 2000, &options());
            assert!(close_to(share(&documents, |document| document.contains_key("qty")), 0.5));
            assert!(
                documents.iter().filter_map(|document| document.get("qty")).all(|qty| qty.get("$numberInt").is_some())
            );
        }

        #[test]
        fn gives_an_empty_analysis_documents_with_only_an_object_id_id_created_at_now() {
            let empty = SchemaSummary { sampled: 0.0, fields: Vec::new() };
            let documents = generated(&empty, 1, &options());
            let document = &documents[0];
            assert_eq!(document.keys().collect::<Vec<_>>(), ["_id"]);
            let oid = document["_id"]["$oid"].as_str().unwrap();
            assert_eq!(parse_int_hex(&oid[..8]), (NOW / 1000.0).floor());
        }

        #[test]
        fn gives_the_same_documents_for_the_same_analysis_seed_and_now_others_for_another_seed() {
            let analysis = analysis_of(vec![
                json!({ "name": "Ada Smith", "n": int(3) }),
                json!({ "name": "Lin Chen", "n": int(9) }),
            ]);
            assert_eq!(generated(&analysis, 20, &options()), generated(&analysis, 20, &options()));
            let other = GenerateOptions { seed: "43".to_owned(), ..options() };
            assert_ne!(generated(&analysis, 20, &options()), generated(&analysis, 20, &other));
            let mut generator = document_generator(analysis.clone(), &options());
            let two = [next_document(&mut generator).unwrap(), next_document(&mut generator).unwrap()];
            assert_eq!(two.to_vec(), generated(&analysis, 2, &options()));
        }

        /// Whether a value is canonical Extended JSON: no plain number anywhere, wrappers of their own shape.
        fn canonical_json(value: &Json) -> bool {
            match value {
                Json::Number(_) => false,
                Json::Array(items) => items.iter().all(canonical_json),
                Json::Object(object) if object.contains_key("$timestamp") => {
                    object["$timestamp"]["t"].is_u64() && object["$timestamp"]["i"].is_u64()
                }
                Json::Object(object) if object.contains_key("$date") => {
                    object["$date"]["$numberLong"].as_str().is_some_and(|text| !string_to_number(text).is_nan())
                }
                Json::Object(object) if object.contains_key("$binary") => {
                    object["$binary"]["base64"].as_str().is_some_and(|text| base64_decode(text).is_some())
                }
                Json::Object(object) => object.values().all(canonical_json),
                _ => true,
            }
        }

        #[test]
        fn gives_valid_canonical_extended_json_id_first() {
            let analysis = analysis_of(vec![
                json!({
                    "_id": { "$oid": "64b000000000000000000001" },
                    "at": { "$date": { "$numberLong": "1700000000000" } },
                    "tags": ["a", "b"],
                    "sub": { "x": int(1) },
                }),
                json!({
                    "_id": { "$oid": "64b000000000000000000002" },
                    "at": { "$date": { "$numberLong": "1700000500000" } },
                    "tags": [],
                    "n": { "$numberLong": "5" },
                }),
            ]);
            for document in generated(&analysis, 50, &options()) {
                assert_eq!(document.keys().next().map(String::as_str), Some("_id"));
                let oid = document["_id"]["$oid"].as_str().unwrap();
                assert!(oid.len() == 24 && oid.chars().all(|character| character.is_ascii_hexdigit()));
                assert!(canonical_json(&Json::Object(document.clone())), "{document:?}");
            }
        }

        #[test]
        fn gives_a_field_seen_as_int32_in_70_and_string_in_30_about_those_shares() {
            let documents = (0..100)
                .map(|index| json!({ "v": if index < 70 { int(index) } else { json!(format!("s{index} text")) } }));
            let generated = generated(&analysis_of(documents.collect()), 3000, &options());
            assert!(close_to(share(&generated, |document| document["v"].is_object()), 0.7));
        }

        #[test]
        fn keeps_dates_at_utc_midnight_when_every_date_seen_was() {
            let seen: i64 = 1_700_006_400_000;
            let start = seen - seen % 86_400_000;
            let analysis = analysis_of(
                (0..60)
                    .map(|index| json!({ "on": { "$date": { "$numberLong": (start + index * 86_400_000).to_string() } } }))
                    .collect(),
            );
            for document in generated(&analysis, 100, &options()) {
                let milliseconds = string_to_number(document["on"]["$date"]["$numberLong"].as_str().unwrap());
                assert_eq!(milliseconds % DAY, 0.0);
            }
        }

        #[test]
        fn makes_a_16_byte_binary_of_subtype_4_a_version_4_uuid() {
            let uuid = json!({ "ref": { "$binary": { "base64": "ABEiM0RVZneImaq7zN3u/w==", "subType": "04" } } });
            let documents = (0..60)
                .map(|index: u32| {
                    if index == 0 {
                        return uuid.clone();
                    }
                    let bytes: Vec<u8> = (0..16).map(|at: u32| u8::try_from((at * index) % 256).unwrap()).collect();
                    json!({ "ref": { "$binary": { "base64": base64_encode(&bytes), "subType": "04" } } })
                })
                .collect();
            for document in generated(&analysis_of(documents), 20, &options()) {
                let bytes = base64_decode(document["ref"]["$binary"]["base64"].as_str().unwrap()).unwrap();
                assert_eq!(bytes.len(), 16);
                assert_eq!(bytes[6] >> 4, 4);
                assert_eq!(bytes[8] >> 6, 2);
            }
        }

        #[test]
        fn does_not_repeat_string_ids_among_300_documents() {
            let analysis = analysis_of(
                ["alpha", "beta", "gamma", "delta", "omega"].iter().map(|name| json!({ "_id": name })).collect(),
            );
            let ids: HashSet<String> =
                generated(&analysis, 300, &options()).iter().map(|document| document["_id"].to_string()).collect();
            assert!(ids.len() > 290);
        }

        #[test]
        fn draws_numbers_in_0_1_from_a_seed_the_same_for_the_same_seed() {
            let mut one = seeded_random("x");
            let mut other = seeded_random("x");
            let drawn: Vec<f64> = (0..5).map(|_| one.next_number()).collect();
            assert_eq!(drawn, (0..5).map(|_| other.next_number()).collect::<Vec<_>>());
            assert!(drawn.iter().all(|value| (0.0..1.0).contains(value)));
        }

        #[test]
        fn gives_an_import_new_object_ids_all_different_at_now() {
            let ids = new_object_ids(1000, NOW, "orders.jsonl");
            let oids: Vec<&str> = ids.iter().map(|id| id["$oid"].as_str().unwrap()).collect();
            assert_eq!(oids.iter().collect::<HashSet<_>>().len(), 1000);
            assert!(oids.iter().all(|oid| {
                oid.len() == 24
                    && oid.chars().all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character))
                    && parse_int_hex(&oid[..8]) == (NOW / 1000.0).floor()
            }));
        }
    }
}
