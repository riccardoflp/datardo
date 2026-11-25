//! Ported from `src/features/aggregate/complete/fields.ts`
//! The fields suggested in a stage, from documents: those of a sample of the collection, or the output the table shows.
//! Each dotted path once, the elements of an array under the path of the array, with its BSON types, the share of the
//! documents (or of the objects holding it) that have it, and its most frequent values. Ported from Mongoster's
//! `fieldHints` (`src/shared/complete.ts`), read from the documents rather than from a schema summary.

use crate::monitor::parts::ejson::json_text;
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A value of a field and the number of times it was seen.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ValueCount {
    /// The value.
    pub value: Json,
    /// How many times it was seen.
    pub count: u64,
}

/// The lengths of the arrays of numbers of a field.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct VectorLengths {
    /// The shortest.
    pub min: u64,
    /// The longest.
    pub max: u64,
}

/// A field seen in the documents.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FieldHint {
    /// Its dotted path.
    pub path: String,
    /// Its BSON types, `string`, `int`, `objectId`…, in the order they were seen.
    pub types: Vec<String>,
    /// The share of the documents (or of the objects holding it) that have the field, 0 to 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub ratio: f64,
    /// Its most frequent values, ten at most, the most frequent first.
    pub values: Vec<ValueCount>,
    /// Arrays of numbers only: their lengths, so that the `path` of `$vectorSearch` suggests it first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<VectorLengths>,
}

/// A search index of the collection, suggested in the `index` of `$search` and `$vectorSearch`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SearchIndexHint {
    /// Its name.
    pub name: String,
    /// `search` or `vectorSearch`.
    #[serde(rename = "type")]
    pub type_: String,
    /// Its status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

const MOST_VALUES: usize = 10;
const NUMBER_TYPES: &[&str] = &["int", "long", "double", "decimal"];

fn wrapper_type(key: &str) -> Option<&'static str> {
    Some(match key {
        "$oid" => "objectId",
        "$date" => "date",
        "$numberInt" => "int",
        "$numberLong" => "long",
        "$numberDouble" => "double",
        "$numberDecimal" => "decimal",
        "$binary" => "binData",
        "$regularExpression" => "regex",
        "$timestamp" => "timestamp",
        "$minKey" => "minKey",
        "$maxKey" => "maxKey",
        "$undefined" => "undefined",
        "$code" => "javascript",
        "$symbol" => "symbol",
        "$dbPointer" => "dbPointer",
        _ => return None,
    })
}

/// The BSON type of a value in canonical Extended JSON.
#[must_use]
pub fn bson_type(value: &Json) -> &'static str {
    match value {
        Json::Null => "null",
        Json::Array(_) => "array",
        Json::String(_) => "string",
        Json::Bool(_) => "bool",
        Json::Number(number) => {
            if number.as_f64().is_some_and(|each| each.fract() == 0.0) {
                "int"
            } else {
                "double"
            }
        }
        Json::Object(object) => {
            let first = object.keys().next();
            match first.and_then(|first| wrapper_type(first).map(|typed| (first, typed))) {
                Some((first, typed)) if object.len() == 1 || first == "$code" => typed,
                _ => "object",
            }
        }
    }
}

struct Tally {
    path: String,
    parent: String,
    types: Vec<String>,
    count: u64,
    values: Vec<ValueCount>,
    value_places: HashMap<String, usize>,
    vector: Option<VectorLengths>,
}

#[derive(Default)]
struct Tallies {
    by_path: Vec<Tally>,
    places: HashMap<String, usize>,
    /// How many objects were seen at each prefix: `''` the documents, `items.` the elements of `items`…
    objects: HashMap<String, u64>,
}

impl Tallies {
    fn tally(&mut self, path: String, parent: &str) -> usize {
        if let Some(found) = self.places.get(&path) {
            return *found;
        }
        let place = self.by_path.len();
        self.places.insert(path.clone(), place);
        self.by_path.push(Tally {
            path,
            parent: parent.to_owned(),
            types: vec![],
            count: 0,
            values: vec![],
            value_places: HashMap::new(),
            vector: None,
        });
        place
    }

    fn object(&mut self, value: &JsonObject, prefix: &str) {
        *self.objects.entry(prefix.to_owned()).or_insert(0) += 1;
        for (key, inner) in value {
            let place = self.tally(format!("{prefix}{key}"), prefix);
            if let Some(tally) = self.by_path.get_mut(place) {
                tally.count += 1;
            }
            self.value(place, inner);
        }
    }

    fn value(&mut self, place: usize, value: &Json) {
        let typed = bson_type(value);
        let Some(tally) = self.by_path.get_mut(place) else {
            return;
        };
        if !tally.types.iter().any(|each| each == typed) {
            tally.types.push(typed.to_owned());
        }
        match value {
            Json::Array(elements) => self.array(place, elements),
            Json::Object(object) if typed == "object" => {
                let prefix = format!("{}.", tally.path);
                self.object(object, &prefix);
            }
            _ => {
                let key = json_text(value);
                match tally.value_places.get(&key) {
                    Some(seen) => {
                        if let Some(seen) = tally.values.get_mut(*seen) {
                            seen.count += 1;
                        }
                    }
                    None => {
                        tally.value_places.insert(key, tally.values.len());
                        tally.values.push(ValueCount { value: value.clone(), count: 1 });
                    }
                }
            }
        }
    }

    fn array(&mut self, place: usize, elements: &[Json]) {
        let numbers = !elements.is_empty() && elements.iter().all(|element| NUMBER_TYPES.contains(&bson_type(element)));
        if numbers && let Some(tally) = self.by_path.get_mut(place) {
            let length = u64::try_from(elements.len()).unwrap_or(u64::MAX);
            let (min, max) = tally.vector.map_or((length, length), |seen| (seen.min.min(length), seen.max.max(length)));
            tally.vector = Some(VectorLengths { min, max });
        }
        for element in elements {
            self.value(place, element);
        }
    }

    fn hint(&self, tally: &Tally) -> FieldHint {
        let of = self.objects.get(&tally.parent).copied().unwrap_or(0);
        let mut values = tally.values.clone();
        values.sort_by_key(|value| std::cmp::Reverse(value.count));
        values.truncate(MOST_VALUES);
        #[allow(clippy::cast_precision_loss)]
        let ratio = if of == 0 { 0.0 } else { (tally.count as f64 / of as f64).min(1.0) };
        FieldHint { path: tally.path.clone(), types: tally.types.clone(), ratio, values, vector: tally.vector }
    }
}

/// The fields of documents in canonical Extended JSON, in the order they were first seen.
#[must_use]
pub fn fields_of_documents(documents: &[Json]) -> Vec<FieldHint> {
    let mut tallies = Tallies::default();
    for document in documents {
        if let Json::Object(object) = document
            && bson_type(document) == "object"
        {
            tallies.object(object, "");
        }
    }
    tallies.by_path.iter().map(|tally| tallies.hint(tally)).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;

    /// The documents of `scripts/fixtures/aggregate.ts`, and their fields as TypeScript reads them.
    const FIELDS: &str = include_str!("../../../tests/fixtures/aggregate/complete-fields.json");

    #[test]
    fn reads_the_fields_of_documents_as_typescript_does() {
        let fixture: Json = serde_json::from_str(FIELDS).unwrap();
        let documents = fixture["documents"].as_array().unwrap();
        assert_eq!(to_json(&fields_of_documents(documents)), fixture["fields"]);
    }
}
