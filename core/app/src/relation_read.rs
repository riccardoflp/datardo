//! Ported from `src/main/relation-read.ts`
//!
//! `relation.read` carried out against MongoDB, phase after phase (its module says which): the collections listed, each
//! collection counted, its indexes read and sampled, 6 at a time, then the values that could be references looked up
//! in their targets, 6 lookups at a time, and the references of the database worked out from all of it. The progress
//! is told as the card writes it: *Sampling 12 collections…*, *Sampled 3 of 12 collections…*, *Checking 9 possible
//! references in 4 collections…*. What fails is as the card says: a count or the indexes leave the collection without
//! them, a sample leaves it unreadable, a lookup finds nothing, and only the listing fails the whole read.

use crate::app_reads::message_of;
use crate::search_run::SendRequest;
use datardo_features::relation::model::graph::{
    CollectionReading, CollectionSample, GraphDatabase, ListedCollection, Lookup, candidates_of, lookups_of,
    reference_graph, sampled_collection,
};
use datardo_features::relation::read::{
    COLLECTIONS_AT_ONCE, parse_collections, parse_count, parse_lookup, parse_unique, phase_requests,
};
use datardo_features::relation::text::progress as progress_text;
use datardo_features::relation::types::{FoundValues, ReferenceGraph};
use datardo_runner::Thrown;
use datardo_runner::ports::CancellationToken;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use futures_util::stream::{self, StreamExt};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Who follows the progress of a read: its text, as the card words it.
pub type TellProgress = Arc<dyn Fn(String) + Send + Sync>;

/// What the read needs: the engines, and who follows its progress.
#[derive(Clone)]
pub struct ReferencesPorts {
    /// Sends a request on its connection.
    pub send: SendRequest,
    /// Follows the progress.
    pub progress: TellProgress,
}

/// The database to read and the size of the sample.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ReferencesAsked {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The documents sampled per collection.
    pub size: u64,
}

/// The replies of one phase, its requests sent one after the other.
async fn phase(
    ports: &ReferencesPorts,
    asked: &ReferencesAsked,
    mut args: JsonObject,
    cancel: &CancellationToken,
) -> Result<Vec<Json>, Thrown> {
    args.insert("database".to_owned(), Json::from(asked.database.as_str()));
    let mut replies = Vec::new();
    for request in phase_requests(&args) {
        let sent = ConnectionRequest { connection: asked.connection.clone(), request: EngineRequest::Mongodb(request) };
        replies.push((ports.send)(sent, cancel.clone()).await?);
    }
    Ok(replies)
}

fn phase_args(value: Json) -> JsonObject {
    match value {
        Json::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

fn cancelled(cancel: &CancellationToken) -> Result<(), Thrown> {
    if cancel.is_cancelled() { Err(Thrown::cancelled()) } else { Ok(()) }
}

/// The count as a number of documents, when it is one.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn documents_of(count: Option<f64>) -> Option<u64> {
    count.filter(|count| *count >= 0.0).map(|count| count as u64)
}

/// A collection counted, its indexes read, then sampled.
async fn read_collection(
    ports: &ReferencesPorts,
    asked: &ReferencesAsked,
    name: &str,
    cancel: &CancellationToken,
) -> Result<CollectionReading, Thrown> {
    let (counted, indexed) = tokio::join!(
        phase(ports, asked, phase_args(json!({ "phase": "count", "collection": name })), cancel),
        phase(ports, asked, phase_args(json!({ "phase": "indexes", "collection": name })), cancel),
    );
    cancelled(cancel)?;
    let count = counted.ok().and_then(|replies| parse_count(replies.first()));
    let unique = indexed.map(|replies| parse_unique(replies.first())).unwrap_or_default();
    let mut sample_args = phase_args(json!({ "phase": "sample", "collection": name, "size": asked.size }));
    if let Some(count) = count {
        sample_args.insert("documents".to_owned(), datardo_shared::json::js_number(count));
    }
    let documents = documents_of(count);
    match phase(ports, asked, sample_args, cancel).await {
        Ok(replies) => {
            let sampled = match replies.into_iter().next() {
                Some(Json::Array(documents)) => documents,
                _ => Vec::new(),
            };
            Ok(CollectionReading { documents, unique, sample: CollectionSample::Documents { documents: sampled } })
        }
        Err(error) => {
            cancelled(cancel)?;
            Ok(CollectionReading {
                documents,
                unique,
                sample: CollectionSample::Unreadable { unreadable: message_of(&error) },
            })
        }
    }
}

async fn looked_up(
    ports: &ReferencesPorts,
    asked: &ReferencesAsked,
    lookup: &Lookup,
    cancel: &CancellationToken,
) -> Result<FoundValues, Thrown> {
    let args = phase_args(json!({
        "phase": "lookup", "collection": lookup.collection, "field": lookup.field, "values": lookup.values,
    }));
    match phase(ports, asked, args.clone(), cancel).await {
        Ok(replies) => Ok(parse_lookup(&replies, &args)),
        Err(_) => {
            cancelled(cancel)?;
            // A lookup that fails finds nothing in that target: no reference to it (the card's "What can go wrong").
            Ok(FoundValues { collection: lookup.collection.clone(), field: lookup.field.clone(), values: Vec::new() })
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn count(number: usize) -> f64 {
    number as f64
}

/// How many collections are read, of how many.
#[derive(Clone, Copy)]
struct Counted<'a> {
    done: &'a AtomicUsize,
    total: usize,
}

/// A collection read, and the progress told.
async fn read_counted(
    ports: &ReferencesPorts,
    asked: &ReferencesAsked,
    each: &ListedCollection,
    cancel: &CancellationToken,
    counted: Counted<'_>,
) -> Result<(String, CollectionReading), Thrown> {
    let reading = read_collection(ports, asked, &each.name, cancel).await?;
    let done = counted.done.fetch_add(1, Ordering::SeqCst) + 1;
    (ports.progress)(progress_text::sampled(count(done), count(counted.total)));
    Ok((each.name.clone(), reading))
}

/// Runs the reads at most [`COLLECTIONS_AT_ONCE`] at the same time, the results in their order: the first that fails
/// (a cancel) fails them all.
async fn in_groups<T, F>(reads: Vec<F>) -> Result<Vec<T>, Thrown>
where
    F: Future<Output = Result<T, Thrown>>,
{
    let results: Vec<Result<T, Thrown>> = stream::iter(reads).buffered(COLLECTIONS_AT_ONCE).collect().await;
    results.into_iter().collect()
}

/// Reads the references of a database; fails only when its collections cannot be listed, or when cancelled.
///
/// # Errors
/// The listing's error, or [`Thrown::Cancelled`].
pub async fn read_references(
    ports: &ReferencesPorts,
    asked: &ReferencesAsked,
    cancel: &CancellationToken,
) -> Result<ReferenceGraph, Thrown> {
    let listing = phase(ports, asked, phase_args(json!({ "phase": "collections" })), cancel).await?;
    let listed: Vec<ListedCollection> = parse_collections(listing.first());
    let sampled: Vec<&ListedCollection> = listed.iter().filter(|each| !each.view).collect();
    (ports.progress)(progress_text::sampling(count(sampled.len())));
    let done = AtomicUsize::new(0);
    let total = sampled.len();
    let reads: Vec<_> =
        sampled.iter().map(|each| read_counted(ports, asked, each, cancel, Counted { done: &done, total })).collect();
    let readings = in_groups(reads).await;
    let by_name: HashMap<String, CollectionReading> = readings?.into_iter().collect();
    let collections: Vec<_> = listed.iter().map(|each| sampled_collection(each, by_name.get(&each.name))).collect();
    let candidates = candidates_of(&collections);
    let lookups = lookups_of(&candidates);
    let targets: HashSet<&str> = lookups.iter().map(|each| each.collection.as_str()).collect();
    (ports.progress)(progress_text::checking(count(candidates.len()), count(targets.len())));
    let found = in_groups(lookups.iter().map(|lookup| looked_up(ports, asked, lookup, cancel)).collect()).await?;
    Ok(reference_graph(GraphDatabase { name: &asked.database, sample: asked.size }, collections, &found))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use datardo_shared::engine_request::MongoRequest;
    use std::sync::Mutex;

    fn oid(hex: &str) -> Json {
        json!({ "$oid": format!("{hex:0>24}") })
    }

    /// A database of customers and orders, whose `secrets` cannot be sampled and whose `recent` is a view.
    fn reply(request: &MongoRequest) -> Result<Json, Thrown> {
        let collection = request.collection.as_deref().unwrap_or_default();
        match (request.method.as_str(), collection) {
            ("listCollections", _) => Ok(json!([
                { "name": "orders", "type": "collection", "options": {} },
                { "name": "customers", "type": "collection", "options": {} },
                { "name": "secrets", "type": "collection", "options": {} },
                { "name": "recent", "type": "view", "options": { "viewOn": "orders" } },
                { "name": "system.views", "type": "collection", "options": {} },
            ])),
            ("estimatedDocumentCount", _) => Ok(json!({ "$numberInt": "3" })),
            ("listIndexes", _) => Ok(json!([{ "name": "_id_", "key": { "_id": { "$numberInt": "1" } } }])),
            ("find", "secrets") => Err(Thrown::message("not authorized on shop to execute command")),
            ("find", "customers") if request.arguments.first() == Some(&json!({})) => {
                Ok(json!([{ "_id": oid("a1") }, { "_id": oid("a2") }, { "_id": oid("a3") }]))
            }
            ("find", "customers") => Ok(json!([{ "_id": oid("a1") }, { "_id": oid("a2") }, { "_id": oid("a3") }])),
            ("find", "orders") => Ok(json!([
                { "_id": oid("c1"), "customerId": oid("a1") },
                { "_id": oid("c2"), "customerId": oid("a2") },
                { "_id": oid("c3"), "customerId": oid("a3") },
            ])),
            _ => Ok(json!([])),
        }
    }

    fn ports(told: Arc<Mutex<Vec<String>>>, sent: Arc<Mutex<Vec<String>>>) -> ReferencesPorts {
        ReferencesPorts {
            send: Arc::new(move |request, _cancel| {
                let EngineRequest::Mongodb(request) = request.request else { unreachable!() };
                sent.lock().unwrap().push(format!(
                    "{} {}",
                    request.method,
                    request.collection.clone().unwrap_or_default()
                ));
                let answered = reply(&request);
                Box::pin(async move { answered })
            }),
            progress: Arc::new(move |text| told.lock().unwrap().push(text)),
        }
    }

    fn shop() -> ReferencesAsked {
        ReferencesAsked { connection: ConnectionId::from("c-local"), database: "shop".to_owned(), size: 100 }
    }

    mod relation_read {
        use super::*;

        #[tokio::test]
        async fn finds_the_references_of_a_database_and_says_how_far_it_is() {
            let told = Arc::new(Mutex::new(Vec::new()));
            let sent = Arc::new(Mutex::new(Vec::new()));
            let ports = ports(Arc::clone(&told), Arc::clone(&sent));
            let graph = read_references(&ports, &shop(), &CancellationToken::new()).await.unwrap();
            let relations: Vec<String> =
                graph.relations.iter().map(|each| format!("{}.{}→{}", each.from, each.field, each.to)).collect();
            assert_eq!(relations, ["orders.customerId→customers", "recent.→orders"]);
            let secrets = graph.collections.iter().find(|each| each.name == "secrets").unwrap();
            assert_eq!(secrets.unreadable.as_deref(), Some("not authorized on shop to execute command"));
            assert_eq!(
                *told.lock().unwrap(),
                [
                    "Sampling 3 collections…",
                    "Sampled 1 of 3 collections…",
                    "Sampled 2 of 3 collections…",
                    "Sampled 3 of 3 collections…",
                    "Checking 1 possible reference in 2 collections…",
                ]
            );
            assert!(!sent.lock().unwrap().iter().any(|each| each.ends_with("system.views")));
        }

        #[tokio::test]
        async fn fails_only_when_the_collections_cannot_be_listed() {
            let ports = ReferencesPorts {
                send: Arc::new(|_request, _cancel| Box::pin(async { Err(Thrown::message("not authorized")) })),
                progress: Arc::new(|_| {}),
            };
            let failed = read_references(&ports, &shop(), &CancellationToken::new()).await.unwrap_err();
            assert_eq!(failed.text(), "not authorized");
        }

        #[tokio::test]
        async fn stops_when_cancelled() {
            let cancel = CancellationToken::new();
            let stopping = cancel.clone();
            let ports = ReferencesPorts {
                send: Arc::new(move |request, _cancel| {
                    let EngineRequest::Mongodb(request) = request.request else { unreachable!() };
                    if request.method != "listCollections" {
                        stopping.cancel();
                    }
                    let answered = reply(&request);
                    Box::pin(async move { answered })
                }),
                progress: Arc::new(|_| {}),
            };
            assert!(read_references(&ports, &shop(), &cancel).await.unwrap_err().is_cancelled());
        }
    }
}
