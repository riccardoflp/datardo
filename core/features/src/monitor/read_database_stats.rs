//! Ported from `src/features/monitor/read-database-stats.ts`
//! Feature: monitor.read-database-stats
//!
//! The collections, views, documents and sizes of every database: `db.adminCommand({ listDatabases: 1, nameOnly: true
//! })`, then `db.getSiblingDB("shop").runCommand({ dbStats: 1 })` for each database, 8 at a time. Started with `{
//! connection, step }`: the step `list` gives the names of the databases in one call (the **Database** lists of the
//! page); the step `stats` is a continuing read (D84) that lists them, then reads their `dbStats` a batch after the
//! other, each call carrying the batch it reads (`databases`, at most 8 names, as [`database_batches`] cuts them), the
//! names after it (`waiting`) and the statistics read so far (`stats`). It sends one result at its end, what the
//! Stats section shows: the statistics of every database, or the failure of `listDatabases`. A database whose
//! `dbStats` fails keeps its name and the server's message. Ported from Mongoster's `src/monitor.ts › loadDatabases`,
//! `inBatches`.

use super::parts::ejson::{field, int, list_of, number_of, text_of};
use super::parts::failure::{Failure, PartRead, failure_of, part_of, read_value};
use super::parts::requests::{admin_command, database_command, engine_read};
use super::types::{read_connection, text_arg};
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadNext, ReadStart, ReadStep, Reply};
use datardo_shared::js::locale_compare;
use datardo_shared::json::{Json, JsonObject, serialize_js_number, to_json};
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

/// What a call gives: the names of the databases, or the statistics of a batch.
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

fn names_in(args: &Json, name: &str) -> Vec<String> {
    list_of(field(args, name)).iter().filter_map(Json::as_str).map(str::to_owned).collect()
}

fn names_arg(args: &Json) -> Vec<String> {
    names_in(args, "databases")
}

/// Whether a call reads a batch: the step `stats` with the names of the batch. The step `list`, and the first call of
/// the step `stats`, list the databases.
fn reads_a_batch(args: &Json) -> bool {
    text_arg(args, "step") == Some("stats") && field(args, "databases").is_some()
}

/// The arguments of the next call of a continuing read: those of this one, with those changed. `resume` is left out:
/// the next call does not start a run.
#[must_use]
pub fn args_with(args: &Json, changed: Vec<(&str, Json)>) -> Json {
    let mut next: JsonObject = args.as_object().cloned().unwrap_or_default();
    next.remove("resume");
    for (name, value) in changed {
        next.insert(name.to_owned(), value);
    }
    Json::Object(next)
}

/// Feature: monitor.read-database-stats — `listDatabases`, or the `dbStats` of a batch of databases.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = read_connection(args);
    if !reads_a_batch(args) {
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
    if !reads_a_batch(args) {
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

/// The call that reads the first batch of `names`, with the statistics read so far, or the end with every database.
fn batch_step(args: &Json, names: &[String], stats: Vec<DatabaseStats>) -> ReadStep {
    let Some(batch) = database_batches(names).into_iter().next() else {
        return ReadStep { delta: to_json(&read_value(stats)), next: ReadNext::End };
    };
    let waiting = names.get(batch.len()..).unwrap_or_default().to_vec();
    let next = args_with(
        args,
        vec![("databases", to_json(&batch)), ("waiting", to_json(&waiting)), ("stats", to_json(&stats))],
    );
    ReadStep { delta: Json::Null, next: ReadNext::Continue(next) }
}

/// Feature: monitor.read-database-stats — what a call sends to the window, and what follows it. The step `list` ends
/// with the names. The step `stats` sends nothing until its last call: after the list, the first batch; after a batch,
/// the next one, with its statistics among those read so far; after the last, the statistics of every database. A
/// failure of `listDatabases` ends it with the failure.
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    if text_arg(args, "step") != Some("stats") {
        return ReadStep { delta: result.clone(), next: ReadNext::End };
    }
    match serde_json::from_value::<DatabaseStatsRead>(result.clone()) {
        Ok(DatabaseStatsRead::List { databases: PartRead::Read { value } }) => batch_step(args, &value, Vec::new()),
        Ok(DatabaseStatsRead::List { databases }) => ReadStep { delta: to_json(&databases), next: ReadNext::End },
        Ok(DatabaseStatsRead::Stats { stats }) => {
            let mut gathered: Vec<DatabaseStats> =
                serde_json::from_value(field(args, "stats").cloned().unwrap_or(Json::Null)).unwrap_or_default();
            gathered.extend(stats);
            batch_step(args, &names_in(args, "waiting"), gathered)
        }
        Err(_) => ReadStep { delta: Json::Null, next: ReadNext::End },
    }
}

/// Feature: monitor.read-database-stats.
pub const READ_DATABASE_STATS: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "monitor.read-database-stats", request, parse, after: None }, next };

#[cfg(test)]
mod tests {
    mod monitor_read_database_stats {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::parts::failure::value_of_part;
        use crate::monitor::testing::{context_of, continue_stats, failed, int, local, recorded, requests_of};
        use datardo_shared::engine_request::MongoRequest;

        fn names() -> Vec<String> {
            (0..20).map(|index| format!("db{index}")).collect()
        }

        fn db_stats(collections: i64) -> Json {
            json!({
                "collections": int(collections), "views": int(0), "objects": int(10), "dataSize": int(100),
                "storageSize": int(200), "indexes": int(1), "indexSize": int(50),
            })
        }

        fn listed(names: &[String]) -> Json {
            json!({ "databases": names.iter().map(|name| json!({ "name": name })).collect::<Vec<_>>(), "ok": 1 })
        }

        /// A server with 20 databases, `db0` to `db19`, whose `dbStats` of `db3` is refused.
        fn twenty_one_refused(request: &MongoRequest) -> Json {
            if field(request.arguments.first(), "listDatabases").is_some() {
                return listed(&names());
            }
            match request.database.as_str() {
                "db3" => failed("not authorized on db3", None),
                name => db_stats(name.trim_start_matches("db").parse().unwrap_or(0)),
            }
        }

        fn stats_args() -> Json {
            json!({ "connection": local().saved.id, "step": "stats" })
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
        fn gives_the_names_of_the_databases_in_one_call_for_the_database_lists() {
            let continued = continue_stats(
                READ_DATABASE_STATS,
                json!({ "connection": local().saved.id, "step": "list" }),
                twenty_one_refused,
            );
            assert_eq!(continued.calls.len(), 1);
            assert_eq!(continued.deltas.len(), 1);
            let mut sorted = names();
            sorted.sort_by(|one, other| locale_compare(one, other));
            assert_eq!(
                continued.result(),
                &json!({ "step": "list", "databases": { "kind": "read", "value": sorted } })
            );
        }

        #[test]
        fn has_at_most_8_db_stats_in_flight_at_once_with_20_databases() {
            assert_eq!(STATS_AT_ONCE, 8);
            let continued = continue_stats(READ_DATABASE_STATS, stats_args(), twenty_one_refused);
            assert_eq!(continued.calls.iter().map(Vec::len).collect::<Vec<_>>(), vec![1, 8, 8, 4]);
            assert_match(
                &continued.calls[1][0],
                &json!({ "database": "db0", "arguments": [{ "dbStats": { "$numberInt": "1" } }] }),
            );
            // Nothing is sent to the window before the statistics of every database.
            assert_eq!(continued.deltas.len(), 1);
            assert_eq!(database_batches(&names()).iter().map(Vec::len).collect::<Vec<_>>(), vec![8, 8, 4]);
        }

        #[test]
        fn keeps_a_database_whose_db_stats_is_refused_with_its_name_and_the_error_the_other_19_have_their_numbers() {
            let continued = continue_stats(READ_DATABASE_STATS, stats_args(), twenty_one_refused);
            let PartRead::Read { value: stats } =
                serde_json::from_value::<PartRead<Vec<DatabaseStats>>>(continued.result().clone()).unwrap()
            else {
                panic!("not read: {}", continued.result());
            };
            assert_eq!(stats.len(), 20);
            assert_eq!(
                to_json(stats.iter().find(|each| each.name == "db3").unwrap()),
                json!({ "name": "db3", "failure": { "message": "not authorized on db3" } })
            );
            assert_eq!(stats.iter().filter(|each| each.numbers.is_some()).count(), 19);
            assert_match(
                &stats.iter().find(|each| each.name == "db19").unwrap().numbers,
                &json!({ "collections": 19 }),
            );
        }

        #[test]
        fn fails_the_read_when_the_databases_cannot_be_listed() {
            let continued =
                continue_stats(READ_DATABASE_STATS, stats_args(), |_| failed("not authorized on admin", Some(13)));
            assert_eq!(continued.calls.len(), 1);
            assert_eq!(
                continued.result(),
                &json!({ "kind": "failed", "failure": { "message": "not authorized on admin", "code": 13 } })
            );
        }

        #[test]
        fn ends_at_once_with_no_database() {
            let continued = continue_stats(READ_DATABASE_STATS, stats_args(), |_| listed(&[]));
            assert_eq!(continued.calls.len(), 1);
            assert_eq!(continued.result(), &json!({ "kind": "read", "value": [] }));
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
