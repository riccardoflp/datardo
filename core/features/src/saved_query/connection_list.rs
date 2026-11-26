//! Ported from `src/features/saved-query/connection-list.ts`
//! Feature: saved-query.connection-list
//!
//! Every saved query the current connection can run, whatever its collection, for Go to and for **Pinned** of the tree
//! island: its saved queries for me, and the files of its queries folder that name no connection or this one, whose
//! collection the tree last read (a database whose collections were not read yet lists its files). Recent queries are
//! not listed. The main process answers the app read `saved-query.connection-list` with `{ connectionName, mine,
//! folder, databases? }`: the queries for me of the connection, the reading of its queries folder (or `null`), and the
//! databases the tree last read, each with its collections when they were read.

use super::list::{list_of, mine_of, saved_in_order};
use super::read_folder::{folder_queries_of, no_folder_queries, queries_folder_of};
use super::show::query_line;
use super::text;
use super::types::{SavedQuery, SavedQueryPlace, fields_of, namespace_of, pin_of_saved, query_json};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::nav::Pin;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The app read that the main process answers with the saved queries of a connection.
pub const CONNECTION_LIST_ACTION: &str = "saved-query.connection-list";

/// A saved query as Go to lists it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ConnectionQueryItem {
    /// The saved query.
    pub query: SavedQuery,
    /// Its name.
    pub title: String,
    /// `shop.orders · Me` or `shop.orders · Folder`.
    pub context: String,
    /// The query on one line, as in the queries list.
    pub line: String,
}

/// The saved queries of a connection.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionQueries {
    /// The name of the connection.
    pub connection_name: String,
    /// Its saved queries.
    pub items: Vec<ConnectionQueryItem>,
}

/// The databases the tree last read, and the collections of those whose collections it read.
type TreeNames = Option<BTreeMap<String, Option<BTreeSet<String>>>>;

fn tree_names_of(value: Option<&Json>) -> TreeNames {
    let Some(Json::Array(databases)) = value else {
        return None;
    };
    let mut names = BTreeMap::new();
    for each in databases {
        let fields = fields_of(Some(each));
        let Some(name) = fields.get("name").and_then(Json::as_str) else {
            continue;
        };
        let read = match fields.get("collections") {
            Some(Json::Array(collections)) => {
                Some(collections.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            }
            _ => None,
        };
        names.insert(name.to_owned(), read);
    }
    Some(names)
}

fn is_in_tree(query: &SavedQuery, tree: &TreeNames) -> bool {
    let Some(tree) = tree else {
        return true;
    };
    match tree.get(query.database()) {
        None => false,
        Some(None) => true,
        Some(Some(collections)) => collections.contains(query.collection()),
    }
}

fn is_for_connection(query: &SavedQuery, connection_name: &str) -> bool {
    match query {
        SavedQuery::Me(_) => true,
        SavedQuery::Folder(query) => query
            .connection
            .as_deref()
            .is_none_or(|named| js_trim(named).to_lowercase() == js_trim(connection_name).to_lowercase()),
    }
}

fn item_of(query: SavedQuery) -> ConnectionQueryItem {
    let place = match query {
        SavedQuery::Me(_) => text::show::ME,
        SavedQuery::Folder(_) => text::show::FOLDER,
    };
    ConnectionQueryItem {
        title: query.name().to_owned(),
        context: text::connection_list::context(&namespace_of(query.database(), query.collection()), place),
        line: query_line(query.query()),
        query,
    }
}

/// Whether Go to finds an item by the text typed: in its name, its description or the name of its collection.
#[must_use]
pub fn is_found(item: &ConnectionQueryItem, typed: &str) -> bool {
    let wanted = js_trim(typed).to_lowercase();
    [item.query.name(), item.query.description().unwrap_or(""), item.query.collection()]
        .iter()
        .any(|each| each.to_lowercase().contains(&wanted))
}

/// What a pin of a saved query holds: for a query for me, the query itself; for one in the folder, the path of its file
/// inside the queries folder, so that the pin follows the file and is gone with it.
#[must_use]
pub fn pin_of(query: &SavedQuery) -> Json {
    to_json(&pin_of_saved(query))
}

/// What a click on a pinned saved query starts `saved-query.run` with: the query it names, read from the list, so that
/// a query saved again runs as it is now; for one for me, the query the pin holds when it is no longer listed. `None`
/// for a pin of anything else.
#[must_use]
pub fn pin_run_args(connection: &str, pin: &Pin) -> Option<Json> {
    let Pin::SavedQuery { database, collection, name, place, file, query } = pin else {
        return None;
    };
    let mut saved = JsonObject::new();
    saved.insert("place".to_owned(), to_json(&place.unwrap_or(SavedQueryPlace::Me)));
    saved.insert("name".to_owned(), Json::from(name.as_str()));
    if let Some(file) = file {
        saved.insert("file".to_owned(), Json::from(file.as_str()));
    }
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(connection));
    args.insert("database".to_owned(), Json::from(database.as_str()));
    args.insert("collection".to_owned(), Json::from(collection.as_str()));
    args.insert("saved".to_owned(), Json::Object(saved));
    if let Some(query) = query {
        args.insert("query".to_owned(), query.clone());
    }
    Some(Json::Object(args))
}

/// What choosing an item, or its pin, starts `saved-query.run` with.
#[must_use]
pub fn run_args(connection: &str, query: &SavedQuery) -> Json {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(connection));
    args.insert("database".to_owned(), Json::from(query.database()));
    args.insert("collection".to_owned(), Json::from(query.collection()));
    args.insert("query".to_owned(), query_json(query.query()));
    args.insert("name".to_owned(), Json::from(query.name()));
    Json::Object(args)
}

/// Asks Datardo's data for the saved queries of `args.connection`, or of the current connection; `args.databases`, the
/// names the tree of the window last read, is handed on and comes back in the reply.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = fields_of(Some(args));
    let connection = match fields.get("connection") {
        Some(Json::String(named)) => named.clone(),
        _ => context.state.nav.current.as_ref().map(|current| current.as_str().to_owned()).unwrap_or_default(),
    };
    let folder = queries_folder_of(context, &connection).map_or(Json::Null, Json::from);
    let mut request = JsonObject::new();
    request.insert("connection".to_owned(), Json::from(connection));
    request.insert("queriesFolder".to_owned(), folder);
    if let Some(databases @ Json::Array(_)) = fields.get("databases") {
        request.insert("databases".to_owned(), databases.clone());
    }
    Ok(ReadStart::Request(ReadRequest::App { action: CONNECTION_LIST_ACTION.to_owned(), args: Json::Object(request) }))
}

/// The saved queries of the connection that Go to and **Pinned** may show, in order of name.
#[must_use]
pub fn connection_queries(replies: &[Reply]) -> ConnectionQueries {
    let reply = replies.first().map(Reply::to_json);
    let reply = fields_of(reply.as_ref());
    let connection_name = reply.get("connectionName").and_then(Json::as_str).unwrap_or("").to_owned();
    let folder = match reply.get("folder") {
        None | Some(Json::Null) => no_folder_queries(),
        Some(folder) => folder_queries_of(Some(folder), None),
    };
    let mine = list_of(reply.get("mine"), mine_of).into_iter().map(SavedQuery::Me);
    let tree = tree_names_of(reply.get("databases"));
    let files = folder
        .queries
        .into_iter()
        .map(SavedQuery::Folder)
        .filter(|each| is_for_connection(each, &connection_name) && is_in_tree(each, &tree));
    let items = saved_in_order(mine.chain(files).collect()).into_iter().map(item_of).collect();
    ConnectionQueries { connection_name, items }
}

/// The saved queries of the connection, as JSON ([`connection_queries`]).
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&connection_queries(replies)))
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "saved-query.connection-list", request, parse, after: None };
