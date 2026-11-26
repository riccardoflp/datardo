//! Ported from `src/features/relation/read.ts`
//! Feature: relation.read
//!
//! Samples every collection of a database, looks up the values that could be references, and gives the references of
//! the database. The read is made of phases, each one request and its parser, which the main process (or a worker)
//! runs in this order and with these bounds:
//!
//! 1. `{ phase: 'collections', connection, database }` — `listCollections`; `system.` collections left out, the others
//!    sorted by name. A failure fails the whole read with the server's message.
//! 2. Per collection that is not a view, 6 collections at a time ([`COLLECTIONS_AT_ONCE`]): `{ phase: 'count' }`
//!    and `{ phase: 'indexes' }` together (a failure of either leaves the collection without a number of documents,
//!    or without unique fields), then `{ phase: 'sample', documents, size }`: `$sample` when the estimated count is
//!    above the size, `find({}).limit(size)` otherwise. A sample that fails leaves the collection unreadable
//!    (`CollectionReading.sample.unreadable`). Each collection gives `model/graph › sampledCollection`; the progress is
//!    `text.progress.sampling(n)` first, then `text.progress.sampled(done, n)` after each collection.
//! 3. `model/graph › lookupsOf(candidatesOf(collections))`; `text.progress.checking(candidates, lookups)`; per lookup,
//!    6 at a time, `{ phase: 'lookup', collection, field, values }`, 1,000 values per query. A lookup that fails finds
//!    nothing there.
//! 4. `model/graph › referenceGraph(…)`: the result, kept per connection and database by `kept/references`.
//!
//! Every request has a time limit of 20 seconds (R9.2). The documents keep their BSON types.

use super::model::graph::ListedCollection;
use super::types::FoundValues;
use crate::query::mongosh::ejson::is_json_object;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_entries, js_keys, js_number_text, string_to_number, utf16_cmp};
use datardo_shared::json::{Json, JsonObject, js_number, to_json};
use serde_json::json;

/// How long each request may take on the server, in milliseconds (R9.2).
pub const READ_TIME_LIMIT_MS: u64 = 20_000;
/// The collections sampled at the same time, and the lookups sent at the same time.
pub const COLLECTIONS_AT_ONCE: usize = 6;
/// The values of one lookup query.
pub const VALUES_PER_LOOKUP: usize = 1000;
/// The sample's size in the background.
pub const BACKGROUND_SAMPLE: u64 = 100;
/// The sizes of **Sample** in the diagram.
pub const DIAGRAM_SAMPLES: [u64; 3] = [100, 500, 2000];
/// The largest sample the tool `describe_relations` takes.
pub const LARGEST_SAMPLE: u64 = 2000;
/// The collections and indexes read at most (R9.2; Datardo's choice).
pub const MOST_ENTRIES: u64 = 10_000;

/// The phases of the read.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[allow(missing_docs)]
pub enum ReadPhase {
    Collections,
    Count,
    Indexes,
    Sample,
    Lookup,
}

fn phase_of(args: &JsonObject) -> ReadPhase {
    match args.get("phase").and_then(Json::as_str) {
        Some("count") => ReadPhase::Count,
        Some("indexes") => ReadPhase::Indexes,
        Some("sample") => ReadPhase::Sample,
        Some("lookup") => ReadPhase::Lookup,
        _ => ReadPhase::Collections,
    }
}

fn text<'a>(args: &'a JsonObject, name: &str) -> &'a str {
    args.get(name).and_then(Json::as_str).unwrap_or("")
}

/// A request of the read: its method, arguments and limit, on the database of the arguments, with the time limit.
fn on(
    args: &JsonObject,
    collection: Option<&str>,
    method: &str,
    arguments: Vec<Json>,
    limit: Option<u64>,
) -> MongoRequest {
    MongoRequest {
        database: text(args, "database").to_owned(),
        collection: collection.map(str::to_owned),
        method: method.to_owned(),
        arguments,
        limit,
        time_limit_ms: Some(READ_TIME_LIMIT_MS),
        session: None,
    }
}

/// A number of the arguments, when it is one.
fn number(args: &JsonObject, name: &str) -> Option<f64> {
    args.get(name).and_then(Json::as_f64)
}

/// A size as a limit of documents.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn as_limit(size: f64) -> u64 {
    size.max(0.0) as u64
}

fn sample_request(args: &JsonObject) -> MongoRequest {
    #[allow(clippy::cast_precision_loss)]
    let size = number(args, "size").unwrap_or(BACKGROUND_SAMPLE as f64);
    let collection = Some(text(args, "collection"));
    match number(args, "documents") {
        Some(documents) if documents > size => on(
            args,
            collection,
            "aggregate",
            vec![json!([{ "$sample": { "size": { "$numberInt": js_number_text(size) } } }])],
            Some(as_limit(size)),
        ),
        _ => on(args, collection, "find", vec![json!({})], Some(as_limit(size))),
    }
}

fn lookup_requests(args: &JsonObject) -> Vec<MongoRequest> {
    let field = text(args, "field");
    let values: &[Json] = match args.get("values") {
        Some(Json::Array(values)) => values,
        _ => &[],
    };
    values
        .chunks(VALUES_PER_LOOKUP)
        .map(|chunk| {
            let mut filter = JsonObject::new();
            filter.insert(field.to_owned(), json!({ "$in": chunk }));
            let mut projection = JsonObject::new();
            projection.insert(field.to_owned(), json!({ "$numberInt": "1" }));
            on(
                args,
                Some(text(args, "collection")),
                "find",
                vec![Json::Object(filter), json!({ "projection": projection })],
                Some(chunk.len() as u64),
            )
        })
        .collect()
}

/// The requests of one phase.
#[must_use]
pub fn phase_requests(args: &JsonObject) -> Vec<MongoRequest> {
    let collection = Some(text(args, "collection"));
    match phase_of(args) {
        ReadPhase::Collections => vec![on(
            args,
            None,
            "listCollections",
            vec![json!({}), json!({ "nameOnly": false, "authorizedCollections": true })],
            Some(MOST_ENTRIES),
        )],
        ReadPhase::Count => vec![on(args, collection, "estimatedDocumentCount", Vec::new(), None)],
        ReadPhase::Indexes => vec![on(args, collection, "listIndexes", Vec::new(), Some(MOST_ENTRIES))],
        ReadPhase::Sample => vec![sample_request(args)],
        ReadPhase::Lookup => lookup_requests(args),
    }
}

fn fields_of(args: &Json) -> JsonObject {
    match args {
        Json::Object(fields) => fields.clone(),
        _ => JsonObject::new(),
    }
}

/// Feature: relation.read — the request of the phase `args.phase` (`collections` unless said).
///
/// # Errors
///
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = fields_of(args);
    let connection = ConnectionId::from(text(&fields, "connection"));
    let requests = phase_requests(&fields)
        .into_iter()
        .map(|each| ConnectionRequest { connection: connection.clone(), request: EngineRequest::Mongodb(each) })
        .collect();
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

fn documents_of(reply: Option<&Json>) -> &[Json] {
    match reply {
        Some(Json::Array(documents)) => documents,
        _ => &[],
    }
}

/// The collections and views of a `listCollections` reply: no `system.` collection, sorted by name.
#[must_use]
pub fn parse_collections(reply: Option<&Json>) -> Vec<ListedCollection> {
    let mut listed: Vec<ListedCollection> = documents_of(reply)
        .iter()
        .filter_map(|entry| {
            let entry = entry.as_object()?;
            let name = entry.get("name")?.as_str()?;
            if name.starts_with("system.") {
                return None;
            }
            let view_on = entry
                .get("options")
                .filter(|options| is_json_object(Some(options)))
                .and_then(|options| options.get("viewOn"))
                .and_then(Json::as_str);
            let view = entry.get("type").and_then(Json::as_str) == Some("view");
            Some(ListedCollection {
                name: name.to_owned(),
                view,
                view_on: if view { view_on.map(str::to_owned) } else { None },
            })
        })
        .collect();
    listed.sort_by(|left, right| utf16_cmp(&left.name, &right.name));
    listed
}

/// The estimated number of documents, from a reply of a number in Extended JSON; `None` for anything else.
#[must_use]
pub fn parse_count(reply: Option<&Json>) -> Option<f64> {
    match reply {
        Some(Json::Number(count)) => count.as_f64(),
        Some(Json::Object(object)) => {
            let count = match js_entries(object).first() {
                Some((_, Json::String(inner))) => string_to_number(inner),
                _ => f64::NAN,
            };
            count.is_finite().then_some(count)
        }
        _ => None,
    }
}

/// The fields of the unique indexes of one field, neither partial nor `_id`.
#[must_use]
pub fn parse_unique(reply: Option<&Json>) -> Vec<String> {
    documents_of(reply)
        .iter()
        .filter_map(Json::as_object)
        .filter(|index| {
            index.get("unique") == Some(&Json::Bool(true))
                && !index.contains_key("partialFilterExpression")
                && index.get("name").and_then(Json::as_str) != Some("_id_")
        })
        .filter_map(|index| {
            let keys = match index.get("key") {
                Some(Json::Object(key)) => js_keys(key),
                _ => Vec::new(),
            };
            match keys.as_slice() {
                [only] if only.as_str() != "_id" => Some((*only).clone()),
                _ => None,
            }
        })
        .collect()
}

/// The value at a dotted path of a document of a lookup.
fn value_at<'a>(document: &'a Json, path: &str) -> Option<&'a Json> {
    let mut current = Some(document);
    for part in path.split('.') {
        current = match current {
            Some(Json::Object(object)) => object.get(part),
            _ => None,
        };
    }
    current
}

/// What a lookup found: the values of the field in the documents of every reply.
#[must_use]
pub fn parse_lookup(replies: &[Json], args: &JsonObject) -> FoundValues {
    let field = text(args, "field");
    let values = replies
        .iter()
        .flat_map(|reply| documents_of(Some(reply)))
        .filter_map(|document| value_at(document, field).cloned())
        .collect();
    FoundValues { collection: text(args, "collection").to_owned(), field: field.to_owned(), values }
}

/// Feature: relation.read — what the replies of the phase `args.phase` say.
///
/// # Errors
///
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let fields = fields_of(args);
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    let first = replies.first();
    Ok(match phase_of(&fields) {
        ReadPhase::Collections => to_json(&parse_collections(first)),
        ReadPhase::Count => parse_count(first).map_or(Json::Null, js_number),
        ReadPhase::Indexes => to_json(&parse_unique(first)),
        ReadPhase::Sample => Json::Array(documents_of(first).to_vec()),
        ReadPhase::Lookup => to_json(&parse_lookup(&replies, &fields)),
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "relation.read", request, parse, after: None };

#[cfg(test)]
mod tests {
    mod relation_read {
        use super::super::*;
        use crate::relation::detect::relation_text;
        use crate::relation::model::graph::{
            CollectionReading, CollectionSample, GraphDatabase, candidates_of, lookups_of, reference_graph,
            sampled_collection,
        };
        use crate::relation::testing::{context_on, oid, recorded};
        use datardo_shared::json::to_json;

        fn place(more: Json) -> JsonObject {
            let mut args = JsonObject::new();
            args.insert("connection".to_owned(), json!("c-local"));
            args.insert("database".to_owned(), json!("shop"));
            if let Json::Object(more) = more {
                args.extend(more);
            }
            args
        }

        fn mongo(replies: &Json) -> Vec<Reply> {
            replies.as_array().map(|list| list.iter().cloned().map(Reply::Mongo).collect()).unwrap_or_default()
        }

        /// Whether every field of `part` is in `whole` with the same value (`toMatchObject`).
        fn matches(whole: &Json, part: &Json) -> bool {
            match (whole, part) {
                (Json::Object(whole), Json::Object(part)) => {
                    part.iter().all(|(key, value)| whole.get(key).is_some_and(|inner| matches(inner, value)))
                }
                _ => whole == part,
            }
        }

        #[test]
        fn lists_the_collections_of_shop_first_with_listcollections() {
            let read =
                request(&context_on("relation.read", None), &Json::Object(place(json!({ "phase": "collections" }))))
                    .unwrap();
            let ReadStart::Request(read) = read else { panic!("expected a request") };
            assert_eq!(
                to_json(&read),
                json!({
                    "kind": "engine",
                    "requests": [{
                        "connection": "c-local",
                        "request": {
                            "engine": "mongodb",
                            "database": "shop",
                            "method": "listCollections",
                            "arguments": [{}, { "nameOnly": false, "authorizedCollections": true }],
                            "limit": 10_000,
                            "timeLimitMs": READ_TIME_LIMIT_MS
                        }
                    }]
                })
            );
        }

        #[test]
        fn leaves_the_system_collections_out_sorts_the_others_and_keeps_what_a_view_reads() {
            let listed = parse(
                &[Reply::Mongo(json!([
                    { "name": "orders", "type": "collection", "options": {} },
                    { "name": "system.views", "type": "collection", "options": {} },
                    { "name": "recent", "type": "view", "options": { "viewOn": "orders", "pipeline": [] } },
                    { "name": "customers", "type": "collection", "options": {} }
                ]))],
                &json!({ "phase": "collections" }),
            )
            .unwrap();
            assert_eq!(
                listed,
                json!([
                    { "name": "customers", "view": false },
                    { "name": "orders", "view": false },
                    { "name": "recent", "view": true, "viewOn": "orders" }
                ])
            );
        }

        #[test]
        fn samples_a_collection_of_5_000_documents_with_sample_and_one_of_80_with_find_and_a_limit() {
            let large = to_json(
                &phase_requests(&place(
                    json!({ "phase": "sample", "collection": "orders", "documents": 5000, "size": 100 }),
                ))[0],
            );
            assert!(matches(
                &large,
                &json!({
                    "collection": "orders",
                    "method": "aggregate",
                    "arguments": [[{ "$sample": { "size": { "$numberInt": "100" } } }]],
                    "timeLimitMs": 20_000
                })
            ));
            let small = to_json(
                &phase_requests(&place(
                    json!({ "phase": "sample", "collection": "orders", "documents": 80, "size": 100 }),
                ))[0],
            );
            assert!(matches(
                &small,
                &json!({ "method": "find", "arguments": [{}], "limit": 100, "timeLimitMs": 20_000 })
            ));
        }

        #[test]
        fn samples_with_find_when_the_count_failed() {
            let sample =
                to_json(&phase_requests(&place(json!({ "phase": "sample", "collection": "orders", "size": 500 })))[0]);
            assert!(matches(&sample, &json!({ "method": "find", "limit": 500 })));
        }

        #[test]
        fn counts_and_lists_the_indexes_of_a_collection_with_a_time_limit() {
            let count = to_json(&phase_requests(&place(json!({ "phase": "count", "collection": "orders" })))[0]);
            assert!(matches(&count, &json!({ "method": "estimatedDocumentCount", "timeLimitMs": 20_000 })));
            let indexes = to_json(&phase_requests(&place(json!({ "phase": "indexes", "collection": "orders" })))[0]);
            assert!(matches(&indexes, &json!({ "method": "listIndexes" })));
            assert_eq!(parse_count(Some(&json!({ "$numberInt": "5000" }))), Some(5000.0));
            assert_eq!(parse_count(Some(&json!({ "$numberLong": "12" }))), Some(12.0));
            assert_eq!(parse_count(Some(&json!("nope"))), None);
        }

        #[test]
        fn samples_6_collections_at_a_time() {
            assert_eq!(COLLECTIONS_AT_ONCE, 6);
        }

        #[test]
        fn sends_1_000_values_per_lookup_query() {
            let values: Vec<Json> = (0..2500).map(|at| json!(format!("v{at}"))).collect();
            let requests = phase_requests(&place(
                json!({ "phase": "lookup", "collection": "users", "field": "email", "values": values }),
            ));
            let limits: Vec<Option<u64>> = requests.iter().map(|each| each.limit).collect();
            assert_eq!(limits, [Some(1000), Some(1000), Some(500)]);
        }

        #[test]
        fn gives_what_a_lookup_found_from_the_documents_of_every_reply() {
            let found = parse(
                &[Reply::Mongo(json!([{ "_id": oid("1") }])), Reply::Mongo(json!([{ "_id": oid("2") }]))],
                &json!({ "phase": "lookup", "collection": "customers", "field": "_id" }),
            )
            .unwrap();
            assert_eq!(found, json!({ "collection": "customers", "field": "_id", "values": [oid("1"), oid("2")] }));
        }

        #[test]
        fn finds_the_references_of_a_database_from_the_replies_of_mongodb_8_2() {
            let replies = |name: &str| mongo(&recorded(name));
            let listed: Vec<ListedCollection> =
                serde_json::from_value(parse(&replies("collections"), &json!({ "phase": "collections" })).unwrap())
                    .unwrap();
            let names: Vec<&str> = listed.iter().map(|each| each.name.as_str()).collect();
            assert_eq!(names, ["customers", "orders", "products", "recent"]);
            assert_eq!(parse(&replies("count"), &json!({ "phase": "count" })).unwrap(), json!(4));
            let unique: Vec<String> =
                serde_json::from_value(parse(&replies("indexes"), &json!({ "phase": "indexes" })).unwrap()).unwrap();
            assert_eq!(unique, ["email"]);
            let collections: Vec<_> = listed
                .iter()
                .map(|each| {
                    if each.view {
                        return sampled_collection(each, None);
                    }
                    let documents: Vec<Json> = serde_json::from_value(
                        parse(&replies(&format!("sample-{}", each.name)), &json!({ "phase": "sample" })).unwrap(),
                    )
                    .unwrap();
                    let reading = CollectionReading {
                        documents: None,
                        unique: if each.name == "customers" { unique.clone() } else { Vec::new() },
                        sample: CollectionSample::Documents { documents },
                    };
                    sampled_collection(each, Some(&reading))
                })
                .collect();
            let found: Vec<FoundValues> = lookups_of(&candidates_of(&collections))
                .iter()
                .map(|lookup| {
                    serde_json::from_value(
                        parse(
                            &replies(&format!("lookup-{}-{}", lookup.collection, lookup.field)),
                            &json!({ "phase": "lookup", "collection": lookup.collection, "field": lookup.field }),
                        )
                        .unwrap(),
                    )
                    .unwrap()
                })
                .collect();
            let graph = reference_graph(GraphDatabase { name: "relation-record", sample: 100 }, collections, &found);
            let texts: Vec<String> = graph.relations.iter().map(relation_text).collect();
            assert_eq!(
                texts,
                [
                    "orders.customerEmail → customers.email · many-to-one · 3 of 3 sampled values found",
                    "orders.customerId → customers._id · many-to-one · 3 of 3 sampled values found",
                    "orders.items[].productId → products._id · many-to-many (an array of references) · 4 of 4 sampled values found",
                    "recent is a view of orders",
                ]
            );
        }
    }
}
