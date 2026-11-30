//! `saved-queries/<connection id>.json`: the queries saved *for me* on one connection, each with its database and
//! collection (data.md, `saved-query.save`). Version 1.
//!
//! The shapes mirror those of the features' saved queries (`src/features/saved-query/types.ts`), which storage may not
//! import (R1.3). A field Datardo does not know is kept and written back, on each query and at the top of the file. A
//! query this version cannot read is kept as it is and written back: a damaged query loses no other.
//!
//! Ported from `src/storage/saved-queries.ts`.

use crate::js;
use crate::store::{StoredFile, Unreadable};
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

/// One stage of a pipeline, as stored: its name, its body as typed, whether it is enabled.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StoredStage {
    /// The stage's name: `$match`.
    pub name: String,
    /// Its body as typed.
    pub body: String,
    /// Whether it runs.
    pub enabled: bool,
}

/// A query or a pipeline, as stored: the texts as typed, never parsed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum StoredQueryText {
    /// A find: its filter, sort and projection, and its collation and hint (from M47), each left out when empty, as
    /// a find kept before them.
    Find {
        /// The filter as typed.
        filter: String,
        /// The sort as typed.
        sort: String,
        /// The projection as typed.
        projection: String,
        /// The collation as typed; empty for none.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        collation: String,
        /// The hint as typed: the name of an index or its keys; empty for none.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        hint: String,
    },
    /// A pipeline: its stages.
    Pipeline {
        /// The stages, in order.
        stages: Vec<StoredStage>,
    },
}

/// A saved query for me, as stored.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct StoredSavedQuery {
    /// Its name.
    pub name: String,
    /// Its description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Its database.
    pub database: String,
    /// Its collection.
    pub collection: String,
    /// The query.
    pub query: StoredQueryText,
    /// When it was saved, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
}

/// What `saved-queries/<connection id>.json` holds.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct SavedQueriesFile {
    /// The queries, in the order of the file.
    pub queries: Vec<StoredSavedQuery>,
    /// The fields of each query that this version does not know, by [`saved_query_key`].
    pub unknown: BTreeMap<String, JsonObject>,
    /// The queries this version cannot read, kept as they are.
    pub unreadable: Vec<JsonObject>,
    /// The fields at the top of the file that this version does not know.
    pub rest: JsonObject,
}

const QUERY_FIELDS: [&str; 6] = ["name", "description", "database", "collection", "query", "at"];

fn stage_of(value: &Json) -> Option<StoredStage> {
    let object = value.as_object()?;
    Some(StoredStage {
        name: js::text(object, "name")?.to_owned(),
        body: js::text(object, "body")?.to_owned(),
        enabled: object.get("enabled") != Some(&Json::Bool(false)),
    })
}

/// A query or a pipeline read back from its stored object; `None` when it is not one.
#[must_use]
pub fn stored_query_of(value: Option<&Json>) -> Option<StoredQueryText> {
    let object = js::as_object(value)?;
    match object.get("kind").and_then(Json::as_str) {
        Some("pipeline") => {
            let stages = object.get("stages")?.as_array()?;
            stages.iter().map(stage_of).collect::<Option<Vec<_>>>().map(|stages| StoredQueryText::Pipeline { stages })
        }
        Some("find") => {
            let text = |field: &str| js::text(object, field).unwrap_or_default().to_owned();
            Some(StoredQueryText::Find {
                filter: text("filter"),
                sort: text("sort"),
                projection: text("projection"),
                collation: text("collation"),
                hint: text("hint"),
            })
        }
        _ => None,
    }
}

/// The key of a saved query in [`SavedQueriesFile::unknown`]: its database, collection and name, as
/// `JSON.stringify([database, collection, name])`.
#[must_use]
pub fn saved_query_key(database: &str, collection: &str, name: &str) -> String {
    serde_json::to_string(&[database, collection, name]).unwrap_or_default()
}

fn key_of(query: &StoredSavedQuery) -> String {
    saved_query_key(&query.database, &query.collection, &query.name)
}

/// One saved query of the file; `None` when a field it needs is missing or wrong.
#[must_use]
pub fn saved_query_of(object: &JsonObject) -> Option<StoredSavedQuery> {
    Some(StoredSavedQuery {
        name: js::text(object, "name")?.to_owned(),
        description: js::text(object, "description").map(str::to_owned),
        database: js::text(object, "database")?.to_owned(),
        collection: js::text(object, "collection")?.to_owned(),
        query: stored_query_of(object.get("query"))?,
        at: js::number(object, "at").unwrap_or(0.0),
    })
}

fn read_queries(object: &JsonObject) -> Result<SavedQueriesFile, Unreadable> {
    let list = match object.get("queries") {
        None => &Vec::new(),
        Some(Json::Array(list)) => list,
        Some(_) => return Err(Unreadable::new("queries is not a list.")),
    };
    let mut file =
        SavedQueriesFile { rest: js::without(object, &["queries", "version"]), ..SavedQueriesFile::default() };
    for each in list.iter().filter_map(Json::as_object) {
        match saved_query_of(each) {
            Some(query) => {
                file.unknown.insert(key_of(&query), js::without(each, &QUERY_FIELDS));
                file.queries.push(query);
            }
            None => file.unreadable.push(each.clone()),
        }
    }
    Ok(file)
}

/// The kind of file the saved queries for me of a connection are.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SavedQueriesKind {
    connection: String,
}

/// The kind of file the saved queries for me of a connection are.
///
/// # Errors
/// For an id that cannot name a file.
pub fn saved_queries_file(connection: &str) -> io::Result<SavedQueriesKind> {
    if !js::is_safe_id(connection) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("The connection id {connection} cannot name a file."),
        ));
    }
    Ok(SavedQueriesKind { connection: connection.to_owned() })
}

impl StoredFile for SavedQueriesKind {
    type Value = SavedQueriesFile;

    fn path(&self) -> String {
        format!("saved-queries/{}.json", self.connection)
    }

    fn holds(&self) -> &'static str {
        "The saved queries of a connection"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> SavedQueriesFile {
        SavedQueriesFile::default()
    }

    fn read(&self, object: &JsonObject) -> Result<SavedQueriesFile, Unreadable> {
        read_queries(object)
    }

    fn write(&self, value: &SavedQueriesFile) -> JsonObject {
        let mut queries: Vec<Json> = value
            .queries
            .iter()
            .map(|query| {
                let unknown = value.unknown.get(&key_of(query)).cloned().unwrap_or_default();
                Json::Object(js::spread(&unknown, &js::object_of(query)))
            })
            .collect();
        queries.extend(value.unreadable.iter().cloned().map(Json::Object));
        let mut object = value.rest.clone();
        object.insert("queries".to_owned(), Json::Array(queries));
        object
    }
}

/// The saved queries for me of one collection, in the order of the file.
#[must_use]
pub fn queries_of_collection<'a>(
    file: &'a SavedQueriesFile,
    database: &str,
    collection: &str,
) -> Vec<&'a StoredSavedQuery> {
    file.queries.iter().filter(|each| each.database == database && each.collection == collection).collect()
}

/// The file with the saved queries of one collection replaced by `queries` (`saved-query.save`, `.rename`, `.delete`,
/// `.move` give the whole list of the collection). What this version does not know of a query that stays is kept.
#[must_use]
pub fn with_collection_queries(
    file: &SavedQueriesFile,
    database: &str,
    collection: &str,
    queries: &[StoredSavedQuery],
) -> SavedQueriesFile {
    let mut kept: Vec<StoredSavedQuery> = file
        .queries
        .iter()
        .filter(|each| each.database != database || each.collection != collection)
        .cloned()
        .collect();
    kept.extend(queries.iter().map(|each| StoredSavedQuery {
        database: database.to_owned(),
        collection: collection.to_owned(),
        ..each.clone()
    }));
    let keys: BTreeSet<String> = kept.iter().map(key_of).collect();
    SavedQueriesFile {
        unknown: file
            .unknown
            .iter()
            .filter(|(key, _)| keys.contains(*key))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        queries: kept,
        unreadable: file.unreadable.clone(),
        rest: file.rest.clone(),
    }
}

/// The file with the queries of a collection carried to its new name (`manage.rename-collection`).
#[must_use]
pub fn with_collection_renamed(file: &SavedQueriesFile, database: &str, from: &str, to: &str) -> SavedQueriesFile {
    let moved = |query: &StoredSavedQuery| {
        if query.database == database && query.collection == from {
            StoredSavedQuery { collection: to.to_owned(), ..query.clone() }
        } else {
            query.clone()
        }
    };
    let unknown = file
        .queries
        .iter()
        .filter_map(|query| file.unknown.get(&key_of(query)).map(|fields| (key_of(&moved(query)), fields.clone())))
        .collect();
    SavedQueriesFile { queries: file.queries.iter().map(moved).collect(), unknown, ..file.clone() }
}

/// A saved query taken from a collection moved (`transfer.move`), with the fields this version does not know.
#[derive(Clone, PartialEq, Debug)]
pub struct MovedQuery {
    /// The query.
    pub query: StoredSavedQuery,
    /// Its fields this version does not know, kept as they are.
    pub unknown: Option<JsonObject>,
}

/// The file without the queries of a collection, and those queries.
#[must_use]
pub fn without_collection(
    file: &SavedQueriesFile,
    database: &str,
    collection: &str,
) -> (SavedQueriesFile, Vec<MovedQuery>) {
    let of = |query: &StoredSavedQuery| query.database == database && query.collection == collection;
    let taken: Vec<MovedQuery> = file
        .queries
        .iter()
        .filter(|query| of(query))
        .map(|query| MovedQuery { query: query.clone(), unknown: file.unknown.get(&key_of(query)).cloned() })
        .collect();
    if taken.is_empty() {
        return (file.clone(), taken);
    }
    let unknown = file
        .unknown
        .iter()
        .filter(|(key, _)| !taken.iter().any(|each| key_of(&each.query) == **key))
        .map(|(key, fields)| (key.clone(), fields.clone()))
        .collect();
    let queries = file.queries.iter().filter(|query| !of(query)).cloned().collect();
    (SavedQueriesFile { queries, unknown, ..file.clone() }, taken)
}

/// The file with queries moved to a collection; one whose name the collection already has is added as `<name>
/// (<database>.<collection>)`, after where it came from, so that both are kept *(Datardo's choice)*.
#[must_use]
pub fn with_queries_moved(
    file: &SavedQueriesFile,
    moved: &[MovedQuery],
    database: &str,
    collection: &str,
) -> SavedQueriesFile {
    let mut after = file.clone();
    for each in moved {
        let taken = |name: &str| {
            after
                .queries
                .iter()
                .any(|query| query.database == database && query.collection == collection && query.name == name)
        };
        let name = if taken(&each.query.name) {
            format!("{} ({}.{})", each.query.name, each.query.database, each.query.collection)
        } else {
            each.query.name.clone()
        };
        let query = StoredSavedQuery {
            name,
            database: database.to_owned(),
            collection: collection.to_owned(),
            ..each.query.clone()
        };
        if let Some(fields) = &each.unknown {
            after.unknown.insert(key_of(&query), fields.clone());
        }
        after.queries.push(query);
    }
    after
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::store::testing::*;
    use crate::store::{Found, Store};
    use serde_json::json;

    pub(crate) fn paid() -> StoredSavedQuery {
        StoredSavedQuery {
            name: "Paid".to_owned(),
            description: Some("Since the first".to_owned()),
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            query: StoredQueryText::Find {
                filter: "{ status: \"paid\" }".to_owned(),
                sort: String::new(),
                projection: String::new(),
                collation: String::new(),
                hint: String::new(),
            },
            at: 1_763_000_000_000.0,
        }
    }

    pub(crate) fn stages() -> StoredSavedQuery {
        StoredSavedQuery {
            name: "Stages".to_owned(),
            description: None,
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            query: StoredQueryText::Pipeline {
                stages: vec![
                    StoredStage { name: "$match".to_owned(), body: "{}".to_owned(), enabled: true },
                    StoredStage { name: "$sort".to_owned(), body: "{ a: 1 }".to_owned(), enabled: false },
                ],
            },
            at: 1_763_000_000_001.0,
        }
    }

    fn kind(connection: &str) -> SavedQueriesKind {
        saved_queries_file(connection).unwrap()
    }

    fn file_path(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
        folder.join("saved-queries").join(name)
    }

    pub(crate) mod the_saved_queries_file {
        use super::*;

        #[test]
        fn has_the_shapes_of_the_features_which_src_storage_may_not_import_r1_3() {
            // The features' shapes are written as JSON: these are the JSON a saved query of the features has.
            assert_eq!(
                serde_json::to_value(paid()).unwrap(),
                json!({
                    "name": "Paid", "description": "Since the first", "database": "shop", "collection": "orders",
                    "query": { "kind": "find", "filter": "{ status: \"paid\" }", "sort": "", "projection": "" },
                    "at": 1_763_000_000_000_i64
                })
            );
            let back: StoredSavedQuery = serde_json::from_value(serde_json::to_value(stages()).unwrap()).unwrap();
            assert_eq!(back, stages());
        }

        #[test]
        fn writes_the_queries_for_me_at_version_1_in_saved_queries_id_json_and_reads_them_back() {
            let folder = folder();
            let mut store = Store::new(folder.path(), kind("c-local"));
            assert_eq!(store.load().unwrap(), Found::Missing);
            store.set(with_collection_queries(store.get(), "shop", "orders", &[paid(), stages()]));
            store.flush().unwrap();
            let object = json(&file_path(folder.path(), "c-local.json"));
            assert_eq!(object.as_object().unwrap().keys().next().map(String::as_str), Some("version"));
            assert_eq!(object["version"], json!(1));
            let mut again = Store::new(folder.path(), kind("c-local"));
            assert_eq!(again.load().unwrap(), Found::Current);
            assert_eq!(queries_of_collection(again.get(), "shop", "orders"), [&paid(), &stages()]);
            assert!(queries_of_collection(again.get(), "shop", "sales").is_empty());
        }

        /// Mario, a find with a collation and a hint (`saved-query.save`, M47).
        pub(crate) fn mario() -> StoredQueryText {
            StoredQueryText::Find {
                filter: "{ name: \"mario\" }".to_owned(),
                sort: String::new(),
                projection: String::new(),
                collation: "{ locale: \"it\", strength: 1 }".to_owned(),
                hint: "name_1".to_owned(),
            }
        }

        #[test]
        fn reads_the_file_recorded_at_version_1_with_a_find_kept_before_the_collation_and_one_with_both() {
            let folder = folder();
            let recorded = std::fs::read_to_string(fixture("stored/saved-queries/v1/c-local.json")).unwrap();
            put(&file_path(folder.path(), "c-local.json"), recorded.clone());
            let mut store = Store::new(folder.path(), kind("c-local"));
            assert_eq!(store.load().unwrap(), Found::Current);
            let queries = queries_of_collection(store.get(), "shop", "people");
            assert_eq!(queries.iter().map(|query| query.query.clone()).collect::<Vec<_>>(), [paid().query, mario()]);
            store.set(with_collection_queries(
                store.get(),
                "shop",
                "people",
                &queries.into_iter().cloned().collect::<Vec<_>>(),
            ));
            store.flush().unwrap();
            let written = json(&file_path(folder.path(), "c-local.json"));
            let kept: Json = serde_json::from_str(&recorded).unwrap();
            assert_eq!(written["queries"], kept["queries"]);
            assert!(written["queries"][0]["query"].get("collation").is_none());
        }

        #[test]
        fn keeps_the_fields_it_does_not_know_on_each_query_and_at_the_top_and_a_query_it_cannot_read() {
            let folder = folder();
            let mut with_color = serde_json::to_value(paid()).unwrap();
            with_color["color"] = json!("blue");
            put(
                &file_path(folder.path(), "c-local.json"),
                json!({ "version": 1, "future": "kept", "queries": [with_color, { "name": "Broken" }] }).to_string(),
            );
            let mut store = Store::new(folder.path(), kind("c-local"));
            store.load().unwrap();
            store.set(with_collection_queries(
                store.get(),
                "shop",
                "orders",
                &[StoredSavedQuery { at: 2.0, ..paid() }],
            ));
            store.flush().unwrap();
            let object = json(&file_path(folder.path(), "c-local.json"));
            assert_eq!(object["future"], json!("kept"));
            let mut expected = serde_json::to_value(StoredSavedQuery { at: 2.0, ..paid() }).unwrap();
            expected["color"] = json!("blue");
            assert_eq!(object["queries"], json!([expected, { "name": "Broken" }]));
        }

        #[test]
        fn replaces_the_queries_of_one_collection_only() {
            let other = StoredSavedQuery { collection: "sales".to_owned(), ..paid() };
            let file = with_collection_queries(
                &with_collection_queries(&SavedQueriesFile::default(), "shop", "orders", &[paid()]),
                "shop",
                "sales",
                std::slice::from_ref(&other),
            );
            assert_eq!(with_collection_queries(&file, "shop", "orders", &[]).queries, [other]);
        }

        #[test]
        fn carries_the_queries_of_a_collection_to_its_new_name() {
            let file = with_collection_queries(&SavedQueriesFile::default(), "shop", "orders", &[paid()]);
            let renamed = with_collection_renamed(&file, "shop", "orders", "sales");
            assert_eq!(
                queries_of_collection(&renamed, "shop", "sales"),
                [&StoredSavedQuery { collection: "sales".to_owned(), ..paid() }]
            );
        }

        #[test]
        fn sets_a_damaged_file_aside_and_reads_it_as_empty_and_never_writes_a_file_of_a_newer_version() {
            let folder = folder();
            put(&file_path(folder.path(), "c-local.json"), "{ not json");
            let mut damaged = Store::new(folder.path(), kind("c-local"));
            assert!(matches!(damaged.load().unwrap(), Found::Damaged { .. }));
            assert!(damaged.get().queries.is_empty());
            assert!(names(&folder.path().join("saved-queries")).iter().any(|name| name.contains(".damaged-")));
            put(&file_path(folder.path(), "c-new.json"), json!({ "version": 2, "queries": [paid()] }).to_string());
            let mut newer = Store::new(folder.path(), kind("c-new"));
            assert_eq!(newer.load().unwrap(), Found::Newer { version: 2 });
            assert_eq!(newer.get().queries, [paid()]);
            assert!(!newer.set(newer.get().clone()));
        }

        #[test]
        fn refuses_an_id_that_cannot_name_a_file() {
            assert!(saved_queries_file("../x").is_err());
        }
    }

    mod transfer_move {
        use super::*;

        #[test]
        fn the_queries_of_shop_orders_moved_to_crm_orders_keep_their_unknown_fields_and_a_taken_name() {
            let unknown = json!({ "color": "red" }).as_object().cloned().unwrap();
            let mut file = SavedQueriesFile { queries: vec![paid(), stages()], ..SavedQueriesFile::default() };
            file.unknown.insert(key_of(&paid()), unknown.clone());
            let (without, moved) = without_collection(&file, "shop", "orders");
            assert!(without.queries.is_empty() && without.unknown.is_empty());
            assert_eq!(moved.len(), 2);
            let there = StoredSavedQuery { database: "crm".to_owned(), ..paid() };
            let destination = SavedQueriesFile { queries: vec![there], ..SavedQueriesFile::default() };
            let after = with_queries_moved(&destination, &moved, "crm", "orders");
            let names: Vec<&str> = after.queries.iter().map(|query| query.name.as_str()).collect();
            assert_eq!(names, ["Paid", "Paid (shop.orders)", stages().name.as_str()]);
            assert!(after.queries.iter().all(|query| query.database == "crm" && query.collection == "orders"));
            assert_eq!(after.unknown.get(&saved_query_key("crm", "orders", "Paid (shop.orders)")), Some(&unknown));
        }
    }
}
