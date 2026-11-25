//! Ported from `src/features/query/field-hints.ts`
//! Feature: query.field-hints
//!
//! Reads a random sample of 500 documents of a collection to know which fields its documents have, of which types,
//! and which values come up most, for the suggestions and the builder. Types are kept apart: an `Int32` is not a
//! `Double`.

use crate::query::mongosh::ejson::{
    BsonType, JsonObject, bson_type, js_entries, json_object, json_quoted, subdocument,
};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, serialize_js_number, to_json};
use datardo_shared::target::Target;
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;

/// How many documents are sampled.
pub const SAMPLE_SIZE: u64 = 500;

/// How long the sample may take, in ms.
pub const HINTS_TIME_LIMIT_MS: u64 = 20_000;

/// How many frequent values are kept for a field.
pub const MOST_VALUES: usize = 10;

/// A value of a field and how many times the sample has it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ValueCount {
    /// The value.
    pub value: Json,
    /// How many times.
    pub count: u64,
}

/// The shortest and the longest length of the arrays of numbers of a field.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct VectorLengths {
    /// The shortest.
    pub min: usize,
    /// The longest.
    pub max: usize,
}

/// A field seen in the sample.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FieldHint {
    /// The dotted path; the fields of the elements of an array are under the array's path: `items.sku`.
    pub path: String,
    /// Its types, the most frequent first.
    pub types: Vec<BsonType>,
    /// The share of the sampled documents (or of the parent objects) that have it, from 0 to 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub ratio: f64,
    /// Its most frequent values, the most frequent first.
    pub values: Vec<ValueCount>,
    /// For a field that only holds arrays of numbers: the shortest and the longest length seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<VectorLengths>,
}

/// `db.orders.aggregate([{ $sample: { size: 500 } }], { maxTimeMS: 20000 })`.
#[must_use]
pub fn sample_request(database: &str, collection: &str) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: Some(collection.to_owned()),
        method: "aggregate".to_owned(),
        arguments: vec![json!([{ "$sample": { "size": SAMPLE_SIZE } }]), json!({ "maxTimeMS": HINTS_TIME_LIMIT_MS })],
        limit: Some(SAMPLE_SIZE),
        time_limit_ms: Some(HINTS_TIME_LIMIT_MS),
        session: None,
    }
}

fn text_of<'a>(fields: Option<&'a JsonObject>, name: &str) -> &'a str {
    fields.and_then(|fields| fields.get(name)).and_then(Json::as_str).unwrap_or_default()
}

fn or_else<'a>(given: &'a str, fallback: Option<&'a str>) -> &'a str {
    if given.is_empty() { fallback.unwrap_or_default() } else { given }
}

/// Feature: query.field-hints — the sample of the collection (or of the view) of `args`.
///
/// # Errors
/// None: the request is always made.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = json_object(Some(args));
    let target = match &context.target {
        Target::Collection { connection, database, collection } => {
            Some((connection.as_str(), database.as_str(), collection.as_str()))
        }
        _ => None,
    };
    let connection = or_else(text_of(fields, "connection"), target.map(|(connection, _, _)| connection));
    let database = or_else(text_of(fields, "database"), target.map(|(_, database, _)| database));
    let collection = or_else(text_of(fields, "collection"), target.map(|(_, _, collection)| collection));
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(connection),
            request: EngineRequest::Mongodb(sample_request(database, collection)),
        }],
        // A sample that fails gives no fields and shows no error: the suggestions are then operators only.
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// What the sample says of one path.
struct Tally {
    present: u64,
    parent: String,
    types: Vec<(BsonType, u64)>,
    values: Vec<ValueCount>,
    value_index: HashMap<String, usize>,
    vector: Option<VectorLengths>,
    /// Whether every array seen here held numbers only.
    numbers_only: bool,
}

const NUMERIC: [BsonType; 4] = [BsonType::Int, BsonType::Long, BsonType::Double, BsonType::Decimal];

#[derive(Default)]
struct Sample {
    tallies: Vec<(String, Tally)>,
    index: HashMap<String, usize>,
    parents: HashMap<String, u64>,
}

impl Sample {
    fn tally(&mut self, path: &str, parent: &str) -> usize {
        if let Some(found) = self.index.get(path) {
            return *found;
        }
        let tally = Tally {
            present: 0,
            parent: parent.to_owned(),
            types: Vec::new(),
            values: Vec::new(),
            value_index: HashMap::new(),
            vector: None,
            numbers_only: true,
        };
        self.tallies.push((path.to_owned(), tally));
        let at = self.tallies.len() - 1;
        self.index.insert(path.to_owned(), at);
        at
    }

    fn get(&mut self, at: usize) -> Option<&mut Tally> {
        self.tallies.get_mut(at).map(|(_, tally)| tally)
    }

    fn object(&mut self, document: &JsonObject, path: &str) {
        *self.parents.entry(path.to_owned()).or_insert(0) += 1;
        for (key, value) in js_entries(document) {
            let child = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
            let at = self.tally(&child, path);
            if let Some(tally) = self.get(at) {
                tally.present += 1;
            }
            self.value(at, &child, value);
        }
    }

    fn value(&mut self, at: usize, path: &str, value: &Json) {
        let kind = bson_type(value);
        if let Some(tally) = self.get(at) {
            match tally.types.iter_mut().find(|(each, _)| *each == kind) {
                Some((_, count)) => *count += 1,
                None => tally.types.push((kind, 1)),
            }
        }
        if let Some(document) = subdocument(Some(value)) {
            self.object(document, path);
        } else if let Json::Array(elements) = value {
            self.array(at, path, elements);
        } else if let Some(tally) = self.get(at) {
            count(tally, value);
        }
    }

    fn array(&mut self, at: usize, path: &str, elements: &[Json]) {
        let numbers = !elements.is_empty() && elements.iter().all(|each| NUMERIC.contains(&bson_type(each)));
        if let Some(tally) = self.get(at) {
            tally.numbers_only &= numbers;
            if numbers {
                let length = elements.len();
                tally.vector = Some(match tally.vector {
                    Some(seen) => VectorLengths { min: seen.min.min(length), max: seen.max.max(length) },
                    None => VectorLengths { min: length, max: length },
                });
            }
        }
        for element in elements {
            if let Some(document) = subdocument(Some(element)) {
                self.object(document, path);
            } else if !element.is_array()
                && let Some(tally) = self.get(at)
            {
                count(tally, element);
            }
        }
    }
}

/// A value as `JSON.stringify` writes it, the keys of an object in JavaScript's order: what tells two values apart.
fn json_text(value: &Json) -> String {
    match value {
        Json::Null => "null".to_owned(),
        Json::Bool(flag) => flag.to_string(),
        Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => json_quoted(text),
        Json::Array(items) => format!("[{}]", items.iter().map(json_text).collect::<Vec<_>>().join(",")),
        Json::Object(object) => format!(
            "{{{}}}",
            js_entries(object)
                .into_iter()
                .map(|(key, item)| format!("{}:{}", json_quoted(key), json_text(item)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

fn count(tally: &mut Tally, value: &Json) {
    let key = json_text(value);
    match tally.value_index.get(&key) {
        Some(at) => {
            if let Some(found) = tally.values.get_mut(*at) {
                found.value = value.clone();
                found.count += 1;
            }
        }
        None => {
            tally.value_index.insert(key, tally.values.len());
            tally.values.push(ValueCount { value: value.clone(), count: 1 });
        }
    }
}

fn hint_of(path: &str, tally: &Tally, parents: &HashMap<String, u64>) -> FieldHint {
    let of = parents.get(&tally.parent).copied().unwrap_or(0);
    let mut values = tally.values.clone();
    values.sort_by_key(|each| std::cmp::Reverse(each.count));
    values.truncate(MOST_VALUES);
    let mut types = tally.types.clone();
    types.sort_by_key(|each| std::cmp::Reverse(each.1));
    let types: Vec<BsonType> = types.into_iter().map(|(kind, _)| kind).collect();
    let vector =
        if tally.numbers_only && types.iter().all(|kind| *kind == BsonType::Array) { tally.vector } else { None };
    #[allow(clippy::cast_precision_loss)]
    let ratio = if of == 0 { 0.0 } else { (tally.present as f64 / of as f64).min(1.0) };
    FieldHint { path: path.to_owned(), types, ratio, values, vector }
}

/// The hints of sampled documents: one per field path, in the order they were first seen.
#[must_use]
pub fn hints_of_documents(documents: &[Json]) -> Vec<FieldHint> {
    let mut sample = Sample::default();
    for document in documents {
        if let Some(document) = subdocument(Some(document)) {
            sample.object(document, "");
        }
    }
    sample.tallies.iter().map(|(path, tally)| hint_of(path, tally, &sample.parents)).collect()
}

/// Feature: query.field-hints — the fields of the sample, with their types, share and most frequent values.
///
/// # Errors
/// None: a reply that is not a list of documents gives no fields.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let hints = match replies.first().map(Reply::to_json) {
        Some(Json::Array(documents)) => hints_of_documents(&documents),
        _ => Vec::new(),
    };
    Ok(to_json(&hints))
}

/// Feature: query.field-hints.
pub const FIELD_HINTS: ReadFeature = ReadFeature { id: "query.field-hints", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;
    use crate::query::testing::context_of;

    fn sent(start: ReadStart) -> MongoRequest {
        match start {
            ReadStart::Request(ReadRequest::Engine { requests, .. }) => match requests.into_iter().next() {
                Some(ConnectionRequest { request: EngineRequest::Mongodb(request), .. }) => request,
                other => panic!("Expected a request to MongoDB, got {other:?}"),
            },
            other => panic!("Expected a request, got {other:?}"),
        }
    }

    fn recorded_sample() -> Json {
        serde_json::from_str(include_str!("../../../../test/fixtures/replies/mongodb-8.2-sample.json"))
            .unwrap_or(Json::Null)
    }

    fn parsed(replies: &[Reply]) -> Vec<FieldHint> {
        let json = parse(replies, &Json::Null).unwrap_or(Json::Null);
        serde_json::from_value(json).unwrap_or_default()
    }

    mod query_field_hints {
        use super::*;

        #[test]
        fn sends_the_sample_of_500_documents_with_a_limit_of_20_seconds() {
            let request = sent(request(&context_of("query.field-hints"), &Json::Null).unwrap_or_else(|error| {
                panic!("{error}");
            }));
            assert_eq!(request.database, "shop");
            assert_eq!(request.collection.as_deref(), Some("orders"));
            assert_eq!(request.method, "aggregate");
            assert_eq!(request.time_limit_ms, Some(20_000));
            assert_eq!(
                request.arguments,
                vec![json!([{ "$sample": { "size": 500 } }]), json!({ "maxTimeMS": 20_000 })]
            );
        }

        #[test]
        fn gives_the_share_of_a_field_and_its_10_most_frequent_values_the_most_frequent_first() {
            let documents: Vec<Json> = (0..500)
                .map(|index| {
                    if index < 400 {
                        json!({ "status": format!("s{}", index % 12), "n": if index < 300 { "common" } else { "other" } })
                    } else {
                        json!({})
                    }
                })
                .collect();
            let hints = hints_of_documents(&documents);
            let status = hints.iter().find(|hint| hint.path == "status");
            assert_eq!(status.map(|hint| hint.ratio), Some(0.8));
            assert_eq!(status.map(|hint| hint.values.len()), Some(10));
            let n = hints.iter().find(|hint| hint.path == "n");
            assert_eq!(
                n.map(|hint| hint.values.clone()),
                Some(vec![
                    ValueCount { value: json!("common"), count: 300 },
                    ValueCount { value: json!("other"), count: 100 },
                ])
            );
        }

        #[test]
        fn keeps_the_types_apart_and_puts_the_fields_of_elements_under_the_array() {
            let found = parsed(&[Reply::Mongo(recorded_sample())]);
            let paths: Vec<&str> = found.iter().map(|hint| hint.path.as_str()).collect();
            assert_eq!(paths, vec!["_id", "status", "total", "items", "items.sku", "items.qty", "vector"]);
            let by_path = |path: &str| found.iter().find(|hint| hint.path == path);
            assert_eq!(by_path("total").map(|hint| hint.types.clone()), Some(vec![BsonType::Double, BsonType::Int]));
            assert_eq!(
                by_path("status").and_then(|hint| hint.values.first().cloned()),
                Some(ValueCount { value: json!("paid"), count: 3 })
            );
            assert_eq!(by_path("items.sku").map(|hint| hint.ratio), Some(1.0));
            assert_eq!(by_path("vector").and_then(|hint| hint.vector), Some(VectorLengths { min: 2, max: 2 }));
            assert_eq!(by_path("items").and_then(|hint| hint.vector), None);
        }

        #[test]
        fn gives_the_fields_of_all_the_documents_of_a_small_collection_and_none_for_a_failed_sample() {
            let documents: Vec<Json> = (0..30).map(|index| json!({ format!("f{index}"): 1 })).collect();
            assert_eq!(hints_of_documents(&documents).len(), 30);
            assert_eq!(parse(&[], &Json::Null).ok(), Some(json!([])));
        }
    }
}
