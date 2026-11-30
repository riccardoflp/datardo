//! `state/<connection id>.json`: what Datardo remembers of one connection that is not a setting (data.md). Version 1.
//!
//! This module reads and writes the recent queries of each collection (`saved-query.recent`), under
//! `collections.<database>.<collection>.recentQueries`, and the columns' layout and the expanded field paths
//! (`table.columns`), under `.layout` and `.expanded` beside them, the default database of each playground file under
//! `playgrounds.<path>.database` (`playground.save`), the commands of the console (`console.history`) under
//! `consoleHistory`, and keeps every other field of the file as it found it, so that the other parts data.md lists for
//! this file can be added beside them without a new version. The content is the file's object without `version`.
//!
//! Ported from `src/storage/connection-state.ts`.

use crate::js;
use crate::saved_queries::{StoredQueryText, stored_query_of};
use crate::store::{StoredFile, Unreadable};
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use serde::{Deserialize, Serialize};
use std::io;

/// A recent query, as stored: the query or the pipeline as it ran, and when it last ran.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct StoredRecentQuery {
    /// The query.
    pub query: StoredQueryText,
    /// In milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
}

/// What `state/<connection id>.json` holds: its object without `version`.
pub type ConnectionStateFile = JsonObject;

/// How many recent queries a collection keeps (`saved-query.recent`, Mongoster's `MAX_RECENT`).
pub const RECENT_QUERIES_KEPT: usize = 50;

/// The kind of file the state of a connection is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ConnectionStateKind {
    connection: String,
}

/// The kind of file the state of a connection is.
///
/// # Errors
/// For an id that is not a file name.
pub fn connection_state_file(connection: &str) -> io::Result<ConnectionStateKind> {
    if !js::is_safe_id(connection) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("The connection id {connection} cannot name a file."),
        ));
    }
    Ok(ConnectionStateKind { connection: connection.to_owned() })
}

impl StoredFile for ConnectionStateKind {
    type Value = ConnectionStateFile;

    fn path(&self) -> String {
        format!("state/{}.json", self.connection)
    }

    fn holds(&self) -> &'static str {
        "What Datardo remembers of a connection"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> JsonObject {
        JsonObject::new()
    }

    fn read(&self, object: &JsonObject) -> Result<JsonObject, Unreadable> {
        if object.get("collections").is_some_and(|collections| !collections.is_object()) {
            return Err(Unreadable::new("collections is not an object."));
        }
        Ok(js::without(object, &["version"]))
    }

    fn write(&self, value: &JsonObject) -> JsonObject {
        value.clone()
    }
}

/// The object a field holds, or an empty one.
fn field(object: &JsonObject, name: &str) -> JsonObject {
    object.get(name).and_then(Json::as_object).cloned().unwrap_or_default()
}

fn recent_of(value: &Json) -> Option<StoredRecentQuery> {
    let object = value.as_object()?;
    Some(StoredRecentQuery { query: stored_query_of(object.get("query"))?, at: js::number(object, "at")? })
}

/// The recent queries of a collection, newest first, at most [`RECENT_QUERIES_KEPT`]; what is not one is left out.
#[must_use]
pub fn recent_queries_in(state: &ConnectionStateFile, database: &str, collection: &str) -> Vec<StoredRecentQuery> {
    let kept = field(&field(&field(state, "collections"), database), collection);
    let Some(list) = kept.get("recentQueries").and_then(Json::as_array) else {
        return Vec::new();
    };
    list.iter().filter_map(recent_of).take(RECENT_QUERIES_KEPT).collect()
}

fn non_empty(object: JsonObject) -> Option<Json> {
    (!object.is_empty()).then_some(Json::Object(object))
}

/// The state with one collection's object replaced, and the objects above it removed when nothing is left in them.
fn with_collection(state: &JsonObject, database: &str, collection: &str, kept: JsonObject) -> JsonObject {
    let collections = field(state, "collections");
    let database_after = js::with_field(&field(&collections, database), collection, non_empty(kept));
    let collections_after = js::with_field(&collections, database, non_empty(database_after));
    js::with_field(state, "collections", non_empty(collections_after))
}

/// The state with the recent queries of a collection replaced, every other field kept. An empty list removes the
/// field, and the objects of the collection and of the database when nothing else is left in them.
#[must_use]
pub fn with_recent_queries(
    state: &ConnectionStateFile,
    database: &str,
    collection: &str,
    recent: &[StoredRecentQuery],
) -> ConnectionStateFile {
    let list: Vec<Json> =
        recent.iter().take(RECENT_QUERIES_KEPT).map(|each| Json::Object(js::object_of(each))).collect();
    let kept = field(&field(&field(state, "collections"), database), collection);
    let kept = js::with_field(&kept, "recentQueries", (!list.is_empty()).then_some(Json::Array(list)));
    with_collection(state, database, collection, kept)
}

/// The state with what a collection keeps carried to its new name (`manage.rename-collection`).
#[must_use]
pub fn with_collection_renamed(
    state: &ConnectionStateFile,
    database: &str,
    from: &str,
    to: &str,
) -> ConnectionStateFile {
    let collections = field(state, "collections");
    let before = field(&collections, database);
    let Some(kept) = before.get(from) else {
        return state.clone();
    };
    let after = js::with_field(&js::with_field(&before, from, None), to, Some(kept.clone()));
    js::with_field(
        state,
        "collections",
        Some(Json::Object(js::with_field(&collections, database, Some(Json::Object(after))))),
    )
}

/// What the file keeps of a collection, its recent queries and its columns; none when it keeps nothing of it.
#[must_use]
pub fn collection_kept_in(state: &ConnectionStateFile, database: &str, collection: &str) -> Option<JsonObject> {
    let kept = field(&field(&field(state, "collections"), database), collection);
    (!kept.is_empty()).then_some(kept)
}

/// The state with what a collection keeps replaced, or removed for none (`transfer.move`, to another database or
/// connection); the objects of the database and of `collections` are removed when nothing is left in them.
#[must_use]
pub fn with_collection_kept(
    state: &ConnectionStateFile,
    database: &str,
    collection: &str,
    kept: Option<JsonObject>,
) -> ConnectionStateFile {
    with_collection(state, database, collection, kept.unwrap_or_default())
}

/// The field of the file that keeps the commands of the console (`console.history`).
const CONSOLE_HISTORY_FIELD: &str = "consoleHistory";

fn strings(value: Option<&Json>) -> Vec<String> {
    value
        .and_then(Json::as_array)
        .map(|list| list.iter().filter_map(Json::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The commands of the console the file keeps, the oldest first; what is not a line of text is left out.
#[must_use]
pub fn console_history_in(state: &ConnectionStateFile) -> Vec<String> {
    strings(state.get(CONSOLE_HISTORY_FIELD))
}

/// The state with the commands of the console replaced, every other field kept; an empty list removes the field.
#[must_use]
pub fn with_console_history(state: &ConnectionStateFile, history: &[String]) -> ConnectionStateFile {
    js::with_field(state, CONSOLE_HISTORY_FIELD, (!history.is_empty()).then(|| Json::from(history.to_vec())))
}

/// What the file keeps of the columns of a collection (`table.columns`): its layout and its expanded field paths.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct StoredColumns {
    /// The layout: `hidden`, `order`, `pinned` (lists of keys) and `widths`.
    pub layout: JsonObject,
    /// The expanded field paths.
    pub expanded: Vec<String>,
}

fn widths_of(value: Option<&Json>) -> Option<JsonObject> {
    let widths: JsonObject = js::as_object(value)?
        .iter()
        .filter(|(_, width)| width.as_f64().is_some_and(f64::is_finite))
        .map(|(key, width)| (key.clone(), width.clone()))
        .collect();
    (!widths.is_empty()).then_some(widths)
}

/// The layout as kept: its lists of keys and its widths, what is not one left out.
fn layout_of(value: Option<&Json>) -> JsonObject {
    let empty = JsonObject::new();
    let fields = js::as_object(value).unwrap_or(&empty);
    let mut layout = JsonObject::new();
    for name in ["hidden", "order", "pinned"] {
        let list = strings(fields.get(name));
        if !list.is_empty() {
            layout.insert(name.to_owned(), Json::from(list));
        }
    }
    if let Some(widths) = widths_of(fields.get("widths")) {
        layout.insert("widths".to_owned(), Json::Object(widths));
    }
    layout
}

/// A collection whose columns the file keeps.
#[derive(Clone, PartialEq, Debug)]
pub struct CollectionColumns {
    /// Its database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// What is kept of its columns.
    pub columns: StoredColumns,
}

/// The columns kept for every collection of the file.
#[must_use]
pub fn columns_in(state: &ConnectionStateFile) -> Vec<CollectionColumns> {
    let collections = field(state, "collections");
    let mut found = Vec::new();
    for database in collections.keys() {
        let of_database = field(&collections, database);
        for collection in of_database.keys() {
            let kept = field(&of_database, collection);
            if kept.get("layout").is_none() && kept.get("expanded").is_none() {
                continue;
            }
            let columns =
                StoredColumns { layout: layout_of(kept.get("layout")), expanded: strings(kept.get("expanded")) };
            found.push(CollectionColumns { database: database.clone(), collection: collection.clone(), columns });
        }
    }
    found
}

/// The state with the columns of a collection replaced, every other field kept; empty ones remove their field.
#[must_use]
pub fn with_columns(
    state: &ConnectionStateFile,
    database: &str,
    collection: &str,
    columns: &StoredColumns,
) -> ConnectionStateFile {
    let layout = layout_of(Some(&Json::Object(columns.layout.clone())));
    let kept = field(&field(&field(state, "collections"), database), collection);
    let kept = js::with_field(&kept, "layout", non_empty(layout));
    let expanded = (!columns.expanded.is_empty()).then(|| Json::from(columns.expanded.clone()));
    let kept = js::with_field(&kept, "expanded", expanded);
    with_collection(state, database, collection, kept)
}

/// What the file keeps of a playground file (`playground.save`, `playground.open-file`): its default database.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StoredPlaygroundTarget {
    /// The default database.
    pub database: String,
}

/// The default database a playground file had on this connection, by the file's full path; none when not kept.
#[must_use]
pub fn playground_target_in(state: &ConnectionStateFile, path: &str) -> Option<StoredPlaygroundTarget> {
    let kept = field(&field(state, "playgrounds"), path);
    js::text(&kept, "database").map(|database| StoredPlaygroundTarget { database: database.to_owned() })
}

/// The state with the target of a playground file set, or removed when `target` is `None`.
#[must_use]
pub fn with_playground_target(
    state: &ConnectionStateFile,
    path: &str,
    target: Option<&StoredPlaygroundTarget>,
) -> ConnectionStateFile {
    let playgrounds = js::with_field(
        &field(state, "playgrounds"),
        path,
        target.map(|target| serde_json::json!({ "database": target.database })),
    );
    js::with_field(state, "playgrounds", non_empty(playgrounds))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved_queries::tests::{paid, stages};
    use crate::store::testing::*;
    use crate::store::{Found, Store};
    use serde_json::json;

    fn recent() -> StoredRecentQuery {
        StoredRecentQuery { query: paid().query, at: 5.0 }
    }

    fn object(value: Json) -> JsonObject {
        value.as_object().cloned().unwrap()
    }

    fn kind() -> ConnectionStateKind {
        connection_state_file("c-local").unwrap()
    }

    mod the_state_file_of_a_connection {
        use super::*;

        #[test]
        fn writes_the_recent_queries_of_a_collection_at_version_1_in_state_id_json_and_reads_them_back_newest_first() {
            let folder = folder();
            let mut store = Store::new(folder.path(), kind());
            store.load().unwrap();
            let both = [recent(), StoredRecentQuery { query: stages().query, at: 4.0 }];
            store.set(with_recent_queries(store.get(), "shop", "orders", &both));
            store.flush().unwrap();
            assert_eq!(
                json(&folder.path().join("state").join("c-local.json")),
                json!({ "version": 1, "collections": { "shop": { "orders": { "recentQueries": [
                    serde_json::to_value(&both[0]).unwrap(), serde_json::to_value(&both[1]).unwrap()
                ] } } } })
            );
            let mut again = Store::new(folder.path(), kind());
            assert_eq!(again.load().unwrap(), Found::Current);
            assert_eq!(recent_queries_in(again.get(), "shop", "orders"), both);
        }

        #[test]
        fn keeps_every_other_part_of_the_file_and_removes_what_an_empty_list_leaves_empty() {
            let folder = folder();
            let r = serde_json::to_value(recent()).unwrap();
            put(
                &folder.path().join("state").join("c-local.json"),
                json!({
                    "version": 1,
                    "console": ["PING"],
                    "collections": {
                        "shop": { "orders": { "columns": { "hidden": ["a"] }, "recentQueries": [r] }, "sales": { "recentQueries": [r] } }
                    }
                })
                .to_string(),
            );
            let mut store = Store::new(folder.path(), kind());
            store.load().unwrap();
            let cleared = with_recent_queries(store.get(), "shop", "orders", &[]);
            assert_eq!(
                Json::Object(cleared.clone()),
                json!({
                    "console": ["PING"],
                    "collections": { "shop": { "orders": { "columns": { "hidden": ["a"] } }, "sales": { "recentQueries": [r] } } }
                })
            );
            let both = with_recent_queries(&with_recent_queries(&cleared, "shop", "sales", &[]), "shop", "orders", &[]);
            assert_eq!(
                Json::Object(both),
                json!({ "console": ["PING"], "collections": { "shop": { "orders": { "columns": { "hidden": ["a"] } } } } })
            );
        }

        #[test]
        fn keeps_50_and_leaves_out_what_is_not_a_recent_query() {
            let many: Vec<StoredRecentQuery> =
                (0..60).map(|index| StoredRecentQuery { query: paid().query, at: f64::from(index) }).collect();
            let state = with_recent_queries(&JsonObject::new(), "shop", "orders", &many);
            assert_eq!(recent_queries_in(&state, "shop", "orders").len(), 50);
            let odd = object(json!({
                "collections": { "shop": { "orders": { "recentQueries": [
                    { "query": { "kind": "find", "filter": "{ status: \"paid\" }", "sort": "", "projection": "" }, "at": 5 },
                    { "at": 1 },
                    "x"
                ] } } }
            }));
            assert_eq!(recent_queries_in(&odd, "shop", "orders"), [recent()]);
        }

        #[test]
        fn reads_the_file_recorded_at_version_1_with_a_recent_find_kept_before_the_collation_and_one_with_both() {
            let folder = folder();
            let recorded = std::fs::read_to_string(fixture("stored/state/v1/c-local.json")).unwrap();
            put(&folder.path().join("state").join("c-local.json"), recorded.clone());
            let mut store = Store::new(folder.path(), kind());
            assert_eq!(store.load().unwrap(), Found::Current);
            let recent = recent_queries_in(store.get(), "shop", "people");
            let mario = crate::saved_queries::tests::the_saved_queries_file::mario();
            assert_eq!(
                recent,
                [StoredRecentQuery { query: mario, at: 9.0 }, StoredRecentQuery { query: paid().query, at: 5.0 }]
            );
            let again = with_recent_queries(store.get(), "shop", "people", &recent);
            let kept: Json = serde_json::from_str(&recorded).unwrap();
            assert_eq!(
                Json::Object(again)["collections"]["shop"]["people"]["recentQueries"],
                kept["collections"]["shop"]["people"]["recentQueries"]
            );
        }

        #[test]
        fn carries_the_recent_queries_of_a_collection_to_its_new_name() {
            let state = with_recent_queries(&JsonObject::new(), "shop", "orders", &[recent()]);
            let renamed = with_collection_renamed(&state, "shop", "orders", "sales");
            assert_eq!(recent_queries_in(&renamed, "shop", "sales"), [recent()]);
            assert!(recent_queries_in(&renamed, "shop", "orders").is_empty());
        }

        #[test]
        fn sets_aside_a_file_whose_collections_are_not_an_object() {
            let folder = folder();
            put(&folder.path().join("state").join("c-local.json"), r#"{"version":1,"collections":[]}"#);
            assert!(matches!(Store::new(folder.path(), kind()).load().unwrap(), Found::Damaged { .. }));
        }
    }

    #[test]
    fn keeps_the_columns_the_console_and_the_playgrounds_beside_the_recent_queries() {
        let columns = StoredColumns {
            layout: object(json!({ "hidden": ["a", 3], "widths": { "a": 120, "b": "wide" }, "order": [] })),
            expanded: vec!["address".to_owned()],
        };
        let state = with_columns(&JsonObject::new(), "shop", "orders", &columns);
        assert_eq!(
            Json::Object(state.clone()),
            json!({ "collections": { "shop": { "orders": { "layout": { "hidden": ["a"], "widths": { "a": 120 } }, "expanded": ["address"] } } } })
        );
        assert_eq!(columns_in(&state)[0].columns.expanded, ["address"]);
        assert!(with_columns(&state, "shop", "orders", &StoredColumns::default()).is_empty());
        let state = with_console_history(&state, &["PING".to_owned()]);
        assert_eq!(console_history_in(&state), ["PING"]);
        let state =
            with_playground_target(&state, "/p/a.js", Some(&StoredPlaygroundTarget { database: "shop".to_owned() }));
        assert_eq!(
            playground_target_in(&state, "/p/a.js"),
            Some(StoredPlaygroundTarget { database: "shop".to_owned() })
        );
        assert!(with_playground_target(&state, "/p/a.js", None).get("playgrounds").is_none());
    }

    mod transfer_move {
        use super::*;

        #[test]
        fn what_shop_people_keeps_is_taken_whole_and_given_to_crm_people() {
            let state = with_recent_queries(&ConnectionStateFile::default(), "shop", "people", &[recent()]);
            let kept = collection_kept_in(&state, "shop", "people").unwrap();
            let without = with_collection_kept(&state, "shop", "people", None);
            assert_eq!(without.get("collections"), None);
            let given = with_collection_kept(&without, "crm", "people", Some(kept));
            assert_eq!(recent_queries_in(&given, "crm", "people"), [recent()]);
            assert_eq!(collection_kept_in(&given, "shop", "people"), None);
        }
    }
}
