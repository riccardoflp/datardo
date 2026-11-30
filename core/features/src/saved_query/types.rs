//! Ported from `src/features/saved-query/types.ts`
//! What the cards of the saved-query area share: a query or a pipeline as typed ([`QueryText`]), a saved query *for
//! me* or *in the folder*, a recent query, the collection they belong to, how they are read back from the arguments of
//! a feature and from what the main process answers, and the app steps and file steps that change them.
//!
//! The shapes kept in the data folder are mirrored by the storage of saved queries and of the state of a connection,
//! which may not use this module (R1.3); a unit test keeps them the same.
//!
//! The app actions the main process carries out for this area, with their arguments:
//!
//! - `saved-query.set-recent` `{ connection, database, collection, recent }`: the recent queries of the collection.
//! - `saved-query.set-mine` `{ connection, database, collection, queries }`: the saved queries for me of the
//!   collection.
//! - `saved-query.set-folder` `{ connection, queriesFolder }`: the queries folder of the connection.
//! - `saved-query.reveal` `{ queriesFolder, file }`: shows the file in the system's file manager.
//! - `saved-query.load` `{ connection, database, collection, tab?, query }`: puts the query in the collection tab,
//!   opening one when `tab` is absent and none is open.
//! - the reads `saved-query.list`, `saved-query.read-folder` and `saved-query.connection-list` (their modules).
//!
//! The file steps write, rename and delete files of the queries folder with the writer [`QUERY_FILE_WRITER`].

use super::text;
use crate::aggregate::types::place_of;
use crate::nav::pin::{is_same_pin, pin_text};
use datardo_shared::feature::{
    Answers, AppStep, Context, FileAction, FileContent, FileStep, NO_DANGER, Outcome, Plan, Platform, Undo, run,
};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, JsonObject, serialize_js_number, to_json};
use datardo_shared::state::nav::Pin;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use std::sync::LazyLock;

pub use crate::aggregate::types::Stage;
pub use datardo_shared::state::nav::SavedQueryPlace;

/// A find as typed in the query bar: its filter, sort and projection in mongosh syntax, and the collation and the
/// hint of **Options** (`query.find-options`), each written only when it is not empty, so that a find kept before
/// them reads the same.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FindText {
    /// The filter.
    pub filter: String,
    /// The sort.
    pub sort: String,
    /// The projection.
    pub projection: String,
    /// The collation; empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub collation: String,
    /// The hint: the name of an index or its keys; empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

impl FindText {
    /// A find of a filter, a sort and a projection, without a collation and a hint.
    #[must_use]
    pub fn new(filter: &str, sort: &str, projection: &str) -> Self {
        Self {
            filter: filter.to_owned(),
            sort: sort.to_owned(),
            projection: projection.to_owned(),
            collation: String::new(),
            hint: String::new(),
        }
    }

    /// The same find with this collation and this hint.
    #[must_use]
    pub fn with_options(self, collation: &str, hint: &str) -> Self {
        Self { collation: collation.to_owned(), hint: hint.to_owned(), ..self }
    }
}

/// A pipeline as the pipeline editor holds it: every stage, disabled ones included.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PipelineText {
    /// The stages.
    pub stages: Vec<Stage>,
}

/// A query or a pipeline, as typed (glossary, "query", "pipeline"): texts, never parsed here. Its JSON is
/// [`query_json`]'s; it is read back as [`read_query_text`] reads it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum QueryText {
    /// A find.
    Find(FindText),
    /// A pipeline.
    Pipeline(PipelineText),
}

impl<'de> Deserialize<'de> for QueryText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        read_query_text(Some(&value)).ok_or_else(|| serde::de::Error::custom("not a query or a pipeline"))
    }
}

/// The content of a saved query file (`saved-query.parse-file`, `saved-query.file-format`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct QueryFile {
    /// Its name.
    pub name: String,
    /// Its description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The name of the only connections it is listed on. Datardo never adds it and never removes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// Its database.
    pub database: String,
    /// Its collection.
    pub collection: String,
    /// The query.
    pub query: QueryText,
}

/// A saved query for me: kept in Datardo's data for one connection. Its JSON starts with `"place": "me"`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "place", rename = "me")]
pub struct MySavedQuery {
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
    pub query: QueryText,
    /// When it was saved, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
}

/// A saved query in the folder: a file of the connection's queries folder. Its JSON starts with `"place": "folder"`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "place", rename = "folder")]
pub struct FolderSavedQuery {
    /// Its name.
    pub name: String,
    /// Its description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The name of the only connections it is listed on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// Its database.
    pub database: String,
    /// Its collection.
    pub collection: String,
    /// The query.
    pub query: QueryText,
    /// Its path inside the queries folder, with `/`: `shop/orders/paid.json`.
    pub file: String,
}

impl FolderSavedQuery {
    /// The saved query of a file's content, at its path inside the queries folder.
    #[must_use]
    pub fn of(content: QueryFile, file: String) -> Self {
        Self {
            name: content.name,
            description: content.description,
            connection: content.connection,
            database: content.database,
            collection: content.collection,
            query: content.query,
            file,
        }
    }

    /// The content of its file.
    #[must_use]
    pub fn content(&self) -> QueryFile {
        QueryFile {
            name: self.name.clone(),
            description: self.description.clone(),
            connection: self.connection.clone(),
            database: self.database.clone(),
            collection: self.collection.clone(),
            query: self.query.clone(),
        }
    }
}

/// A saved query (glossary, "saved query"), told apart by its `place`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SavedQuery {
    /// For me.
    Me(MySavedQuery),
    /// In the folder.
    Folder(FolderSavedQuery),
}

impl SavedQuery {
    /// Where it is kept.
    #[must_use]
    pub fn place(&self) -> SavedQueryPlace {
        match self {
            Self::Me(_) => SavedQueryPlace::Me,
            Self::Folder(_) => SavedQueryPlace::Folder,
        }
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Me(query) => &query.name,
            Self::Folder(query) => &query.name,
        }
    }

    /// Its description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        match self {
            Self::Me(query) => query.description.as_deref(),
            Self::Folder(query) => query.description.as_deref(),
        }
    }

    /// Its database.
    #[must_use]
    pub fn database(&self) -> &str {
        match self {
            Self::Me(query) => &query.database,
            Self::Folder(query) => &query.database,
        }
    }

    /// Its collection.
    #[must_use]
    pub fn collection(&self) -> &str {
        match self {
            Self::Me(query) => &query.collection,
            Self::Folder(query) => &query.collection,
        }
    }

    /// The query.
    #[must_use]
    pub fn query(&self) -> &QueryText {
        match self {
            Self::Me(query) => &query.query,
            Self::Folder(query) => &query.query,
        }
    }
}

/// A recent query (glossary, "recent query"): a query or a pipeline that ran, and when it last ran.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RecentQuery {
    /// The query.
    pub query: QueryText,
    /// When it last ran, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
}

/// The collection a feature of this area works on, on a saved connection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionScope {
    /// The connection.
    pub connection: ConnectionId,
    /// Its name.
    pub connection_name: String,
    /// The queries folder of the connection, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queries_folder: Option<String>,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The collection tab it was started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<TabId>,
}

/// The writer of the main process that writes, renames and deletes the files of a queries folder.
pub const QUERY_FILE_WRITER: &str = "saved-query.file";

/// The fields of no object.
static NO_FIELDS: LazyLock<JsonObject> = LazyLock::new(JsonObject::new);

/// The fields of an object; empty for any other value, or none.
#[must_use]
pub fn fields_of(value: Option<&Json>) -> &JsonObject {
    match value {
        Some(Json::Object(fields)) => fields,
        _ => &NO_FIELDS,
    }
}

/// The arguments a feature was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn arguments_of(answers: &Answers) -> &JsonObject {
    fields_of(answers.get("args"))
}

/// A field that is a text, or `None`.
fn text_field<'a>(fields: &'a JsonObject, name: &str) -> Option<&'a str> {
    fields.get(name).and_then(Json::as_str)
}

fn text_of(fields: &JsonObject, name: &str) -> String {
    text_field(fields, name).unwrap_or("").to_owned()
}

fn stage_of(value: &Json) -> Option<Stage> {
    let fields = fields_of(Some(value));
    let name = text_field(fields, "name")?;
    let body = text_field(fields, "body")?;
    Some(Stage::new(name, body, fields.get("enabled") != Some(&Json::Bool(false))))
}

/// A query read back from JSON (the arguments of a feature, a reply of the main process); `None` if not one.
#[must_use]
pub fn read_query_text(value: Option<&Json>) -> Option<QueryText> {
    let fields = fields_of(value);
    let kind = text_field(fields, "kind");
    if kind == Some("find") {
        return Some(QueryText::Find(FindText {
            filter: text_of(fields, "filter"),
            sort: text_of(fields, "sort"),
            projection: text_of(fields, "projection"),
            collation: text_of(fields, "collation"),
            hint: text_of(fields, "hint"),
        }));
    }
    let (Some("pipeline"), Some(Json::Array(stages))) = (kind, fields.get("stages")) else {
        return None;
    };
    let stages = stages.iter().map(stage_of).collect::<Option<Vec<_>>>()?;
    Some(QueryText::Pipeline(PipelineText { stages }))
}

/// A query as JSON, for the arguments of a step.
#[must_use]
pub fn query_json(query: &QueryText) -> Json {
    to_json(query)
}

/// A query as it is kept (`saved-query.recent`, `saved-query.save`): a find's texts, its collation and its hint
/// included, without the spaces around them;
/// a pipeline's stages with their names trimmed, their bodies as typed and whether they are enabled.
#[must_use]
pub fn kept_query(query: &QueryText) -> QueryText {
    match query {
        QueryText::Find(find) => QueryText::Find(
            FindText::new(js_trim(&find.filter), js_trim(&find.sort), js_trim(&find.projection))
                .with_options(js_trim(&find.collation), js_trim(&find.hint)),
        ),
        QueryText::Pipeline(pipeline) => QueryText::Pipeline(PipelineText {
            stages: pipeline
                .stages
                .iter()
                .map(|stage| Stage { name: js_trim(&stage.name).to_owned(), ..stage.clone() })
                .collect(),
        }),
    }
}

/// Whether a find has nothing typed: its filter, sort, projection, collation and hint are all empty.
#[must_use]
pub fn is_empty_find(query: &FindText) -> bool {
    [&query.filter, &query.sort, &query.projection, &query.collation, &query.hint]
        .iter()
        .all(|text| js_trim(text).is_empty())
}

/// A saved query for me as JSON, for the arguments of `saved-query.set-mine` (without its place).
#[must_use]
pub fn mine_json(query: &MySavedQuery) -> Json {
    let mut fields = JsonObject::new();
    fields.insert("name".to_owned(), Json::from(query.name.as_str()));
    if let Some(description) = &query.description {
        fields.insert("description".to_owned(), Json::from(description.as_str()));
    }
    fields.insert("database".to_owned(), Json::from(query.database.as_str()));
    fields.insert("collection".to_owned(), Json::from(query.collection.as_str()));
    fields.insert("query".to_owned(), query_json(&query.query));
    fields.insert("at".to_owned(), datardo_shared::json::js_number(query.at));
    Json::Object(fields)
}

/// The app step that sets the saved queries for me of a collection: `queries` is the whole list after the change.
#[must_use]
pub fn mine_step(scope: &CollectionScope, queries: &[MySavedQuery], step_text: String) -> AppStep {
    let mut args = scope_json(scope);
    args.insert("queries".to_owned(), Json::Array(queries.iter().map(mine_json).collect()));
    app_step("saved-query.set-mine", Json::Object(args), step_text)
}

/// The saved queries for me among those of a collection.
#[must_use]
pub fn mine_in(saved: &[SavedQuery]) -> Vec<MySavedQuery> {
    saved
        .iter()
        .filter_map(|each| match each {
            SavedQuery::Me(query) => Some(query.clone()),
            SavedQuery::Folder(_) => None,
        })
        .collect()
}

/// A recent query as JSON, for the arguments of `saved-query.set-recent`.
#[must_use]
pub fn recent_json(recent: &RecentQuery) -> Json {
    json!({ "query": query_json(&recent.query), "at": datardo_shared::json::js_number(recent.at) })
}

/// The scope of a collection of a saved connection, with its name and queries folder.
#[must_use]
pub fn scope_in(
    context: &Context,
    connection: &str,
    database: &str,
    collection: &str,
    tab: Option<TabId>,
) -> Option<CollectionScope> {
    let saved = context.state.connections.saved.iter().find(|each| each.saved.id.as_str() == connection)?;
    let folder = saved.saved.queries_folder.as_deref().map(js_trim);
    Some(CollectionScope {
        connection: saved.saved.id.clone(),
        connection_name: saved.saved.name.clone(),
        queries_folder: folder.filter(|folder| !folder.is_empty()).map(str::to_owned),
        database: database.to_owned(),
        collection: collection.to_owned(),
        tab,
    })
}

/// The collection a feature works on: `args.connection`, `args.database` and `args.collection` when they are given
/// (Go to, a pin, a tool of the MCP server), else the collection tab named by `args.tab` or active, else the target.
#[must_use]
pub fn scope_of(context: &Context, answers: &Answers) -> Option<CollectionScope> {
    let args = arguments_of(answers);
    let named = text_field(args, "tab").map(TabId::from);
    if let (Some(connection), Some(database), Some(collection)) =
        (text_field(args, "connection"), text_field(args, "database"), text_field(args, "collection"))
    {
        return scope_in(context, connection, database, collection, named);
    }
    let place = place_of(context, answers)?;
    scope_in(context, place.connection.as_str(), &place.database, &place.collection, place.tab)
}

/// The collection's arguments of an app step or a read: its connection, database and collection.
#[must_use]
pub fn scope_json(scope: &CollectionScope) -> JsonObject {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(scope.connection.as_str()));
    args.insert("database".to_owned(), Json::from(scope.database.as_str()));
    args.insert("collection".to_owned(), Json::from(scope.collection.as_str()));
    args
}

/// `Local / shop / orders`, as the steps of the recent queries write the collection.
#[must_use]
pub fn scope_path(scope: &CollectionScope) -> String {
    format!("{} / {} / {}", scope.connection_name, scope.database, scope.collection)
}

/// `shop.orders`.
#[must_use]
pub fn namespace_of(database: &str, collection: &str) -> String {
    format!("{database}.{collection}")
}

/// The full path of a file of the queries folder, with the separator of the platform: what the steps show.
#[must_use]
pub fn full_path(queries_folder: &str, file: &str, platform: Platform) -> String {
    let separator = if platform == Platform::Windows { "\\" } else { "/" };
    let folder = queries_folder.trim_end_matches(['\\', '/']);
    format!("{folder}{separator}{}", file.split('/').collect::<Vec<_>>().join(separator))
}

/// An app step: the action the main process carries out, its arguments, and its text as the Log writes it.
#[must_use]
pub fn app_step(action: &str, args: Json, text: String) -> AppStep {
    AppStep { text, on_failure: None, group: None, action: action.to_owned(), args }
}

/// A file step on a file of the queries folder, carried out by [`QUERY_FILE_WRITER`]; `more` is added to the
/// arguments of the writer.
#[must_use]
pub fn file_step(
    action: FileAction,
    queries_folder: &str,
    file: &str,
    platform: Platform,
    text: String,
    more: JsonObject,
) -> FileStep {
    let mut args = JsonObject::new();
    args.insert("queriesFolder".to_owned(), Json::from(queries_folder));
    args.insert("file".to_owned(), Json::from(file));
    for (key, value) in more {
        args.insert(key, value);
    }
    FileStep {
        text,
        on_failure: None,
        group: None,
        action,
        path: full_path(queries_folder, file, platform),
        content: Some(FileContent { writer: QUERY_FILE_WRITER.to_owned(), args: Json::Object(args) }),
    }
}

/// A plan with nothing to do: the query is already as the feature would leave it, or is gone.
#[must_use]
pub fn nothing_to_do(title: &str, cannot: &str) -> Outcome {
    run(Plan {
        title: title.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: cannot.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// Which saved query a feature was started on: `args.saved`, `{ place, name, file? }`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SavedQueryRef {
    /// Where it is kept.
    pub place: SavedQueryPlace,
    /// Its name.
    pub name: String,
    /// Its file, for one in the folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// The saved query `args.saved` names.
#[must_use]
pub fn saved_ref_of(answers: &Answers) -> Option<SavedQueryRef> {
    let saved = fields_of(arguments_of(answers).get("saved"));
    let place = match text_field(saved, "place") {
        Some("me") => SavedQueryPlace::Me,
        Some("folder") => SavedQueryPlace::Folder,
        _ => return None,
    };
    let name = text_field(saved, "name")?;
    Some(SavedQueryRef { place, name: name.to_owned(), file: text_field(saved, "file").map(str::to_owned) })
}

/// The pin of a saved query (`nav.pin`, `saved-query.connection-list`): for one for me, its name and the query
/// itself; for one in the folder, the path of its file inside the queries folder, so that the pin follows the file.
/// Always a [`Pin::SavedQuery`].
#[must_use]
pub fn pin_of_saved(query: &SavedQuery) -> Pin {
    let (file, pinned) = match query {
        SavedQuery::Me(query) => (None, Some(query_json(&query.query))),
        SavedQuery::Folder(query) => (Some(query.file.clone()), None),
    };
    Pin::SavedQuery {
        database: query.database().to_owned(),
        collection: query.collection().to_owned(),
        name: query.name().to_owned(),
        place: Some(query.place()),
        file,
        query: pinned,
    }
}

/// The step that makes the pin of a saved query follow it, renamed or moved (`to`), or go with it (`to` absent);
/// none when the query is not pinned on its connection.
#[must_use]
pub fn pin_steps(
    context: &Context,
    scope: &CollectionScope,
    from: &SavedQuery,
    to: Option<&SavedQuery>,
) -> Vec<AppStep> {
    let before = pin_of_saved(from);
    let pinned = context
        .state
        .nav
        .pins
        .get(scope.connection.as_str())
        .is_some_and(|pins| pins.iter().any(|each| is_same_pin(each, &before)));
    if !pinned {
        return Vec::new();
    }
    let after = to.map(pin_of_saved);
    let words = match &after {
        None => text::pin::remove(&pin_text(&before), &scope.connection_name),
        Some(after) => text::pin::follow(&pin_text(after), &pin_text(&before), &scope.connection_name),
    };
    let args = json!({
        "connection": scope.connection.as_str(),
        "from": to_json(&before),
        "to": after.as_ref().map_or(Json::Null, to_json),
    });
    vec![app_step("saved-query.set-pin", args, words)]
}

/// The saved query of a list that a reference names: for me by its name, in the folder by its file.
#[must_use]
pub fn find_saved<'a>(saved: &'a [SavedQuery], reference: &SavedQueryRef) -> Option<&'a SavedQuery> {
    saved.iter().find(|each| match (reference.place, each) {
        (SavedQueryPlace::Me, SavedQuery::Me(query)) => query.name == reference.name,
        (SavedQueryPlace::Folder, SavedQuery::Folder(query)) => Some(query.file.as_str()) == reference.file.as_deref(),
        _ => false,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_types {
        use super::super::*;
        use crate::saved_query::testing::{find, in_folder, mine, pipeline};

        #[test]
        fn writes_a_saved_query_with_its_place_first_and_reads_it_back() {
            let folder = SavedQuery::Folder(in_folder("Paid", "paid.json", find("{}", "", "")));
            let written = to_json(&folder);
            assert_eq!(
                written,
                json!({
                    "place": "folder",
                    "name": "Paid",
                    "database": "shop",
                    "collection": "orders",
                    "query": { "kind": "find", "filter": "{}", "sort": "", "projection": "" },
                    "file": "shop/orders/paid.json",
                })
            );
            assert_eq!(serde_json::to_string(&folder).unwrap().matches("\"place\"").count(), 1);
            assert_eq!(serde_json::from_value::<SavedQuery>(written).unwrap(), folder);
            let me = SavedQuery::Me(mine("Mine", pipeline(&[("$match", "{}", true)])));
            let written = to_json(&me);
            assert_eq!(written["place"], "me");
            assert_eq!(written.as_object().unwrap().keys().next().map(String::as_str), Some("place"));
            assert_eq!(serde_json::from_value::<SavedQuery>(written).unwrap(), me);
        }
    }
}
