//! Ported from `src/features/schema/analyze.ts`
//! Feature: schema.analyze
//!
//! From documents, given as canonical Extended JSON with their BSON types, to what the Schema section shows: for each
//! field, in the order in which the names first appear, how many documents have it, its types, their values or ranges,
//! the lengths and elements of its arrays, and its nested fields.
//!
//! The analysis is pure and runs anywhere. On a large sample the runner uses [`start_analysis`]: it adds the documents
//! in batches of [`ANALYSIS_BATCH`], checks between two batches whether it was cancelled, and takes the summary at the
//! end. [`schema_summary`] is the same in one call.

use super::analysis::details::{by_count, type_details};
use super::analysis::tally::{FieldTally, TypeTally};
use super::histogram::{HistogramType, bound_value, ranges};
use datardo_shared::js;
use super::types::{
    BsonType, Extent, FieldSummary, SchemaSummary, TypeSummary, ValueCount, ValueRange, is_value_type, wrapper_key,
};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// How the analysis is asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct AnalyzeOptions {
    /// Adds the details of each type, for `transfer.generate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<bool>,
}

/// The documents a worker adds at once, between two checks for cancellation (Datardo's choice).
pub const ANALYSIS_BATCH: usize = 500;

/// The most frequent values given for a type without ranges.
pub const MOST_FREQUENT: usize = 10;

/// With at most this many distinct values, a number or a date has its values rather than ranges.
pub const FEW_DISTINCT: usize = 10;

fn histogram_type(type_: BsonType) -> Option<HistogramType> {
    match type_ {
        BsonType::Int => Some(HistogramType::Int),
        BsonType::Long => Some(HistogramType::Long),
        BsonType::Double => Some(HistogramType::Double),
        BsonType::Decimal => Some(HistogramType::Decimal),
        BsonType::Date => Some(HistogramType::Date),
        _ => None,
    }
}

fn tenths(value: f64) -> f64 {
    js::math_round(value * 10.0) / 10.0
}

/// A summary of a type with nothing but its type and count.
fn bare(tally: &TypeTally) -> TypeSummary {
    TypeSummary {
        type_: tally.type_,
        count: tally.count,
        distinct: None,
        more: None,
        smallest: None,
        largest: None,
        ranges: None,
        values: None,
        lengths: None,
        elements: None,
        details: None,
    }
}

fn array_summary(tally: &TypeTally, path: &str, label: &str, details: bool) -> TypeSummary {
    let (mut smallest, mut largest, mut sum) = (f64::INFINITY, 0.0, 0.0);
    for length in &tally.lengths {
        smallest = js::math_min(smallest, *length);
        largest = js::math_max(largest, *length);
        sum += length;
    }
    #[allow(clippy::cast_precision_loss)]
    let average = tenths(sum / tally.lengths.len() as f64);
    let elements = tally.elements.as_deref().filter(|elements| elements.count > 0).map(|elements| {
        let place =
            FieldPlace { name: "[]".to_owned(), path: path.to_owned(), label: format!("{label}[]"), of: tally.count };
        Box::new(field_summary(elements, place, details))
    });
    TypeSummary { lengths: Some(Extent { smallest, largest, average }), elements, ..bare(tally) }
}

/// The ranges, or the most frequent values, of a type whose values are counted.
fn values_summary(tally: &TypeTally) -> (Option<Vec<ValueRange>>, Option<Vec<ValueCount>>) {
    let few = !tally.more && tally.values().len() <= FEW_DISTINCT;
    let spread = match (&tally.smallest, &tally.largest) {
        (Some(smallest), Some(largest)) => smallest.number < largest.number,
        _ => false,
    };
    if let Some(type_) = histogram_type(tally.type_)
        && !few
        && spread
        && !tally.numbers.is_empty()
    {
        let found = ranges(&tally.numbers, type_);
        if !found.is_empty() {
            let ranges = found
                .iter()
                .map(|range| ValueRange {
                    from: bound_value(range.from, type_),
                    to: bound_value(range.to, type_),
                    count: range.count,
                })
                .collect();
            return (Some(ranges), None);
        }
    }
    let mut values = by_count(tally.values());
    values.truncate(MOST_FREQUENT);
    (None, Some(values))
}

fn type_summary(tally: &TypeTally, path: &str, label: &str, details: bool) -> TypeSummary {
    let summary = if tally.type_ == BsonType::Array {
        array_summary(tally, path, label, details)
    } else if !is_value_type(tally.type_) {
        bare(tally)
    } else {
        let (ranges, values) = values_summary(tally);
        let extremes = tally.smallest.as_ref().zip(tally.largest.as_ref());
        TypeSummary {
            distinct: Some(tally.values().len() as u64),
            more: tally.more.then_some(true),
            smallest: extremes.map(|(smallest, _)| smallest.value.clone()),
            largest: extremes.map(|(_, largest)| largest.value.clone()),
            ranges,
            values,
            ..bare(tally)
        }
    };
    if details { TypeSummary { details: Some(type_details(tally)), ..summary } } else { summary }
}

/// Where a field is: its name, path and label, and what its presence is counted of.
struct FieldPlace {
    name: String,
    path: String,
    label: String,
    of: u64,
}

fn children_of(tally: &FieldTally, path: &str, label: &str, details: bool) -> Vec<FieldSummary> {
    tally
        .fields
        .iter()
        .map(|(name, field)| {
            let place = FieldPlace {
                name: name.clone(),
                path: if path.is_empty() { name.clone() } else { format!("{path}.{name}") },
                label: if label.is_empty() { name.clone() } else { format!("{label}.{name}") },
                of: tally.objects,
            };
            field_summary(field, place, details)
        })
        .collect()
}

fn field_summary(tally: &FieldTally, place: FieldPlace, details: bool) -> FieldSummary {
    let mut sorted: Vec<&TypeTally> = tally.types.iter().collect();
    sorted.sort_by_key(|each| std::cmp::Reverse(each.count));
    let types = sorted.into_iter().map(|type_| type_summary(type_, &place.path, &place.label, details)).collect();
    let fields = (!tally.fields.is_empty()).then(|| children_of(tally, &place.path, &place.label, details));
    FieldSummary {
        name: place.name,
        path: place.path,
        label: place.label,
        of: place.of,
        count: tally.count,
        types,
        fields,
        more_fields: tally.more_fields.then_some(true),
    }
}

/// An analysis in progress: documents are added in batches, and the summary is taken of what was added.
#[derive(Clone, Debug, Default)]
pub struct SchemaAnalysis {
    root: FieldTally,
    details: bool,
}

impl SchemaAnalysis {
    /// Adds documents; a value that is not a document is skipped and not counted.
    pub fn add(&mut self, documents: &[Json]) {
        for document in documents {
            if let Json::Object(object) = document
                && wrapper_key(Some(document)).is_none()
            {
                self.root.add_object(object);
            }
        }
    }

    /// The summary of the documents added so far.
    #[must_use]
    pub fn summary(&self) -> SchemaSummary {
        SchemaSummary {
            analyzed: self.root.objects,
            fields: children_of(&self.root, "", "", self.details),
            more_fields: self.root.more_fields.then_some(true),
        }
    }
}

/// Starts an analysis, to which documents are added in batches.
#[must_use]
pub fn start_analysis(options: AnalyzeOptions) -> SchemaAnalysis {
    SchemaAnalysis { root: FieldTally::new(), details: options.details == Some(true) }
}

/// Feature: schema.analyze — the summary of a sample of documents.
#[must_use]
pub fn schema_summary(documents: &[Json], options: AnalyzeOptions) -> SchemaSummary {
    let mut analysis = start_analysis(options);
    analysis.add(documents);
    analysis.summary()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod schema_analyze {
        use super::super::*;
        use datardo_shared::json::{JsonObject, to_json};
        use datardo_shared::js::js_number_text;
        use serde_json::json;

        fn schema_documents(name: &str) -> Vec<Json> {
            let text = match name {
                "worked-example" => {
                    include_str!("../../../../test/fixtures/replies/mongodb-8.2-schema-worked-example-documents.json")
                }
                "every-type" => {
                    include_str!("../../../../test/fixtures/replies/mongodb-8.2-schema-every-type-documents.json")
                }
                _ => panic!("no recorded documents {name}"),
            };
            serde_json::from_str(text).unwrap()
        }

        fn int(value: i64) -> Json {
            json!({ "$numberInt": value.to_string() })
        }

        fn double(value: f64) -> Json {
            json!({ "$numberDouble": js_number_text(value) })
        }

        fn summary(documents: &[Json]) -> SchemaSummary {
            schema_summary(documents, AnalyzeOptions::default())
        }

        /// Every field of a summary in the order of the table: each field, its nested fields, then its elements and
        /// theirs.
        fn flattened(fields: &[FieldSummary]) -> Vec<&FieldSummary> {
            fields
                .iter()
                .flat_map(|field| {
                    let mut all = vec![field];
                    all.extend(flattened(field.fields.as_deref().unwrap_or_default()));
                    for type_ in &field.types {
                        if let Some(elements) = &type_.elements {
                            all.extend(flattened(std::slice::from_ref(elements.as_ref())));
                        }
                    }
                    all
                })
                .collect()
        }

        fn row(field: &FieldSummary) -> String {
            let types: Vec<String> = field
                .types
                .iter()
                .map(|type_| format!("{} {}", to_json(&type_.type_).as_str().unwrap(), type_.count))
                .collect();
            format!("{} | {} of {} | {}", field.label, field.count, field.of, types.join(", "))
        }

        fn field_of<'a>(fields: &'a [FieldSummary], label: &str) -> &'a FieldSummary {
            flattened(fields).into_iter().find(|field| field.label == label).expect("the field")
        }

        fn type_of<'a>(field: &'a FieldSummary, type_: &str) -> &'a TypeSummary {
            field.types.iter().find(|each| to_json(&each.type_) == json!(type_)).expect("the type")
        }

        fn values_of(type_: &TypeSummary) -> Vec<(Json, u64)> {
            type_.values.iter().flatten().map(|each| (each.value.clone(), each.count)).collect()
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
        fn gives_the_worked_example_exactly_the_rows_of_its_table_in_that_order() {
            let summary = summary(&schema_documents("worked-example"));
            assert_eq!(summary.analyzed, 4);
            let rows: Vec<String> = flattened(&summary.fields).into_iter().map(row).collect();
            assert_eq!(
                rows,
                [
                    "_id | 4 of 4 | objectId 4",
                    "status | 4 of 4 | string 4",
                    "total | 4 of 4 | double 2, int 1, null 1",
                    "qty | 2 of 4 | int 1, long 1",
                    "address | 3 of 4 | object 2, string 1",
                    "address.city | 2 of 2 | string 2",
                    "address.zip | 1 of 2 | string 1",
                    "items | 3 of 4 | array 3",
                    "items[] | 3 of 3 | object 3",
                    "items[].sku | 3 of 3 | string 3",
                    "items[].qty | 3 of 3 | int 3",
                    "tags | 2 of 4 | array 2",
                    "tags[] | 3 of 2 | string 3",
                ]
            );
        }

        #[test]
        fn gives_the_worked_example_the_values_of_its_table() {
            let summary = summary(&schema_documents("worked-example"));
            let fields = &summary.fields;
            let id = type_of(field_of(fields, "_id"), "objectId");
            assert_eq!(id.distinct, Some(4));
            assert_eq!(values_of(id).iter().map(|(_, count)| *count).collect::<Vec<_>>(), [1, 1, 1, 1]);
            assert_eq!(
                values_of(type_of(field_of(fields, "status"), "string")),
                [(json!("paid"), 3), (json!("new"), 1)]
            );
            let total = field_of(fields, "total");
            assert!(matches(
                &to_json(type_of(total, "double")),
                &json!({ "distinct": 2, "smallest": { "$numberDouble": "7.0" }, "largest": { "$numberDouble": "42.5" } })
            ));
            assert_eq!(values_of(type_of(total, "int")), [(int(12), 1)]);
            assert_eq!(values_of(type_of(field_of(fields, "qty"), "long")), [(json!({ "$numberLong": "5" }), 1)]);
            assert_eq!(values_of(type_of(field_of(fields, "address"), "string")), [(json!("unknown"), 1)]);
            assert_eq!(
                values_of(type_of(field_of(fields, "address.city"), "string")),
                [(json!("Milano"), 1), (json!("Roma"), 1)]
            );
            assert_eq!(
                to_json(&type_of(field_of(fields, "items"), "array").lengths),
                json!({ "smallest": 0, "largest": 2, "average": 1 })
            );
            assert_eq!(
                values_of(type_of(field_of(fields, "items[].sku"), "string")),
                [(json!("A1"), 2), (json!("B2"), 1)]
            );
            assert!(matches(
                &to_json(type_of(field_of(fields, "items[].qty"), "int")),
                &json!({ "smallest": int(1), "largest": int(3) })
            ));
            assert_eq!(
                to_json(&type_of(field_of(fields, "tags"), "array").lengths),
                json!({ "smallest": 1, "largest": 2, "average": 1.5 })
            );
            assert_eq!(values_of(type_of(field_of(fields, "tags[]"), "string")), [(json!("a"), 2), (json!("b"), 1)]);
        }

        #[test]
        fn nests_the_fields_of_address_in_it_and_those_of_the_items_in_the_elements_of_items_with_their_paths() {
            let summary = summary(&schema_documents("worked-example"));
            let fields = &summary.fields;
            let address = field_of(fields, "address");
            let names: Vec<(&str, &str)> =
                address.fields.iter().flatten().map(|field| (field.name.as_str(), field.path.as_str())).collect();
            assert_eq!(names, [("city", "address.city"), ("zip", "address.zip")]);
            let elements = type_of(field_of(fields, "items"), "array").elements.as_deref().unwrap();
            assert_eq!(
                (elements.name.as_str(), elements.path.as_str(), elements.label.as_str()),
                ("[]", "items", "items[]")
            );
            let nested: Vec<(&str, &str, &str)> = elements
                .fields
                .iter()
                .flatten()
                .map(|field| (field.name.as_str(), field.path.as_str(), field.label.as_str()))
                .collect();
            assert_eq!(nested, [("sku", "items.sku", "items[].sku"), ("qty", "items.qty", "items[].qty")]);
            assert_eq!(type_of(field_of(fields, "tags"), "array").elements.as_ref().unwrap().path, "tags");
        }

        #[test]
        fn puts_double_before_int_and_null_in_total_7_0_counting_as_a_double() {
            let summary = summary(&schema_documents("worked-example"));
            let total = field_of(&summary.fields, "total");
            let types: Vec<Json> = total.types.iter().map(|type_| to_json(&type_.type_)).collect();
            assert_eq!(types, [json!("double"), json!("int"), json!("null")]);
            assert!(values_of(type_of(total, "double")).contains(&(json!({ "$numberDouble": "7.0" }), 1)));
        }

        #[test]
        fn gives_the_values_1_to_10_their_list_and_no_ranges_and_the_values_1_to_11_ranges_and_no_list() {
            let ten: Vec<Json> = (1..=10).map(|index| json!({ "n": int(index) })).collect();
            let ten = summary(&ten);
            let ten_type = type_of(field_of(&ten.fields, "n"), "int");
            assert_eq!(ten_type.values.as_ref().map(Vec::len), Some(10));
            assert!(ten_type.ranges.is_none());
            let eleven: Vec<Json> = (1..=11).map(|index| json!({ "n": int(index) })).collect();
            let eleven = summary(&eleven);
            let eleven_type = type_of(field_of(&eleven.fields, "n"), "int");
            assert!(eleven_type.values.is_none());
            let ranges = eleven_type.ranges.as_ref().unwrap();
            assert_eq!(ranges.iter().map(|range| range.count).sum::<u64>(), 11);
            assert_eq!(ranges[0].from, int(1));
        }

        #[test]
        fn counts_1_000_distinct_strings_of_1_500_and_marks_the_type_as_having_more_its_10_most_frequent_among_them() {
            let mut documents: Vec<Json> = (0..1500).map(|index| json!({ "s": format!("v{index}") })).collect();
            for extra in ["v1200", "v1200", "v7", "v7", "v3"] {
                documents.push(json!({ "s": extra }));
            }
            let summary = summary(&documents);
            let type_ = type_of(field_of(&summary.fields, "s"), "string");
            assert!(matches(&to_json(type_), &json!({ "count": 1505, "distinct": 1000, "more": true })));
            assert_eq!(type_.values.as_ref().map(Vec::len), Some(10));
            assert_eq!(values_of(type_)[..3], [(json!("v7"), 3), (json!("v3"), 2), (json!("v0"), 1)]);
            assert!(!values_of(type_).iter().any(|(value, _)| *value == json!("v1200")));
        }

        #[test]
        fn analyzes_500_names_of_a_document_with_600_and_marks_that_there_are_more_and_the_same_in_an_object_value() {
            let wide: JsonObject = (0..600).map(|index| (format!("f{index}"), int(index))).collect();
            let top = summary(&[Json::Object(wide.clone())]);
            assert_eq!(top.fields.len(), 500);
            assert_eq!(top.more_fields, Some(true));
            let nested = summary(&[json!({ "inner": wide, "other": int(1) })]);
            assert_eq!(nested.more_fields, None);
            let inner = field_of(&nested.fields, "inner");
            assert_eq!(inner.fields.as_ref().map(Vec::len), Some(500));
            assert_eq!(inner.more_fields, Some(true));
            let names: Vec<&str> = nested.fields.iter().map(|field| field.name.as_str()).collect();
            assert_eq!(names, ["inner", "other"]);
        }

        #[test]
        fn gives_a_field_that_is_empty_in_every_document_the_lengths_0_to_0_and_no_elements() {
            let summary = summary(&[json!({ "a": [] }), json!({ "a": [] })]);
            let type_ = type_of(field_of(&summary.fields, "a"), "array");
            assert_eq!(to_json(&type_.lengths), json!({ "smallest": 0, "largest": 0, "average": 0 }));
            assert!(type_.elements.is_none());
        }

        #[test]
        fn counts_a_nan_in_its_double_type_and_leaves_it_out_of_the_smallest_and_the_largest() {
            let documents =
                [json!({ "d": double(1.5) }), json!({ "d": { "$numberDouble": "NaN" } }), json!({ "d": double(3.25) })];
            let summary = summary(&documents);
            let type_ = type_of(field_of(&summary.fields, "d"), "double");
            assert!(matches(&to_json(type_), &json!({ "count": 3, "smallest": double(1.5), "largest": double(3.25) })));
        }

        #[test]
        fn gives_3_distinct_strings_with_their_counts_and_lengths_when_asked_with_details_and_none_without() {
            let documents =
                [json!({ "s": "ab" }), json!({ "s": "abcd" }), json!({ "s": "ab" }), json!({ "s": "abcdef" })];
            let detailed = schema_summary(&documents, AnalyzeOptions { details: Some(true) });
            let with_details = type_of(field_of(&detailed.fields, "s"), "string");
            let details = with_details.details.as_ref().unwrap();
            assert_eq!(
                to_json(&details.values),
                json!([
                    { "value": "ab", "count": 2 },
                    { "value": "abcd", "count": 1 },
                    { "value": "abcdef", "count": 1 },
                ])
            );
            assert_eq!(to_json(&details.characters), json!({ "smallest": 2, "largest": 6, "average": 3.5 }));
            let without = summary(&documents);
            assert!(type_of(field_of(&without.fields, "s"), "string").details.is_none());
        }

        #[test]
        fn gives_each_type_of_every_bson_type_of_a_recorded_sample_its_name_an_int32_and_a_double_apart() {
            let summary = summary(&schema_documents("every-type"));
            let field = field_of(&summary.fields, "v");
            let types = to_json(&field.types.iter().map(|type_| type_.type_).collect::<Vec<_>>());
            assert_eq!(
                types,
                json!([
                    "binData",
                    "string",
                    "int",
                    "double",
                    "long",
                    "decimal",
                    "bool",
                    "date",
                    "objectId",
                    "null",
                    "object",
                    "array",
                    "regex",
                    "timestamp",
                    "javascript",
                    "minKey",
                    "maxKey",
                ])
            );
            assert_eq!(type_of(field, "long").smallest, Some(json!({ "$numberLong": "9007199254740993" })));
            assert_eq!(to_json(type_of(field, "binData")), json!({ "type": "binData", "count": 2 }));
        }

        #[test]
        fn skips_a_value_that_is_not_a_document_and_does_not_count_it() {
            let summary = summary(&[
                json!({ "a": int(1) }),
                json!("text"),
                Json::Null,
                json!([int(1)]),
                json!({ "$numberInt": "3" }),
            ]);
            assert_eq!(summary.analyzed, 1);
            let rows: Vec<String> = summary.fields.iter().map(row).collect();
            assert_eq!(rows, ["a | 1 of 1 | int 1"]);
        }

        #[test]
        fn gives_the_same_summary_in_batches_of_the_worker_as_in_one_call() {
            let documents: Vec<Json> = (0..1234)
                .map(|index| {
                    let mut document = json!({
                        "n": int(index % 37),
                        "s": if index % 3 == 0 { "x".to_owned() } else { format!("y{}", index % 5) },
                    });
                    if index % 2 == 0 {
                        document["o"] = json!({ "k": int(index) });
                    }
                    document
                })
                .collect();
            let mut analysis = start_analysis(AnalyzeOptions::default());
            for batch in documents.chunks(ANALYSIS_BATCH) {
                analysis.add(batch);
            }
            assert_eq!(to_json(&analysis.summary()), to_json(&summary(&documents)));
            assert_eq!(ANALYSIS_BATCH, 500);
        }
    }
}
