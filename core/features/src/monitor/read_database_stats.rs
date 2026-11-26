//! Ported from `src/features/monitor/read-database-stats.ts`
//! Feature: monitor.read-database-stats
//!
//! The collections, views, documents and sizes of every database: `db.adminCommand({ listDatabases: 1, nameOnly: true
//! })`, then `db.getSiblingDB("shop").runCommand({ dbStats: 1 })` for each database, 8 at a time. Started with `{
//! connection, step }`: the step `list` sends `listDatabases`; the step `stats`, with `databases` (at most 8 names, as
//! [`database_batches`] cuts them), sends their `dbStats`. A failure of `listDatabases` fails the read; a database
//! whose `dbStats` fails keeps its name and the server's message. Ported from Mongoster's `src/monitor.ts ›
//! loadDatabases`, `inBatches`.

use super::parts::ejson::{field, int, list_of, number_of, text_of};
use super::parts::failure::{Failure, PartRead, failure_of, part_of};
use super::parts::requests::{admin_command, database_command, engine_read};
use super::parts::tiles::locale_compare;
use super::types::{read_connection, text_arg};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::json::{Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How many `dbStats` are in flight at once.
pub const STATS_AT_ONCE: usize = 8;

/// The numbers of one database.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseNumbers {
    /// The collections.
    #[serde(serialize_with = "serialize_js_number")]
    pub collections: f64,
    /// The views.
    #[serde(serialize_with = "serialize_js_number")]
    pub views: f64,
    /// The documents.
    #[serde(serialize_with = "serialize_js_number")]
    pub objects: f64,
    /// The size of the data.
    #[serde(serialize_with = "serialize_js_number")]
    pub data_size: f64,
    /// The size on disk.
    #[serde(serialize_with = "serialize_js_number")]
    pub storage_size: f64,
    /// The indexes.
    #[serde(serialize_with = "serialize_js_number")]
    pub indexes: f64,
    /// The size of the indexes.
    #[serde(serialize_with = "serialize_js_number")]
    pub index_size: f64,
}

/// One database: its numbers, or the failure of its `dbStats`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DatabaseStats {
    /// Its name.
    pub name: String,
    /// Its numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbers: Option<DatabaseNumbers>,
    /// The failure of its `dbStats`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
}

/// What a step gives: the names of the databases, or their statistics.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum DatabaseStatsRead {
    /// The names of the databases.
    List {
        /// The names, or the failure of `listDatabases`.
        databases: PartRead<Vec<String>>,
    },
    /// The statistics of a batch.
    Stats {
        /// Each database of the batch.
        stats: Vec<DatabaseStats>,
    },
}

/// The names cut into the batches of the step `stats`, 8 at a time.
#[must_use]
pub fn database_batches(names: &[String]) -> Vec<Vec<String>> {
    names.chunks(STATS_AT_ONCE).map(<[String]>::to_vec).collect()
}

fn names_arg(args: &Json) -> Vec<String> {
    list_of(field(args, "databases")).iter().filter_map(Json::as_str).map(str::to_owned).collect()
}

/// Feature: monitor.read-database-stats — `listDatabases`, or the `dbStats` of a batch of databases.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = read_connection(args);
    if text_arg(args, "step") != Some("stats") {
        return Ok(ReadStart::Request(engine_read(
            &connection,
            vec![admin_command(json!({ "listDatabases": int(1.0), "nameOnly": true }), None)],
        )));
    }
    let requests =
        names_arg(args).iter().map(|name| database_command(name, json!({ "dbStats": int(1.0) }), None)).collect();
    Ok(ReadStart::Request(engine_read(&connection, requests)))
}

/// The names of the databases of a reply of `listDatabases`, sorted.
#[must_use]
pub fn database_names(reply: &Json) -> Vec<String> {
    let mut names: Vec<String> = list_of(field(reply, "databases"))
        .iter()
        .filter_map(|each| text_of(field(each, "name")))
        .map(str::to_owned)
        .collect();
    names.sort_by(|one, other| locale_compare(one, other));
    names
}

fn numbers_of(reply: &Json) -> DatabaseNumbers {
    let read = |name: &str| number_of(field(reply, name)).unwrap_or(0.0);
    DatabaseNumbers {
        collections: read("collections"),
        views: read("views"),
        objects: read("objects"),
        data_size: read("dataSize"),
        storage_size: read("storageSize"),
        indexes: read("indexes"),
        index_size: read("indexSize"),
    }
}

/// The names, or the statistics of each database of the batch, from the replies as JSON.
#[must_use]
pub fn database_stats_read(replies: &[Json], args: &Json) -> DatabaseStatsRead {
    if text_arg(args, "step") != Some("stats") {
        return DatabaseStatsRead::List { databases: part_of(replies.first().unwrap_or(&Json::Null), database_names) };
    }
    let stats = names_arg(args)
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let reply = replies.get(index).unwrap_or(&Json::Null);
            match failure_of(reply) {
                None => DatabaseStats { name, numbers: Some(numbers_of(reply)), failure: None },
                Some(failure) => DatabaseStats { name, numbers: None, failure: Some(failure) },
            }
        })
        .collect();
    DatabaseStatsRead::Stats { stats }
}

/// Feature: monitor.read-database-stats — the names, or the statistics of each database of the batch.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&database_stats_read(&replies, args)))
}

/// Feature: monitor.read-database-stats.
pub const READ_DATABASE_STATS: ReadFeature =
    ReadFeature { id: "monitor.read-database-stats", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_read_database_stats {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::parts::failure::value_of_part;
        use crate::monitor::testing::{context_of, failed, int, local, recorded, requests_of};

        fn names() -> Vec<String> {
            (0..20).map(|index| format!("db{index}")).collect()
        }

        fn db_stats(collections: i64) -> Json {
            json!({
                "collections": int(collections), "views": int(0), "objects": int(10), "dataSize": int(100),
                "storageSize": int(200), "indexes": int(1), "indexSize": int(50),
            })
        }

        #[test]
        fn lists_the_databases_with_name_only() {
            let sent = requests_of(request(
                &context_of("monitor.read-database-stats"),
                &json!({ "connection": local().saved.id, "step": "list" }),
            ));
            assert_eq!(sent[0].arguments[0], json!({ "listDatabases": { "$numberInt": "1" }, "nameOnly": true }));
        }

        #[test]
        fn has_at_most_8_db_stats_in_flight_at_once_with_20_databases() {
            let batches = database_batches(&names());
            assert_eq!(batches.iter().map(Vec::len).collect::<Vec<_>>(), vec![8, 8, 4]);
            assert_eq!(STATS_AT_ONCE, 8);
            let sent = requests_of(request(
                &context_of("monitor.read-database-stats"),
                &json!({ "connection": local().saved.id, "step": "stats", "databases": batches[0] }),
            ));
            assert_eq!(sent.len(), 8);
            assert_match(&sent[0], &json!({ "database": "db0", "arguments": [{ "dbStats": { "$numberInt": "1" } }] }));
        }

        #[test]
        fn keeps_a_database_whose_db_stats_is_refused_with_its_name_and_the_error_the_other_19_have_their_numbers() {
            let replies: Vec<Json> = (0..20)
                .map(|index| if index == 3 { failed("not authorized on db3", None) } else { db_stats(index) })
                .collect();
            let DatabaseStatsRead::Stats { stats } =
                database_stats_read(&replies, &json!({ "step": "stats", "databases": names() }))
            else {
                panic!("not the step stats");
            };
            assert_eq!(stats.len(), 20);
            assert_eq!(
                to_json(stats.iter().find(|each| each.name == "db3").unwrap()),
                json!({ "name": "db3", "failure": { "message": "not authorized on db3" } })
            );
            assert_eq!(stats.iter().filter(|each| each.numbers.is_some()).count(), 19);
        }

        #[test]
        fn fails_the_read_when_the_databases_cannot_be_listed() {
            let result =
                database_stats_read(&[failed("not authorized on admin", Some(13))], &json!({ "step": "list" }));
            assert_eq!(
                to_json(&result),
                json!({
                    "step": "list",
                    "databases": { "kind": "failed", "failure": { "message": "not authorized on admin", "code": 13 } },
                })
            );
        }

        #[test]
        fn reads_the_recorded_list_databases_and_db_stats_of_shop() {
            let DatabaseStatsRead::List { databases } =
                database_stats_read(&[recorded("list-databases")], &json!({ "step": "list" }))
            else {
                panic!("not the step list");
            };
            assert!(value_of_part(Some(&databases)).unwrap().contains(&"shop".to_owned()));
            let DatabaseStatsRead::Stats { stats } =
                database_stats_read(&[recorded("db-stats")], &json!({ "step": "stats", "databases": ["shop"] }))
            else {
                panic!("not the step stats");
            };
            assert_match(&stats[0].numbers, &json!({ "collections": 3, "views": 1, "objects": 41 }));
        }
    }
}
