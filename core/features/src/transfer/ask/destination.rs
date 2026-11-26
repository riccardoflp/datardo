//! Ported from `src/features/transfer/ask/destination.ts`
//! The destination of a copy (`transfer.copy-collection`) and of generated documents (`transfer.generate`): a MongoDB
//! connection, the source's first; a database on it, the source's name first, or a new one; a collection, new or
//! existing, never a view. Each answer has its own key, so that the questions follow each other.

#![allow(
    clippy::result_large_err,
    clippy::large_enum_variant,
    reason = "a question or a refusal comes back once, as the outcome the TypeScript returned"
)]

use crate::transfer::text::destination_text as text;
use crate::transfer::types::{Namespace, answer_text};
use crate::tree::list_databases::list_databases_args;
use crate::tree::types::is_object;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Outcome, ask, need_read};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use datardo_shared::state::connections::LiveConnection;
use serde_json::json;

/// The value of **New database…** in the list of databases: a name a database cannot have.
pub const NEW_DATABASE: &str = "$new";

/// The databases a destination never offers.
const HIDDEN_DATABASES: [&str; 3] = ["admin", "local", "config"];

/// How a feature asks for its destination: its titles, its texts, what it proposes, and its refusal.
pub struct DestinationAsk<'a> {
    /// The title of a question, from its step: `Copy shop.orders: destination connection`.
    pub title: &'a dyn Fn(&str) -> String,
    /// The text of the question of the connection.
    pub where_: String,
    /// The text of the question of the collection, from the connection's name and the database.
    pub collection_prompt: &'a dyn Fn(&str, &str) -> String,
    /// The name proposed in the source's database, `<collection>_copy`; elsewhere the source's name.
    pub same_database_name: String,
    /// The message of a view's name.
    pub view_name: String,
    /// Whether the source's own name is refused (a copy into itself), with its message.
    pub refuse_source: Option<String>,
    /// The refusal of a read-only connection, from its name.
    pub read_only: &'a dyn Fn(&str) -> Outcome,
    /// The refusal of a connection that is not connected, with its message.
    pub not_connected: &'a dyn Fn(&str) -> Outcome,
}

/// Where documents go, once every question is answered.
#[derive(Clone, PartialEq, Debug)]
pub struct Destination {
    /// The collection.
    pub namespace: Namespace,
    /// The connection.
    pub view: ConnectionView,
    /// Whether the collection exists: a copy then asks how to write into it.
    pub exists: bool,
    /// Whether it is on the source's connection.
    pub same_connection: bool,
}

/// A destination, or what to do before there is one: a question, a read, a refusal.
#[derive(Clone, PartialEq, Debug)]
pub enum Asked {
    /// The outcome to return first.
    Outcome(Outcome),
    /// The destination.
    Destination(Box<Destination>),
}

/// The names of a database's contents read by `tree.list-collections`, and those that are views.
fn contents_of(contents: &Json) -> (Vec<String>, Vec<String>) {
    let list: Vec<&Json> = if is_object(contents) {
        contents
            .get("entries")
            .and_then(Json::as_array)
            .map(|entries| entries.iter().filter(|each| is_object(each)).collect())
    } else {
        None
    }
    .unwrap_or_default();
    let name = |entry: &Json| entry.get("name").and_then(Json::as_str).unwrap_or_default().to_owned();
    let names = list.iter().map(|entry| name(entry)).collect();
    let views = list
        .iter()
        .filter(|entry| entry.get("kind").and_then(Json::as_str) == Some("view"))
        .map(|entry| name(entry))
        .collect();
    (names, views)
}

fn pick_one(
    title: String,
    key: &str,
    choices: Vec<Choice>,
    question_text: Option<String>,
    default: Option<String>,
) -> Outcome {
    ask(Question {
        title: title.clone(),
        text: question_text,
        button: text::NEXT.to_owned(),
        fields: vec![Field::PickOne(PickOne { key: key.to_owned(), label: title, choices, default })],
        element: None,
        about: None,
        key: None,
    })
}

fn choice(value: &str, label: &str, description: Option<String>) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description, color: None, element: None }
}

/// The connection: the MongoDB connections, the source's first.
fn connection_of(
    context: &Context,
    source: &Namespace,
    how: &DestinationAsk<'_>,
    answers: &Answers,
) -> Result<ConnectionView, Outcome> {
    let all: Vec<&ConnectionView> =
        context.state.connections.saved.iter().filter(|saved| saved.saved.engine == EngineName::Mongodb).collect();
    let ordered: Vec<&ConnectionView> = all
        .iter()
        .filter(|saved| saved.saved.id == source.connection)
        .chain(all.iter().filter(|saved| saved.saved.id != source.connection))
        .copied()
        .collect();
    let answered = answers.get("destination-connection").and_then(Json::as_str);
    if let Some(chosen) = ordered.iter().find(|saved| Some(saved.saved.id.as_str()) == answered) {
        return Ok((*chosen).clone());
    }
    let choices = ordered
        .iter()
        .map(|saved| {
            let notes = [
                if saved.saved.id == source.connection { text::SAME_CONNECTION } else { "" },
                if saved.saved.read_only { text::READ_ONLY } else { "" },
            ];
            let description = notes.iter().filter(|note| !note.is_empty()).copied().collect::<Vec<_>>().join(", ");
            let description = if description.is_empty() { None } else { Some(description) };
            choice(saved.saved.id.as_str(), &saved.saved.name, description)
        })
        .collect();
    let title = (how.title)(text::CONNECTION_STEP);
    Err(pick_one(
        title,
        "destination-connection",
        choices,
        Some(how.where_.clone()),
        Some(source.connection.as_str().to_owned()),
    ))
}

/// What the questions of a destination are asked on.
struct Asking<'a, 'b> {
    context: &'a Context,
    source: &'a Namespace,
    how: &'a DestinationAsk<'b>,
    answers: &'a Answers,
}

/// The database: the source's name first when it exists there, the others, and **New database…**; whether it is new.
fn database_of(asking: &Asking<'_, '_>, on: &ConnectionView) -> Result<(String, bool), Outcome> {
    let Asking { source, how, answers, .. } = asking;
    let Some(listed) = answers.get("destination-databases").and_then(Json::as_array) else {
        return Err(need_read(
            "destination-databases",
            "tree.list-databases",
            list_databases_args(&asking.context.state, &on.saved.id),
        ));
    };
    let names: Vec<String> = listed
        .iter()
        .map(|each| if is_object(each) { each.get("name").and_then(Json::as_str).unwrap_or_default() } else { "" })
        .filter(|name| !name.is_empty() && !HIDDEN_DATABASES.contains(name))
        .map(str::to_owned)
        .collect();
    let ordered: Vec<&String> = names
        .iter()
        .filter(|name| **name == source.database)
        .chain(names.iter().filter(|name| **name != source.database))
        .collect();
    let picked = answers.get("database").and_then(Json::as_str);
    let Some(picked) = picked.filter(|picked| *picked == NEW_DATABASE || ordered.iter().any(|name| name == picked))
    else {
        let choices = ordered
            .iter()
            .map(|name| choice(name, name, None))
            .chain([choice(NEW_DATABASE, text::NEW_DATABASE, None)])
            .collect();
        return Err(pick_one((how.title)(&text::database_step(&on.saved.name)), "database", choices, None, None));
    };
    if picked != NEW_DATABASE {
        return Ok((picked.to_owned(), false));
    }
    let typed = answer_text(answers.get("new-database"));
    if typed.is_empty() || names.contains(&typed) {
        let rules = vec![
            TextRule::NotEmpty { message: text::DATABASE_NEEDED.to_owned() },
            TextRule::NotOneOf { values: names.clone(), message: text::DATABASE_EXISTS.to_owned() },
        ];
        let title = (how.title)(text::NEW_DATABASE_STEP);
        return Err(ask(Question {
            title: title.clone(),
            text: Some(text::new_database_prompt(&on.saved.name)),
            button: text::NEXT.to_owned(),
            fields: vec![Field::Text(text_field("new-database", title, None, rules))],
            element: None,
            about: None,
            key: None,
        }));
    }
    Ok((typed, true))
}

fn text_field(key: &str, label: String, default: Option<String>, rules: Vec<TextRule>) -> TextField {
    TextField {
        key: key.to_owned(),
        label,
        default,
        placeholder: None,
        secret: None,
        selection: None,
        rules: Some(rules),
    }
}

/// The collection: a name that is not a view's, nor the source's when the source refuses it.
fn collection_of(asking: &Asking<'_, '_>, on: &ConnectionView, database: &str, contents: &Json) -> Asked {
    let Asking { source, how, answers, .. } = asking;
    let (names, views) = contents_of(contents);
    let same = on.saved.id == source.connection && database == source.database;
    let collection = answer_text(answers.get("collection"));
    let own: Vec<String> =
        if same && how.refuse_source.is_some() { vec![source.collection.clone()] } else { Vec::new() };
    if collection.is_empty() || views.contains(&collection) || own.contains(&collection) {
        let rules = vec![
            TextRule::NotEmpty { message: text::COLLECTION_NEEDED.to_owned() },
            TextRule::NotOneOf { values: own, message: how.refuse_source.clone().unwrap_or_default() },
            TextRule::NotOneOf { values: views, message: how.view_name.clone() },
        ];
        let title = (how.title)(text::COLLECTION_STEP);
        let proposed = if same { how.same_database_name.clone() } else { source.collection.clone() };
        return Asked::Outcome(ask(Question {
            title: title.clone(),
            text: Some((how.collection_prompt)(&on.saved.name, database)),
            button: text::NEXT.to_owned(),
            fields: vec![Field::Text(text_field("collection", title, Some(proposed), rules))],
            element: None,
            about: None,
            key: None,
        }));
    }
    let exists = names.contains(&collection);
    Asked::Destination(Box::new(Destination {
        namespace: Namespace { connection: on.saved.id.clone(), database: database.to_owned(), collection },
        view: on.clone(),
        exists,
        same_connection: on.saved.id == source.connection,
    }))
}

/// The connection, the database and the collection of a destination, asked one after the other.
#[must_use]
pub fn ask_destination(context: &Context, source: &Namespace, how: &DestinationAsk<'_>, answers: &Answers) -> Asked {
    let on = match connection_of(context, source, how, answers) {
        Ok(on) => on,
        Err(outcome) => return Asked::Outcome(outcome),
    };
    if on.saved.read_only {
        return Asked::Outcome((how.read_only)(&on.saved.name));
    }
    let live: Option<&LiveConnection> = context.state.connections.live.get(on.saved.id.as_str());
    if live.map(|live| live.state) != Some(datardo_shared::connection::ConnectionStateName::Connected) {
        let reason = live.and_then(|live| live.reason.as_deref()).unwrap_or(text::NOT_CONNECTED_ERROR);
        return Asked::Outcome((how.not_connected)(&text::not_connected(&on.saved.name, reason)));
    }
    let asking = Asking { context, source, how, answers };
    let (database, is_new) = match database_of(&asking, &on) {
        Ok(database) => database,
        Err(outcome) => return Asked::Outcome(outcome),
    };
    let empty = json!({ "entries": [] });
    let contents = if is_new { Some(&empty) } else { answers.get("destination-collections") };
    let Some(contents) = contents else {
        let args = json!({ "connection": on.saved.id, "database": database });
        return Asked::Outcome(need_read("destination-collections", "tree.list-collections", args));
    };
    collection_of(&asking, &on, &database, contents)
}
