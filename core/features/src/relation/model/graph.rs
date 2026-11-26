//! Ported from `src/features/relation/model/graph.ts`
//! The pure work of `relation.read` between its requests: a collection as sampled, the lookups the candidates need
//! (one per target field, the values of every candidate pointing there once each), and the references of the database
//! from all of it. A worker runs these on the replies the main process gathers.

use super::values::reference_key;
use crate::relation::candidates::{CandidateSample, candidates};
use crate::relation::detect::{SampledDatabase, relations};
use crate::relation::fields::fields;
use crate::relation::types::{Candidate, FoundValues, ReferenceGraph, SampledCollection};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A collection or a view of the database, as `listCollections` gave it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedCollection {
    /// Its name.
    pub name: String,
    /// Whether it is a view.
    pub view: bool,
    /// For a view, the collection it reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_on: Option<String>,
}

/// The sample of a collection, or why it could not be read.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CollectionSample {
    /// The documents sampled.
    Documents {
        /// The documents.
        documents: Vec<Json>,
    },
    /// The server's message.
    Unreadable {
        /// The message.
        unreadable: String,
    },
}

/// What was read of one collection: its count and unique fields, and its sample or why it could not be read.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CollectionReading {
    /// The estimated number of documents, when the count did not fail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documents: Option<u64>,
    /// The unique fields of one field.
    pub unique: Vec<String>,
    /// The sample.
    pub sample: CollectionSample,
}

/// A collection as sampled; a view is not sampled and keeps the collection it reads.
#[must_use]
pub fn sampled_collection(listed: &ListedCollection, reading: Option<&CollectionReading>) -> SampledCollection {
    let base = SampledCollection {
        name: listed.name.clone(),
        view_on: listed.view_on.clone(),
        view: listed.view,
        documents: None,
        sampled: 0,
        fields: Vec::new(),
        unique: Vec::new(),
        unreadable: None,
    };
    let Some(reading) = reading.filter(|_| !listed.view) else {
        return base;
    };
    let counted = SampledCollection { documents: reading.documents, unique: reading.unique.clone(), ..base };
    match &reading.sample {
        CollectionSample::Unreadable { unreadable } => {
            SampledCollection { unreadable: Some(unreadable.clone()), ..counted }
        }
        CollectionSample::Documents { documents } => {
            SampledCollection { sampled: documents.len() as u64, fields: fields(documents), ..counted }
        }
    }
}

/// The candidates of the collections that were sampled: views and unreadable collections take no part.
#[must_use]
pub fn candidates_of(collections: &[SampledCollection]) -> Vec<Candidate> {
    let samples: Vec<CandidateSample<'_>> = collections
        .iter()
        .filter(|collection| !collection.view && collection.unreadable.is_none())
        .map(CandidateSample::from)
        .collect();
    candidates(&samples)
}

/// One lookup: the values to find in a field of a collection.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Lookup {
    /// The collection.
    pub collection: String,
    /// The field.
    pub field: String,
    /// The values to find.
    pub values: Vec<Json>,
}

/// The lookups of the candidates, one per target field, without duplicates (numbers of any type are one value).
#[must_use]
pub fn lookups_of(list: &[Candidate]) -> Vec<Lookup> {
    let mut lookups: Vec<(Lookup, HashSet<String>)> = Vec::new();
    for candidate in list {
        for target in &candidate.targets {
            let at = match lookups
                .iter()
                .position(|(lookup, _)| lookup.collection == target.collection && lookup.field == target.field)
            {
                Some(at) => at,
                None => {
                    let lookup = Lookup {
                        collection: target.collection.clone(),
                        field: target.field.clone(),
                        values: Vec::new(),
                    };
                    lookups.push((lookup, HashSet::new()));
                    lookups.len() - 1
                }
            };
            if let Some((lookup, keys)) = lookups.get_mut(at) {
                for value in &candidate.values {
                    if keys.insert(reference_key(value)) {
                        lookup.values.push(value.clone());
                    }
                }
            }
        }
    }
    lookups.into_iter().map(|(lookup, _)| lookup).collect()
}

/// The database a graph is read of: its name and the documents sampled per collection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GraphDatabase<'a> {
    /// Its name.
    pub name: &'a str,
    /// The documents sampled per collection.
    pub sample: u64,
}

/// The references of a database, from its collections as sampled and what each lookup found.
#[must_use]
pub fn reference_graph(
    database: GraphDatabase<'_>,
    collections: Vec<SampledCollection>,
    found: &[FoundValues],
) -> ReferenceGraph {
    let relations = relations(
        SampledDatabase { database: database.name, collections: &collections },
        &candidates_of(&collections),
        found,
    );
    ReferenceGraph { database: database.name.to_owned(), sample: database.sample, collections, relations }
}

#[cfg(test)]
mod tests {
    /// The tests of `test/unit/relation/read.test.ts` on the work between the requests, with the requests of
    /// `read.ts` they check; what they check of `describe_relations` is ported with `model/describe.ts`.
    mod relation_read {
        use super::super::*;
        use crate::relation::model::drawing::{DrawingOptions, drawing};
        use crate::relation::testing::{diagram_fixture, oid, sampled};
        use datardo_shared::json::to_json;
        use serde_json::json;
        use std::collections::BTreeMap;

        fn ids(prefix: &str, count: usize) -> Vec<Json> {
            (0..count).map(|at| oid(&format!("{prefix}{at:0>4}"))).collect()
        }

        fn documents_of(name: &str, values: &[Json]) -> Vec<Json> {
            values
                .iter()
                .map(|value| Json::Object(std::iter::once((name.to_owned(), value.clone())).collect()))
                .collect()
        }

        #[test]
        fn looks_up_the_35_distinct_values_of_two_fields_pointing_to_customers_id_in_one_find() {
            let first = ids("a", 20);
            let second: Vec<Json> = first.iter().take(5).cloned().chain(ids("b", 15)).collect();
            let customers = sampled("customers", &documents_of("_id", &ids("a", 3)), &[]);
            let orders_documents: Vec<Json> = first
                .iter()
                .enumerate()
                .map(|(at, customer)| {
                    json!({ "_id": oid(&format!("c{at}")), "customerId": customer, "buyerId": second.get(at) })
                })
                .collect();
            let orders = sampled("orders", &orders_documents, &[]);
            let lookups: Vec<Lookup> = lookups_of(&candidates_of(&[customers, orders]))
                .into_iter()
                .filter(|each| each.collection == "customers")
                .collect();
            assert_eq!(lookups.len(), 1);
            assert_eq!(lookups[0].values.len(), 35);
            let mut args = match to_json(&lookups[0]) {
                Json::Object(args) => args,
                _ => panic!("a lookup is an object"),
            };
            args.insert("connection".to_owned(), json!("c-local"));
            args.insert("database".to_owned(), json!("shop"));
            args.insert("phase".to_owned(), json!("lookup"));
            let requests = crate::relation::read::phase_requests(&args);
            assert_eq!(requests.len(), 1);
            let request = to_json(&requests[0]);
            assert_eq!(request["collection"], json!("customers"));
            assert_eq!(request["method"], json!("find"));
            assert_eq!(
                request["arguments"],
                json!([{ "_id": { "$in": lookups[0].values } }, { "projection": { "_id": { "$numberInt": "1" } } }])
            );
            assert_eq!(request["limit"], json!(35));
        }

        #[test]
        fn shows_a_collection_that_cannot_be_read_as_empty_or_not_readable_and_the_others_still_get_their_references() {
            let listed = |name: &str| ListedCollection { name: name.to_owned(), view: false, view_on: None };
            let reading = |documents: Option<u64>, sample: CollectionSample| CollectionReading {
                documents,
                unique: Vec::new(),
                sample,
            };
            let customers = sampled_collection(
                &listed("customers"),
                Some(&reading(None, CollectionSample::Documents { documents: documents_of("_id", &ids("a", 3)) })),
            );
            let secrets = sampled_collection(
                &listed("secrets"),
                Some(&reading(
                    None,
                    CollectionSample::Unreadable { unreadable: "not authorized on shop to execute command".to_owned() },
                )),
            );
            let orders_documents: Vec<Json> = ids("a", 3)
                .into_iter()
                .enumerate()
                .map(|(at, customer)| json!({ "_id": oid(&format!("c{at}")), "customerId": customer }))
                .collect();
            let orders = sampled_collection(
                &listed("orders"),
                Some(&reading(Some(3), CollectionSample::Documents { documents: orders_documents })),
            );
            let graph = reference_graph(
                GraphDatabase { name: "shop", sample: 100 },
                vec![customers, orders, secrets],
                &[FoundValues { collection: "customers".to_owned(), field: "_id".to_owned(), values: ids("a", 3) }],
            );
            let found: Vec<String> =
                graph.relations.iter().map(|each| format!("{}.{}→{}", each.from, each.field, each.to)).collect();
            assert_eq!(found, ["orders.customerId→customers"]);
            let drawn = drawing(&graph, DrawingOptions { keys_only: false, moved: &[], selection: None });
            let secrets_box = drawn.boxes.iter().find(|each| each.placed.name == "secrets");
            assert_eq!(secrets_box.and_then(|each| each.last.as_deref()), Some("empty, or not readable"));
        }

        #[test]
        fn reads_a_database_as_the_typescript_does() {
            let read = &diagram_fixture()["read"];
            let listed: Vec<ListedCollection> = serde_json::from_value(read["listed"].clone()).unwrap();
            let readings: BTreeMap<String, CollectionReading> =
                serde_json::from_value(read["readings"].clone()).unwrap();
            let collections: Vec<SampledCollection> =
                listed.iter().map(|each| sampled_collection(each, readings.get(&each.name))).collect();
            assert_eq!(to_json(&collections), read["collections"]);
            let candidates = candidates_of(&collections);
            assert_eq!(to_json(&candidates), read["candidates"]);
            assert_eq!(to_json(&lookups_of(&candidates)), read["lookups"]);
            let found: Vec<FoundValues> = serde_json::from_value(read["found"].clone()).unwrap();
            let none = relations(SampledDatabase { database: "shop", collections: &[] }, &candidates, &found);
            assert_eq!(to_json(&none), read["noCollections"]);
            let graph = reference_graph(GraphDatabase { name: "shop", sample: 100 }, collections, &found);
            assert_eq!(to_json(&graph), read["graph"]);
            let texts: Vec<String> = graph.relations.iter().map(crate::relation::detect::relation_text).collect();
            assert_eq!(to_json(&texts), read["texts"]);
        }
    }
}
