//! Ported from `src/features/monitor/read-collection-stats.ts`
//! Feature: monitor.read-collection-stats
//!
//! The documents and sizes of each collection of one database. Started with `{ connection, database, step }`: the step
//! `list` sends `db.getSiblingDB("shop").getCollectionInfos()` (as `listCollections`); the step `stats`, with
//! `collections` (at most 8 `{ name, type }`, from [`collection_batches`]), sends
//! `db.getSiblingDB("shop").orders.aggregate([{ $collStats: { storageStats: {} } }])` for each that is not a view. The
//! collections whose name starts with `system.` are left out; a view has no numbers. Through a mongos the numbers are
//! those of the first document `$collStats` returns (one shard's). Ported from Mongoster's `src/monitor.ts ›
//! loadCollections`, `collectionStats`.

use super::parts::ejson::{field, list_of, number_of, text_of};
use super::parts::failure::{Failure, PartRead, failure_of, part_of};
use super::parts::requests::{COMMAND_TIME_LIMIT_MS, CollectionCall, collection_call, engine_read};
use super::read_database_stats::STATS_AT_ONCE;
use super::types::{read_connection, text_arg};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::json::{Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The kinds of the entries of a database.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum CollectionType {
    Collection,
    Timeseries,
    View,
}

/// An entry of a database, as `listCollections` gives it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CollectionEntry {
    /// Its name.
    pub name: String,
    /// Its kind.
    #[serde(rename = "type")]
    pub type_: CollectionType,
}

/// The numbers of a collection, from `storageStats`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct CollectionNumbers {
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub avg_obj_size: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub storage_size: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub nindexes: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub total_index_size: f64,
    pub capped: bool,
}

/// One collection: its numbers, the failure of its `$collStats`, or neither for a view.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CollectionStats {
    /// Its name.
    pub name: String,
    /// Its kind.
    #[serde(rename = "type")]
    pub type_: CollectionType,
    /// Its numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbers: Option<CollectionNumbers>,
    /// The failure of its `$collStats`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
}

/// What a step gives: the entries of the database, or the statistics of a batch.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum CollectionStatsRead {
    /// The entries of the database.
    List {
        /// The entries, or the failure of `listCollections`.
        collections: PartRead<Vec<CollectionEntry>>,
    },
    /// The statistics of a batch, the largest first.
    Stats {
        /// Each collection of the batch.
        stats: Vec<CollectionStats>,
    },
}

fn type_of(value: Option<&Json>) -> CollectionType {
    match value.and_then(Json::as_str) {
        Some("view") => CollectionType::View,
        Some("timeseries") => CollectionType::Timeseries,
        _ => CollectionType::Collection,
    }
}

fn entries_arg(args: &Json) -> Vec<CollectionEntry> {
    list_of(field(args, "collections"))
        .iter()
        .filter_map(|each| {
            text_of(field(each, "name"))
                .map(|name| CollectionEntry { name: name.to_owned(), type_: type_of(field(each, "type")) })
        })
        .collect()
}

/// The entries cut into batches of 8 for the step `stats`.
#[must_use]
pub fn collection_batches(entries: &[CollectionEntry]) -> Vec<Vec<CollectionEntry>> {
    entries.chunks(STATS_AT_ONCE).map(<[CollectionEntry]>::to_vec).collect()
}

/// Feature: monitor.read-collection-stats — the entries of the database, or the `$collStats` of a batch.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let database = text_arg(args, "database").unwrap_or_default();
    let connection = read_connection(args);
    if text_arg(args, "step") != Some("stats") {
        let list = MongoRequest {
            database: database.to_owned(),
            collection: None,
            method: "listCollections".to_owned(),
            arguments: vec![json!({})],
            limit: None,
            time_limit_ms: Some(COMMAND_TIME_LIMIT_MS),
            session: None,
        };
        return Ok(ReadStart::Request(engine_read(&connection, vec![list])));
    }
    let requests = entries_arg(args)
        .into_iter()
        .filter(|entry| entry.type_ != CollectionType::View)
        .map(|entry| {
            collection_call(CollectionCall {
                database: database.to_owned(),
                collection: entry.name,
                method: "aggregate".to_owned(),
                arguments: vec![json!([{ "$collStats": { "storageStats": {} } }])],
                ..CollectionCall::default()
            })
        })
        .collect();
    Ok(ReadStart::Request(engine_read(&connection, requests)))
}

/// The entries of a reply of `listCollections`, without the `system.` collections.
#[must_use]
pub fn collection_entries(reply: &Json) -> Vec<CollectionEntry> {
    list_of(reply)
        .iter()
        .filter_map(|each| {
            text_of(field(each, "name"))
                .filter(|name| !name.starts_with("system."))
                .map(|name| CollectionEntry { name: name.to_owned(), type_: type_of(field(each, "type")) })
        })
        .collect()
}

fn numbers_of(reply: &Json) -> CollectionNumbers {
    let stats = field(list_of(reply).first(), "storageStats");
    let read = |name: &str| number_of(field(stats, name)).unwrap_or(0.0);
    CollectionNumbers {
        count: read("count"),
        size: read("size"),
        avg_obj_size: read("avgObjSize"),
        storage_size: read("storageSize"),
        nindexes: read("nindexes"),
        total_index_size: read("totalIndexSize"),
        capped: field(stats, "capped") == Some(&Json::Bool(true)),
    }
}

/// The collections by size, the largest first, those without a size (views, failures) last in their order.
#[must_use]
pub fn sort_collections(stats: Vec<CollectionStats>) -> Vec<CollectionStats> {
    let (mut sized, others): (Vec<_>, Vec<_>) = stats.into_iter().partition(|each| each.numbers.is_some());
    let size = |each: &CollectionStats| each.numbers.map_or(0.0, |numbers| numbers.size);
    sized.sort_by(|one, other| size(other).partial_cmp(&size(one)).unwrap_or(std::cmp::Ordering::Equal));
    sized.extend(others);
    sized
}

/// The entries, or the statistics of the batch, the largest first, from the replies as JSON.
#[must_use]
pub fn collection_stats_read(replies: &[Json], args: &Json) -> CollectionStatsRead {
    if text_arg(args, "step") != Some("stats") {
        return CollectionStatsRead::List {
            collections: part_of(replies.first().unwrap_or(&Json::Null), collection_entries),
        };
    }
    let mut next = 0;
    let stats = entries_arg(args)
        .into_iter()
        .map(|entry| {
            let stats = CollectionStats { name: entry.name, type_: entry.type_, numbers: None, failure: None };
            if entry.type_ == CollectionType::View {
                return stats;
            }
            let reply = replies.get(next).unwrap_or(&Json::Null);
            next += 1;
            match failure_of(reply) {
                None => CollectionStats { numbers: Some(numbers_of(reply)), ..stats },
                Some(failure) => CollectionStats { failure: Some(failure), ..stats },
            }
        })
        .collect();
    CollectionStatsRead::Stats { stats: sort_collections(stats) }
}

/// Feature: monitor.read-collection-stats — the entries, or the statistics of the batch, the largest first.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&collection_stats_read(&replies, args)))
}

/// Feature: monitor.read-collection-stats.
pub const READ_COLLECTION_STATS: ReadFeature =
    ReadFeature { id: "monitor.read-collection-stats", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_read_collection_stats {
        use super::super::*;
        use crate::monitor::testing::{context_of, failed, int, local, long, recorded, requests_of};

        const MEGABYTE: i64 = 1024 * 1024;

        fn coll_stats(size: i64) -> Vec<Json> {
            vec![json!({
                "ns": "shop.x",
                "storageStats": {
                    "count": int(10), "size": long(size), "avgObjSize": int(100), "storageSize": int(4096),
                    "nindexes": int(1), "totalIndexSize": int(4096), "capped": false,
                },
            })]
        }

        fn listed() -> Json {
            json!([
                { "name": "users", "type": "collection" },
                { "name": "orders", "type": "collection" },
                { "name": "recent", "type": "view" },
                { "name": "system.views", "type": "collection" },
                { "name": "system.profile", "type": "collection" },
            ])
        }

        fn entries_arg_of(reply: &Json) -> Json {
            to_json(&collection_entries(reply))
        }

        fn stats_of(read: CollectionStatsRead) -> Vec<CollectionStats> {
            match read {
                CollectionStatsRead::Stats { stats } => stats,
                CollectionStatsRead::List { .. } => panic!("not the step stats"),
            }
        }

        #[test]
        fn gives_orders_users_and_recent_the_view_without_numbers_and_without_a_coll_stats() {
            let collections = entries_arg_of(&listed());
            let sent = requests_of(request(
                &context_of("monitor.read-collection-stats"),
                &json!({ "connection": local().saved.id, "step": "stats", "database": "shop",
                    "collections": collections }),
            ));
            assert_eq!(
                sent.iter().map(|each| each.collection.clone()).collect::<Vec<_>>(),
                vec![Some("users".to_owned()), Some("orders".to_owned())]
            );
            assert_eq!(sent[0].arguments[0], json!([{ "$collStats": { "storageStats": {} } }]));
            let replies = [Json::from(coll_stats(10 * MEGABYTE)), Json::from(coll_stats(2048 * MEGABYTE))];
            let stats =
                stats_of(collection_stats_read(&replies, &json!({ "step": "stats", "collections": collections })));
            assert_eq!(stats.iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["orders", "users", "recent"]);
            assert_eq!(to_json(&stats[2]), json!({ "name": "recent", "type": "view" }));
        }

        #[test]
        fn leaves_out_system_views_and_system_profile() {
            let names: Vec<String> = collection_entries(&listed()).into_iter().map(|entry| entry.name).collect();
            assert_eq!(names, ["users", "orders", "recent"]);
        }

        #[test]
        fn takes_the_numbers_of_the_first_document_coll_stats_returns_one_shard_s_through_a_mongos() {
            let mut both = coll_stats(100);
            both.extend(coll_stats(999));
            let stats = stats_of(collection_stats_read(
                &[Json::from(both)],
                &json!({ "step": "stats", "collections": [{ "name": "orders", "type": "collection" }] }),
            ));
            assert!((stats[0].numbers.unwrap().size - 100.0).abs() < f64::EPSILON);
        }

        #[test]
        fn keeps_the_row_of_a_collection_whose_coll_stats_is_refused_with_the_error() {
            let stats = stats_of(collection_stats_read(
                &[failed("not authorized on shop", None)],
                &json!({ "step": "stats", "collections": [{ "name": "orders", "type": "collection" }] }),
            ));
            assert_eq!(
                to_json(&stats[0]),
                json!({ "name": "orders", "type": "collection", "failure": { "message": "not authorized on shop" } })
            );
        }

        #[test]
        fn reads_the_recorded_list_collections_and_coll_stats_of_shop() {
            let mut entries: Vec<String> = collection_entries(&recorded("list-collections"))
                .into_iter()
                .map(|entry| format!("{}:{}", entry.name, to_json(&entry.type_).as_str().unwrap_or_default()))
                .collect();
            entries.sort();
            assert_eq!(entries, ["events:collection", "orders:collection", "paid:view"]);
            let collections = entries_arg_of(&recorded("list-collections"));
            let replies = list_of(&recorded("coll-stats")).to_vec();
            let stats =
                stats_of(collection_stats_read(&replies, &json!({ "step": "stats", "collections": collections })));
            let named = |name: &str| stats.iter().find(|each| each.name == name).and_then(|each| each.numbers);
            assert!((named("orders").unwrap().count - 40.0).abs() < f64::EPSILON);
            assert!(named("events").unwrap().capped);
            assert_eq!(stats.last().map(|each| each.name.as_str()), Some("paid"));
        }
    }
}
