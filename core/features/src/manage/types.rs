//! Ported from `src/features/manage/types.ts`
//! What the features of the manage area share: the connection, database and collection a feature was started on, what
//! the user typed in mongosh syntax, the lists to pick from when Go to started a feature without them, the steps sent
//! to MongoDB, and the editor's text of a definition.

use super::text;
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::mongosh::parse::value_of;
use crate::nav::types::start_args;
use crate::runner::step_text::{StepToWrite, step_text};
use crate::schema::types::wrapper_key;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{Answers, Context, Decided, EngineStep, Failure, Outcome, ask, need_read};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_entries, js_keys, js_trim, json_quoted, string_of};
use datardo_shared::json::{Json, JsonObject, json_bytes};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::tabs::{Tab, TabShows, active_tab_of, connection_of_shows};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::ops::Deref;

/// A document of JSON: an object that is not an array.
pub type JsonDocument = JsonObject;

/// The document a value is, when it is a document of JSON (not an array, not bytes).
#[must_use]
pub fn as_document(value: Option<&Json>) -> Option<&JsonDocument> {
    match value {
        Some(object @ Json::Object(fields)) if json_bytes(object).is_none() => Some(fields),
        _ => None,
    }
}

/// Whether a value is a document of JSON (not an array, not bytes).
#[must_use]
pub fn is_document(value: Option<&Json>) -> bool {
    as_document(value).is_some()
}

/// Whether a value typed is an object: a document that is not a value of a BSON type (`{ $numberInt: "5" }`).
#[must_use]
pub fn is_object_value(value: Option<&Json>) -> bool {
    is_document(value) && wrapper_key(value).is_none()
}

/// The object a value typed is, when it is one (see [`is_object_value`]).
#[must_use]
pub fn object_value(value: Option<&Json>) -> Option<&JsonDocument> {
    if wrapper_key(value).is_some() { None } else { as_document(value) }
}

/// Text the user typed in mongosh syntax, as `query.parse` reads it in the caller: nothing typed, a value, or the parse
/// error.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ParsedText {
    /// Nothing typed.
    Empty,
    /// A value.
    Value {
        /// The value read.
        value: Json,
    },
    /// The parse error.
    Invalid {
        /// Its message.
        message: String,
    },
}

/// An answer that should hold text the user typed, as [`ParsedText`]. A form, a dialog and the editors of the
/// Definition and Validation sections answer with the text itself, read here in mongosh syntax with the reader the
/// document area uses, so that `NumberLong(5)` or `ISODate("…")` keep their types; an answer already read is taken as
/// it is. `makers` gives `ObjectId()` and `ISODate()` without arguments the time of the context.
pub fn parsed_answer(answer: Option<&Json>, makers: &mut Makers<'_>) -> ParsedText {
    if let Some(Json::String(typed)) = answer {
        return if js_trim(typed).is_empty() { ParsedText::Empty } else { read_mongosh(typed, makers) };
    }
    if let Some(read) = as_document(answer) {
        match read.get("kind").and_then(Json::as_str) {
            Some("empty") => return ParsedText::Empty,
            // A value read without its value is `undefined`, which no feature takes as an object, as `null`.
            Some("value") => return ParsedText::Value { value: read.get("value").cloned().unwrap_or(Json::Null) },
            Some("invalid") => return ParsedText::Invalid { message: string_of(read.get("message")) },
            _ => {}
        }
    }
    match answer {
        None => ParsedText::Empty,
        Some(value) => ParsedText::Value { value: value.clone() },
    }
}

fn read_mongosh(typed: &str, makers: &mut Makers<'_>) -> ParsedText {
    match value_of(typed, makers) {
        Ok(value) => ParsedText::Value { value },
        Err(error) => ParsedText::Invalid { message: error.message },
    }
}

/// A text answer without the spaces around it; `None` while it was not answered.
#[must_use]
pub fn trimmed_answer(answers: &Answers, key: &str) -> Option<String> {
    answers.get(key).and_then(Json::as_str).map(|answer| js_trim(answer).to_owned())
}

/// Where a feature of this area was started: a connection, and the database and collection when known.
#[derive(Clone, PartialEq, Debug)]
pub struct ManagePlace {
    /// The connection.
    pub connection: ConnectionView,
    /// The database, when known.
    pub database: Option<String>,
    /// The collection, when known.
    pub collection: Option<String>,
    /// Whether the collection is known to be a view; `None` when nothing says.
    pub view: Option<bool>,
    /// The tab that shows the collection, when one is open.
    pub tab: Option<Tab>,
    /// The arguments the feature was started with.
    pub args: JsonObject,
}

fn text_of(value: Option<&Json>) -> Option<&str> {
    value.and_then(Json::as_str).filter(|text| !text.is_empty())
}

fn connection_id_of<'a>(context: &'a Context, args: &'a JsonObject, tab: Option<&'a Tab>) -> Option<&'a str> {
    let on_target = context.target.connection().map(ConnectionId::as_str);
    let shown = tab.and_then(|tab| connection_of_shows(&tab.shows)).map(ConnectionId::as_str);
    text_of(args.get("connection"))
        .or(on_target)
        .or(shown)
        .or_else(|| context.state.nav.current.as_ref().map(ConnectionId::as_str))
}

fn database_of_tab(tab: Option<&Tab>) -> Option<&str> {
    match &tab?.shows {
        TabShows::Collection { database, .. } | TabShows::Document { database, .. } => Some(database),
        TabShows::Page { database, .. } => database.as_deref(),
        _ => None,
    }
}

fn collection_tab<'a>(
    context: &'a Context,
    database: Option<&str>,
    collection: &str,
    id: &ConnectionId,
) -> Option<&'a Tab> {
    context.state.tabs.tabs.iter().find(|tab| {
        matches!(
            &tab.shows,
            TabShows::Collection { connection, database: shown, collection: named, .. }
                if connection == id && Some(shown.as_str()) == database && named == collection
        )
    })
}

/// Whether the collection is a view, when something says: its open tab, or the list of `tree.list-collections` read
/// under `collections` it was picked from.
fn view_of(open: Option<&Tab>, answers: &Answers, collection: Option<&str>) -> Option<bool> {
    if let Some(TabShows::Collection { view, .. }) = open.map(|tab| &tab.shows) {
        return Some(*view == Some(true));
    }
    let kind = collection.and_then(|collection| kind_of_entry(answers, "collections", collection));
    kind.map(|kind| kind == "view")
}

/// The place a feature was started on: its arguments (`{ connection, database, collection, view? }`), what was picked
/// from a list since (`database`, `collection`), the target, then the active tab of the same connection (Go to), then
/// the current connection. `None` when no saved connection is known.
#[must_use]
pub fn place_of(context: &Context, answers: &Answers) -> Option<ManagePlace> {
    let args = start_args(answers);
    let active = active_tab_of(&context.state.tabs);
    let id = connection_id_of(context, &args, active)?;
    let connection = context.state.connections.saved.iter().find(|each| each.saved.id.as_str() == id)?;
    let target = &context.target;
    let same_tab = active.is_some_and(|active| connection_of_shows(&active.shows) == Some(&connection.saved.id));
    let tab = if same_tab { active } else { None };
    let on_target_database = match target {
        Target::Database { database, .. } | Target::Collection { database, .. } => Some(database.as_str()),
        _ => None,
    };
    let database = text_of(args.get("database"))
        .or_else(|| text_of(answers.get("database")))
        .or(on_target_database)
        .or_else(|| database_of_tab(tab))
        .map(str::to_owned);
    let shown = tab.and_then(|tab| match &tab.shows {
        TabShows::Collection { database: shown, collection, .. } if Some(shown) == database.as_ref() => {
            Some(collection.as_str())
        }
        _ => None,
    });
    let on_target_collection = match target {
        Target::Collection { collection, .. } => Some(collection.as_str()),
        _ => None,
    };
    let collection = text_of(args.get("collection"))
        .or_else(|| text_of(answers.get("collection")))
        .or(on_target_collection)
        .or(shown)
        .map(str::to_owned);
    let open = collection
        .as_deref()
        .and_then(|collection| collection_tab(context, database.as_deref(), collection, &connection.saved.id));
    let view = match args.get("view") {
        Some(Json::Bool(view)) => Some(*view),
        _ => view_of(open, answers, collection.as_deref()),
    };
    Some(ManagePlace { connection: connection.clone(), database, collection, view, tab: open.cloned(), args })
}

/// The names the reads give: a database of `tree.list-databases`, an entry of `tree.list-collections`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Named {
    /// The name.
    pub name: String,
    /// The kind of an entry: `collection`, `view`, `timeseries`.
    pub kind: Option<String>,
    /// Whether it is a system collection.
    pub system: Option<bool>,
}

fn names_of(value: Option<&Json>) -> Vec<Named> {
    let list = match as_document(value) {
        Some(listed) if listed.get("entries").is_some_and(Json::is_array) => listed.get("entries"),
        _ => value,
    };
    let Some(Json::Array(list)) = list else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|each| {
            let each = as_document(Some(each))?;
            let name = each.get("name")?.as_str()?;
            Some(Named {
                name: name.to_owned(),
                kind: each.get("kind").and_then(Json::as_str).map(str::to_owned),
                system: each.get("system").and_then(Json::as_bool),
            })
        })
        .collect()
}

/// The names of the databases `tree.list-databases` read, under `key`.
#[must_use]
pub fn database_names(answers: &Answers, key: &str) -> Vec<String> {
    names_of(answers.get(key)).into_iter().map(|each| each.name).collect()
}

/// What `tree.list-collections` read under `key`: the entries that are not `system.*`, with their kinds.
#[must_use]
pub fn collection_entries(answers: &Answers, key: &str) -> Vec<Named> {
    names_of(answers.get(key))
        .into_iter()
        .filter(|each| each.system != Some(true) && !each.name.starts_with("system."))
        .collect()
}

/// Whether `tree.list-collections` was read under `key`.
#[must_use]
pub fn was_listed(answers: &Answers, key: &str) -> bool {
    as_document(answers.get(key)).is_some_and(|listed| listed.get("entries").is_some_and(Json::is_array))
}

/// The read of the names of the databases of a connection, under `databases`.
#[must_use]
pub fn databases_need(place: &ManagePlace) -> Outcome {
    need_read("databases", "tree.list-databases", json!({ "connection": place.connection.saved.id }))
}

/// The read of the collections and views of the place's database, under `key` (`collections` in the TypeScript's
/// default).
#[must_use]
pub fn collections_need(place: &ManagePlace, key: &str) -> Outcome {
    let database = place.database.as_deref().unwrap_or("");
    need_read(key, "tree.list-collections", json!({ "connection": place.connection.saved.id, "database": database }))
}

fn choice(name: &str) -> Choice {
    Choice { value: name.to_owned(), label: name.to_owned(), description: None, color: None, element: None }
}

fn pick_question(title: &str, key: &str, label: &str, names: &[String]) -> Outcome {
    ask(Question {
        title: title.to_owned(),
        text: None,
        button: text::pick::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: key.to_owned(),
            label: label.to_owned(),
            choices: names.iter().map(|name| choice(name)).collect(),
            default: None,
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// What Go to asks when it started a feature without a database: the databases are read, then picked from, under
/// `database`. `None` once the database is known.
#[must_use]
pub fn pick_database(place: &ManagePlace, answers: &Answers, title: &str) -> Option<Outcome> {
    if place.database.is_some() {
        return None;
    }
    if !answers.contains_key("databases") {
        return Some(databases_need(place));
    }
    let names = database_names(answers, "databases");
    Some(pick_question(title, "database", text::pick::DATABASE, &names))
}

/// What Go to asks when it started a feature without a collection: the database first ([`pick_database`]), then its
/// collections of the `kinds` given are read and picked from, under `collection`. `None` once it is known.
#[must_use]
pub fn pick_collection(place: &ManagePlace, answers: &Answers, title: &str, kinds: &[&str]) -> Option<Outcome> {
    let database = pick_database(place, answers, title);
    if database.is_some() || place.collection.is_some() {
        return database;
    }
    if !answers.contains_key("collections") {
        return Some(collections_need(place, "collections"));
    }
    let names: Vec<String> = collection_entries(answers, "collections")
        .into_iter()
        .filter(|entry| kinds.contains(&entry.kind.as_deref().unwrap_or("collection")))
        .map(|entry| entry.name)
        .collect();
    Some(pick_question(title, "collection", text::pick::COLLECTION, &names))
}

/// A place whose database and collection are known; the rest of the place is reached through it.
#[derive(Clone, PartialEq, Debug)]
pub struct KnownPlace {
    /// The place, with its database and collection.
    pub place: ManagePlace,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

impl Deref for KnownPlace {
    type Target = ManagePlace;

    fn deref(&self) -> &ManagePlace {
        &self.place
    }
}

/// The place with its database and collection, once [`pick_collection`] has nothing more to ask.
pub fn known_place(place: ManagePlace) -> Decided<KnownPlace> {
    match (place.database.clone(), place.collection.clone()) {
        (Some(database), Some(collection)) => Ok(KnownPlace { place, database, collection }),
        _ => Err(Failure::new("The database and the collection are picked first.")),
    }
}

/// The kind of a collection `tree.list-collections` read, by name; `None` when it is not listed.
#[must_use]
pub fn kind_of_entry(answers: &Answers, key: &str, name: &str) -> Option<String> {
    let entry = collection_entries(answers, key).into_iter().find(|each| each.name == name)?;
    Some(entry.kind.unwrap_or_else(|| "collection".to_owned()))
}

/// `shop.orders`.
#[must_use]
pub fn namespace_of(database: &str, collection: &str) -> String {
    format!("{database}.{collection}")
}

/// A request to a database, or to a collection of it.
#[must_use]
pub fn mongo_request(database: &str, collection: Option<&str>, method: &str, args: Vec<Json>) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: collection.map(str::to_owned),
        method: method.to_owned(),
        arguments: args,
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// A step that changes the deployment, with its text as `runner.step-text` writes it against `target`: a database
/// target writes `db.…`, a connection target `db.getSiblingDB("shop").…`.
#[must_use]
pub fn write_step(place: &ManagePlace, request: MongoRequest, target: &Target) -> EngineStep {
    let request = EngineRequest::Mongodb(request);
    let text = step_text(StepToWrite::Engine(&request), Some(target));
    EngineStep {
        text,
        on_failure: None,
        group: None,
        connection: place.connection.saved.id.clone(),
        request,
        writes: true,
        fed: None,
    }
}

/// The target that writes a request to `database` as `db.…`.
#[must_use]
pub fn database_target(place: &ManagePlace, database: &str) -> Target {
    Target::Database { connection: place.connection.saved.id.clone(), database: database.to_owned() }
}

/// The target that writes every database by its name: `db.getSiblingDB("shop").…`.
#[must_use]
pub fn connection_target(place: &ManagePlace) -> Target {
    Target::Connection { connection: place.connection.saved.id.clone() }
}

/// The tabs that show a collection or view of `database`, and with `collection` that one only.
#[must_use]
pub fn collection_tabs<'a>(context: &'a Context, place: &ManagePlace, collection: Option<&str>) -> Vec<&'a Tab> {
    context
        .state
        .tabs
        .tabs
        .iter()
        .filter(|tab| {
            matches!(
                &tab.shows,
                TabShows::Collection { connection, database, collection: shown, .. }
                    if connection == &place.connection.saved.id
                        && Some(database) == place.database.as_ref()
                        && collection.is_none_or(|collection| shown == collection)
            )
        })
        .collect()
}

/// The GridFS tabs of `database`.
#[must_use]
pub fn bucket_tabs<'a>(context: &'a Context, place: &ManagePlace) -> Vec<&'a Tab> {
    context
        .state
        .tabs
        .tabs
        .iter()
        .filter(|tab| {
            matches!(
                &tab.shows,
                TabShows::Page { connection, page, database, .. }
                    if page == "gridfs" && connection == &place.connection.saved.id && database == &place.database
            )
        })
        .collect()
}

fn field_text(value: &Json) -> String {
    match value {
        Json::Array(items) if !items.is_empty() => {
            let items: Vec<String> =
                items.iter().map(|item| format!("    {}", mongosh_value(item, WHOLE_VALUE))).collect();
            format!("[\n{}\n  ]", items.join(",\n"))
        }
        _ => mongosh_value(value, WHOLE_VALUE),
    }
}

/// Whether a key is written bare: `/^[A-Za-z_$][\w$]*$/u`.
fn is_bare_key(key: &str) -> bool {
    let mut characters = key.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '$')
}

fn key_text(key: &str) -> String {
    if is_bare_key(key) { key.to_owned() } else { json_quoted(key) }
}

/// The text of a definition in the editor, in mongosh syntax, two-space indented: one field of the document per line,
/// and one item per line for an array of the first level (the stages of a pipeline); deeper values on one line.
#[must_use]
pub fn editor_text(value: &JsonDocument) -> String {
    let fields: Vec<String> =
        js_entries(value).into_iter().map(|(key, item)| format!("  {}: {}", key_text(key), field_text(item))).collect();
    if fields.is_empty() { "{}".to_owned() } else { format!("{{\n{}\n}}", fields.join(",\n")) }
}

/// The first field of a document that is not one of `known`.
#[must_use]
pub fn unknown_field(value: &JsonDocument, known: &[&str]) -> Option<String> {
    js_keys(value).into_iter().find(|key| !known.contains(&key.as_str())).cloned()
}
