//! Ported from `src/features/schema/analysis/tally.ts`
//! The counts an analysis keeps while documents are added (`schema.analyze`): for each field its types, for each type
//! its distinct values, its numbers, its lengths and its elements. Each tally belongs to one analysis and is changed
//! only by it; nothing here is shared between analyses.

use datardo_shared::js;
use crate::schema::types::{BsonType, JsonDocument, bson_type_of, is_value_type, number_of_value};
use datardo_shared::json::Json;
use datardo_shared::js::js_number_text;
use std::collections::HashMap;

/// Distinct values counted per type; those first seen after are not counted, and the type has more.
pub const MOST_DISTINCT: usize = 1000;

/// Different names analyzed in one object, or in the documents taken together.
pub const MOST_FIELDS: usize = 500;

/// The most digits after the decimal point that are counted; an exponent counts as this many.
pub const MOST_DECIMALS: u32 = 15;

const DAY: f64 = 86_400_000.0;

/// A value seen and how many times.
#[derive(Clone, PartialEq, Debug)]
pub struct Seen {
    /// The value.
    pub value: Json,
    /// How many times.
    pub count: u64,
}

/// A number or a date and the value it was read from.
#[derive(Clone, PartialEq, Debug)]
pub struct Extreme {
    /// The number (a date as its milliseconds).
    pub number: f64,
    /// The value.
    pub value: Json,
}

/// The lengths of the strings: the smallest, the largest and their sum.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Characters {
    /// The smallest.
    pub smallest: f64,
    /// The largest.
    pub largest: f64,
    /// Their sum.
    pub sum: f64,
}

/// What is counted of one type of one field.
#[derive(Clone, PartialEq, Debug)]
pub struct TypeTally {
    /// The type.
    pub type_: BsonType,
    /// The values of this type.
    pub count: u64,
    /// The distinct values counted, in the order first seen.
    values: Vec<Seen>,
    /// Where each value is in `values`, by its JSON.
    index: HashMap<String, usize>,
    /// Whether values were seen after the thousandth distinct one.
    pub more: bool,
    /// The finite numbers, dates as milliseconds, for the histogram.
    pub numbers: Vec<f64>,
    /// The smallest number and its value.
    pub smallest: Option<Extreme>,
    /// The largest number and its value.
    pub largest: Option<Extreme>,
    /// The lengths of the arrays.
    pub lengths: Vec<f64>,
    /// The elements of the arrays.
    pub elements: Option<Box<FieldTally>>,
    /// The lengths of the strings.
    pub characters: Option<Characters>,
    /// The most digits after the decimal point.
    pub decimals: u32,
    /// Whether every date is at midnight UTC.
    pub midnight: bool,
    /// The first value of another type.
    pub example: Option<Json>,
}

impl TypeTally {
    /// A tally of a type, nothing counted.
    #[must_use]
    pub fn new(type_: BsonType) -> Self {
        Self {
            type_,
            count: 0,
            values: Vec::new(),
            index: HashMap::new(),
            more: false,
            numbers: Vec::new(),
            smallest: None,
            largest: None,
            lengths: Vec::new(),
            elements: None,
            characters: None,
            decimals: 0,
            midnight: true,
            example: None,
        }
    }

    /// The distinct values counted, in the order first seen.
    #[must_use]
    pub fn values(&self) -> &[Seen] {
        &self.values
    }

    /// Counts a value of a type whose distinct values are counted.
    pub fn add_value(&mut self, value: &Json) {
        let key = js::json_text(value);
        if let Some(seen) = self.index.get(&key).and_then(|at| self.values.get_mut(*at)) {
            seen.count += 1;
        } else if self.values.len() < MOST_DISTINCT {
            self.index.insert(key, self.values.len());
            self.values.push(Seen { value: value.clone(), count: 1 });
        } else {
            self.more = true;
        }
        if let Some(number) = number_of_value(value, self.type_).filter(|number| !number.is_nan()) {
            self.add_number(number, value);
        }
        if let Json::String(text) = value {
            self.add_string(text);
        }
    }

    fn add_number(&mut self, number: f64, value: &Json) {
        if number.is_finite() {
            self.numbers.push(number);
        }
        if self.smallest.as_ref().is_none_or(|smallest| number < smallest.number) {
            self.smallest = Some(Extreme { number, value: value.clone() });
        }
        if self.largest.as_ref().is_none_or(|largest| number > largest.number) {
            self.largest = Some(Extreme { number, value: value.clone() });
        }
        if self.type_ == BsonType::Date && number % DAY != 0.0 {
            self.midnight = false;
        }
        if matches!(self.type_, BsonType::Double | BsonType::Decimal) {
            self.decimals = self.decimals.max(decimals_of(value, number));
        }
    }

    #[allow(clippy::cast_precision_loss)]
    fn add_string(&mut self, value: &str) {
        let length = value.chars().count() as f64;
        let mut characters = self.characters.unwrap_or(Characters { smallest: length, largest: length, sum: 0.0 });
        characters.smallest = js::math_min(characters.smallest, length);
        characters.largest = js::math_max(characters.largest, length);
        characters.sum += length;
        self.characters = Some(characters);
    }
}

/// The digits after the decimal point of a `double` or a `decimal`; an exponent or a long fraction counts as 15.
fn decimals_of(value: &Json, number: f64) -> u32 {
    let inner = match value {
        Json::Object(object) => object.get("$numberDecimal").and_then(Json::as_str),
        _ => None,
    };
    let written = inner.map_or_else(|| js_number_text(number), str::to_owned);
    if written.contains(['e', 'E']) {
        return MOST_DECIMALS;
    }
    // The text is ASCII once it has no exponent and is a number; its length in characters is in UTF-16 units.
    match written.find('.') {
        None => 0,
        Some(dot) => {
            let after = js::utf16_length(written.get(dot + 1..).unwrap_or_default());
            u32::try_from(after).unwrap_or(u32::MAX).min(MOST_DECIMALS)
        }
    }
}

/// What is counted of one field, and of the fields of its object values.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct FieldTally {
    /// The values of the field.
    pub count: u64,
    /// Its types, in the order first seen.
    pub types: Vec<TypeTally>,
    /// The object values seen: what the presence of the nested fields is counted of.
    pub objects: u64,
    /// The fields of its object values, in the order first seen.
    pub fields: Vec<(String, FieldTally)>,
    /// Where each field is in `fields`, by its name.
    field_index: HashMap<String, usize>,
    /// Whether its objects had more than 500 different names.
    pub more_fields: bool,
}

impl FieldTally {
    /// A tally of a field, nothing counted.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Counts one value of the field.
    pub fn add(&mut self, value: &Json) {
        self.count += 1;
        let type_ = bson_type_of(Some(value));
        let at = match self.types.iter().position(|tally| tally.type_ == type_) {
            Some(at) => at,
            None => {
                self.types.push(TypeTally::new(type_));
                self.types.len() - 1
            }
        };
        let Some(tally) = self.types.get_mut(at) else {
            return;
        };
        tally.count += 1;
        if let (BsonType::Object, Json::Object(object)) = (type_, value) {
            self.add_object(object);
            return;
        }
        match value {
            Json::Array(items) => {
                #[allow(clippy::cast_precision_loss)]
                tally.lengths.push(items.len() as f64);
                let elements = tally.elements.get_or_insert_with(Box::default);
                for item in items {
                    elements.add(item);
                }
            }
            _ if is_value_type(type_) => tally.add_value(value),
            _ => {
                if tally.example.is_none() && type_ != BsonType::Null {
                    tally.example = Some(value.clone());
                }
            }
        }
    }

    /// Counts an object: each of its fields, up to the names this tally may hold.
    pub fn add_object(&mut self, object: &JsonDocument) {
        self.objects += 1;
        for (name, value) in object {
            let at = match self.field_index.get(name) {
                Some(at) => *at,
                None => {
                    if self.fields.len() >= MOST_FIELDS {
                        self.more_fields = true;
                        continue;
                    }
                    self.field_index.insert(name.clone(), self.fields.len());
                    self.fields.push((name.clone(), FieldTally::new()));
                    self.fields.len() - 1
                }
            };
            if let Some((_, field)) = self.fields.get_mut(at) {
                field.add(value);
            }
        }
    }
}
