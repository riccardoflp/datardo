//! Ported from `src/features/saved-query/list.ts`
//! Feature: saved-query.list
//!
//! The saved and the recent queries of one collection of one connection, as the queries list shows them and as the
//! tool `list_saved_queries` of the MCP server gives them. The main process answers the app read `saved-query.list`
//! with `{ connectionName, mine, recent, folder }`: the saved queries for me of the collection and its recent queries,
//! from Datardo's data, and the reading of the connection's queries folder (`saved-query.read-folder`), or `null` when
//! it has none. This module keeps the files of this collection and of this connection, and puts everything in order.

use super::read_folder::{SkippedFile, folder_queries_of, no_folder_queries, queries_folder_of};
use super::show::query_line;
use super::text;
use super::types::{FolderSavedQuery, MySavedQuery, RecentQuery, SavedQuery, fields_of, namespace_of, read_query_text};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::js::{folded_character, is_mark, js_trim, locale_compare};
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cmp::Ordering;

/// The app read that the main process answers with the queries of a collection.
pub const LIST_ACTION: &str = "saved-query.list";

/// How many recent queries a collection keeps (Mongoster's `MAX_RECENT`).
pub const RECENT_KEPT: usize = 50;

/// The saved and recent queries of a collection, as the queries list shows them.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionQueries {
    /// The name of the connection.
    pub connection_name: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The connection's queries folder, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queries_folder: Option<String>,
    /// In order of name, then the files for this connection, the other files, the one for me.
    pub saved: Vec<SavedQuery>,
    /// Newest first, at most [`RECENT_KEPT`].
    pub recent: Vec<RecentQuery>,
    /// Every file of the queries folder: the paths a new file must not take (`saved-query.file-path`).
    pub files: Vec<String>,
    /// The files of the folder that could not be read.
    pub skipped: Vec<SkippedFile>,
}

/// The collection of a connection a file of the folder may be listed on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CollectionWhere<'a> {
    /// The name of the connection.
    pub connection_name: &'a str,
    /// The database.
    pub database: &'a str,
    /// The collection.
    pub collection: &'a str,
}

/// `text.trim().toLowerCase()`.
fn trimmed_lower(text: &str) -> String {
    js_trim(text).to_lowercase()
}

/// Whether a file of the folder is listed on a collection of a connection (Mongoster's `matchesCollection`).
#[must_use]
pub fn matches_collection(query: &FolderSavedQuery, place: CollectionWhere<'_>) -> bool {
    query.database == place.database
        && query.collection == place.collection
        && query.connection.as_deref().is_none_or(|named| trimmed_lower(named) == trimmed_lower(place.connection_name))
}

fn rank(query: &SavedQuery) -> u8 {
    match query {
        SavedQuery::Me(_) => 2,
        SavedQuery::Folder(query) => u8::from(query.connection.is_none()),
    }
}

/// What is compared of a text at the level of `sensitivity: 'base'` with `numeric: true`: each character without its
/// accents and its case, and each run of ASCII digits as one number.
enum BasePart {
    /// A character, folded.
    Character(char),
    /// A run of digits without its leading zeros.
    Number(String),
}

fn base_parts(text: &str) -> Vec<BasePart> {
    let folded: String = text
        .chars()
        .filter(|character| !matches!(u32::from(*character), 0..=8 | 14..=31 | 127) && !is_mark(*character))
        .map(folded_character)
        .collect();
    let mut parts = Vec::new();
    let mut digits = String::new();
    for character in folded.chars() {
        if character.is_ascii_digit() {
            digits.push(character);
            continue;
        }
        if !digits.is_empty() {
            parts.push(BasePart::Number(digits.trim_start_matches('0').to_owned()));
            digits.clear();
        }
        parts.push(BasePart::Character(character));
    }
    if !digits.is_empty() {
        parts.push(BasePart::Number(digits.trim_start_matches('0').to_owned()));
    }
    parts
}

fn compare_parts(one: &BasePart, other: &BasePart) -> Ordering {
    let text = |character: &char| character.to_string();
    match (one, other) {
        (BasePart::Number(one), BasePart::Number(other)) => one.len().cmp(&other.len()).then_with(|| one.cmp(other)),
        // A number sorts where its digits do among the other characters.
        (BasePart::Number(_), BasePart::Character(character)) => locale_compare("0", &text(character)),
        (BasePart::Character(character), BasePart::Number(_)) => locale_compare(&text(character), "0"),
        (BasePart::Character(one), BasePart::Character(other)) => locale_compare(&text(one), &text(other)),
    }
}

/// An approximation of `first.localeCompare(second, 'en', { sensitivity: 'base', numeric: true })`, from the
/// collation of [`locale_compare`], as `home.connections` has it: without regard to accents and case, the numbers
/// read as numbers (`Paid 2` before `Paid 10`). `datardo_shared::js` has no such comparison yet.
fn base_numeric_compare(first: &str, second: &str) -> Ordering {
    let (first, second) = (base_parts(first), base_parts(second));
    first
        .iter()
        .zip(second.iter())
        .map(|(one, other)| compare_parts(one, other))
        .find(|order| order.is_ne())
        .unwrap_or_else(|| first.len().cmp(&second.len()))
}

fn file_of(query: &SavedQuery) -> &str {
    match query {
        SavedQuery::Folder(query) => &query.file,
        SavedQuery::Me(_) => "",
    }
}

/// The saved queries in order of name, ignoring case and reading numbers as numbers; with the same name, first a file
/// that names the connection, then a file that names none, then the one for me; two files by their path.
#[must_use]
pub fn saved_in_order(saved: Vec<SavedQuery>) -> Vec<SavedQuery> {
    let mut saved = saved;
    saved.sort_by(|first, second| {
        base_numeric_compare(first.name(), second.name())
            .then_with(|| rank(first).cmp(&rank(second)))
            .then_with(|| locale_compare(file_of(first), file_of(second)))
    });
    saved
}

/// A saved query for me read back from what the main process gave; `None` when it is not one.
#[must_use]
pub fn mine_of(value: &Json) -> Option<MySavedQuery> {
    let fields = fields_of(Some(value));
    let text = |name: &str| fields.get(name).and_then(Json::as_str).map(str::to_owned);
    let query = read_query_text(fields.get("query"));
    let (Some(name), Some(database), Some(collection), Some(query)) =
        (text("name"), text("database"), text("collection"), query)
    else {
        return None;
    };
    Some(MySavedQuery {
        name,
        description: text("description").filter(|description| !description.is_empty()),
        database,
        collection,
        query,
        at: fields.get("at").and_then(Json::as_f64).unwrap_or(0.0),
    })
}

/// A recent query read back from what the main process gave; `None` when it is not one.
#[must_use]
pub fn recent_of(value: &Json) -> Option<RecentQuery> {
    let fields = fields_of(Some(value));
    let query = read_query_text(fields.get("query"))?;
    let at = fields.get("at").and_then(Json::as_f64)?;
    Some(RecentQuery { query, at })
}

/// The items of a list that can be read, when it is one.
pub(crate) fn list_of<T>(value: Option<&Json>, read: impl Fn(&Json) -> Option<T>) -> Vec<T> {
    match value {
        Some(Json::Array(items)) => items.iter().filter_map(read).collect(),
        _ => Vec::new(),
    }
}

fn text_arg(args: &Json, name: &str) -> String {
    fields_of(Some(args)).get(name).and_then(Json::as_str).unwrap_or("").to_owned()
}

/// Asks Datardo's data for the queries of the collection `args` names: `{ connection, database, collection }`.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = text_arg(args, "connection");
    let folder = queries_folder_of(context, &connection);
    Ok(ReadStart::Request(ReadRequest::App {
        action: LIST_ACTION.to_owned(),
        args: json!({
            "connection": connection,
            "database": text_arg(args, "database"),
            "collection": text_arg(args, "collection"),
            "queriesFolder": folder,
        }),
    }))
}

/// The queries of the collection, from the reply of the main process.
#[must_use]
pub fn collection_queries(replies: &[Reply], args: &Json) -> CollectionQueries {
    let reply = replies.first().map(Reply::to_json);
    let reply = fields_of(reply.as_ref());
    let database = text_arg(args, "database");
    let collection = text_arg(args, "collection");
    let connection_name = reply.get("connectionName").and_then(Json::as_str).unwrap_or("").to_owned();
    let place = CollectionWhere { connection_name: &connection_name, database: &database, collection: &collection };
    let folder = match reply.get("folder") {
        None | Some(Json::Null) => no_folder_queries(),
        Some(folder) => folder_queries_of(Some(folder), None),
    };
    let mine = list_of(reply.get("mine"), mine_of)
        .into_iter()
        .filter(|each| each.database == database && each.collection == collection)
        .map(SavedQuery::Me);
    let files = folder.queries.iter().filter(|each| matches_collection(each, place)).cloned().map(SavedQuery::Folder);
    let mut recent = list_of(reply.get("recent"), recent_of);
    recent.sort_by(|first, second| second.at.partial_cmp(&first.at).unwrap_or(Ordering::Equal));
    recent.truncate(RECENT_KEPT);
    CollectionQueries {
        saved: saved_in_order(mine.chain(files).collect()),
        connection_name,
        database,
        collection,
        queries_folder: folder.folder,
        recent,
        files: folder.files,
        skipped: folder.skipped,
    }
}

/// The queries of the collection, as JSON ([`collection_queries`]).
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&collection_queries(replies, args)))
}

/// The list as the tool `list_saved_queries` gives it: one line for each query, or a sentence when there are none.
#[must_use]
pub fn list_text(queries: &CollectionQueries) -> String {
    let namespace = namespace_of(&queries.database, &queries.collection);
    if queries.saved.is_empty() && queries.recent.is_empty() {
        return text::list::none(&namespace, &queries.connection_name);
    }
    let mut lines = Vec::new();
    if !queries.saved.is_empty() {
        lines.push(format!("{}:", text::show::SAVED));
        for each in &queries.saved {
            let place = match each {
                SavedQuery::Me(_) => text::show::ME,
                SavedQuery::Folder(_) => text::show::FOLDER,
            };
            lines.push(format!("- {} ({place}): {}", each.name(), query_line(each.query())));
        }
    }
    if !queries.recent.is_empty() {
        lines.push(format!("{}:", text::show::RECENT));
        lines.extend(queries.recent.iter().map(|each| format!("- {}", query_line(&each.query))));
    }
    lines.join("\n")
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "saved-query.list", request, parse, after: None };
