//! What a paste and a move ask and read before they plan (`transfer.paste`, `transfer.move`): what the tree clipboard
//! holds, or what was dragged; the destination connection and database; what both databases hold; the mode, when
//! names exist; the indexes and counts of the collections pasted.

#![allow(
    clippy::result_large_err,
    reason = "a question or a refusal comes back once, as the outcome the TypeScript returned"
)]

use super::reads::{BothListed, Details};
use super::text;
use crate::manage::name_rules::{NameKind, name_error, name_rules};
use crate::transfer::ask::destination::NEW_DATABASE;
use crate::transfer::text::{copy_text, destination_text};
use crate::transfer::types::answer_text;
use crate::tree::copy::{nodes_of, text as tree_copy_text, tree_clipboard};
use crate::tree::list_databases::list_databases_args;
use crate::tree::paste_plan::{
    self, ExistingKind, ExistingMode, Holds, NotTogether, PasteAction, PasteItem, PasteSource, TreeClipboard,
    copy_name, paste_plan,
};
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Outcome, ask, need_read, refuse};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::{BTreeMap, HashSet};

/// The databases a database or collections are never pasted in.
pub const HIDDEN_DATABASES: [&str; 3] = ["admin", "local", "config"];

/// The refusals of a paste and of a move, each written whole where it is raised.
pub struct Refusals {
    /// The verb of the questions: *Paste* or *Move*.
    pub verb: &'static str,
    /// Nothing on the tree clipboard.
    pub empty: fn() -> Outcome,
    /// The connection of what was copied removed.
    pub source_removed: fn() -> Outcome,
    /// No database to paste on.
    pub no_destination: fn() -> Outcome,
    /// A read-only connection, by its name; the source's too for a move.
    pub read_only: fn(&str) -> Outcome,
    /// A connection not connected, with its message.
    pub not_connected: fn(&str) -> Outcome,
    /// A database without collections.
    pub empty_database: fn(&str) -> Outcome,
    /// Everything skipped.
    pub nothing_left: fn(&str) -> Outcome,
}

/// Everything known before the plan.
pub struct Prepared {
    /// What the tree clipboard holds, or what was dragged.
    pub clipboard: TreeClipboard,
    /// The connection of what was copied.
    pub source: ConnectionView,
    /// The copied database.
    pub source_database: String,
    /// The destination connection.
    pub destination: ConnectionView,
    /// The destination database.
    pub database: String,
    /// A whole database is pasted.
    pub whole: bool,
    /// What both databases hold.
    pub listed: BothListed,
    /// The indexes and count of each collection pasted.
    pub details: BTreeMap<String, Details>,
    /// What each pasted name does.
    pub items: Vec<PasteItem>,
    /// The mode chosen, when names existed.
    pub mode: Option<ExistingMode>,
}

/// What was dragged (`args.dragged`), or what the tree clipboard holds. A drag of the tree (`tree.drag`) gives the nodes
/// dragged, `{ connection, nodes: [{ database, collection?, view?, bucket? }] }`, which are taken as **Copy** takes them;
/// the next database of a paste gives what is left of the clipboard, as the core remembers it.
#[must_use]
pub fn clipboard_of(context: &Context, answers: &Answers) -> Option<TreeClipboard> {
    match dragged_of(answers) {
        Some(Ok(dragged)) => dragged,
        Some(Err(_)) => None,
        None => tree_clipboard(&context.state),
    }
}

/// What was dragged, when something was: a clipboard, none for what cannot be read, or why the nodes dragged do not go
/// together.
fn dragged_of(answers: &Answers) -> Option<Result<Option<TreeClipboard>, NotTogether>> {
    let dragged = answers.get("args").and_then(|args| args.get("dragged"))?;
    let connection = dragged.get("connection").and_then(Json::as_str);
    match (connection, dragged.get("nodes")) {
        (Some(connection), Some(nodes)) => {
            let nodes = nodes_of(Some(nodes));
            Some(paste_plan::clipboard_of(&ConnectionId::from(connection), &nodes, false).map(Some))
        }
        _ => Some(Ok(serde_json::from_value(dragged.clone()).ok())),
    }
}

/// The refusal of nodes dragged that do not go together (`tree.drag`), which a drop pastes (a drop never moves).
#[must_use]
pub fn dragged_refusal(answers: &Answers) -> Option<Outcome> {
    let Some(Err(why)) = dragged_of(answers) else { return None };
    Some(match why {
        NotTogether::SeveralDatabases => {
            refuse("transfer.paste/drag-several-databases", tree_copy_text::DRAG_SEVERAL_DATABASES)
        }
        NotTogether::Mixed | NotTogether::NoNode => refuse("transfer.paste/drag-mixed", tree_copy_text::DRAG_MIXED),
    })
}

fn is_connected(context: &Context, connection: &ConnectionView) -> Result<(), String> {
    let live = context.state.connections.live.get(connection.saved.id.as_str());
    if live.map(|live| live.state) == Some(ConnectionStateName::Connected) {
        return Ok(());
    }
    let reason = live.and_then(|live| live.reason.as_deref()).unwrap_or(destination_text::NOT_CONNECTED_ERROR);
    Err(destination_text::not_connected(&connection.saved.name, reason))
}

fn question(title: String, field: Field) -> Outcome {
    ask(Question {
        title,
        text: None,
        button: destination_text::NEXT.to_owned(),
        fields: vec![field],
        element: None,
        about: None,
        key: None,
    })
}

fn choice(value: &str, label: &str, description: Option<&str>) -> Choice {
    Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description: description.map(str::to_owned),
        color: None,
        element: None,
    }
}

fn text_question(title: String, key: &str, default: Option<String>, rules: Vec<TextRule>) -> Outcome {
    let field = TextField {
        key: key.to_owned(),
        label: title.clone(),
        default,
        placeholder: None,
        secret: None,
        selection: None,
        rules: Some(rules),
    };
    question(title, Field::Text(field))
}

/// The names of the destination's databases, once read.
fn databases_of(context: &Context, answers: &Answers, on: &ConnectionView) -> Result<Vec<String>, Outcome> {
    let Some(listed) = answers.get("destination-databases").and_then(Json::as_array) else {
        let args = list_databases_args(&context.state, &on.saved.id);
        return Err(need_read("destination-databases", "tree.list-databases", args));
    };
    Ok(listed.iter().filter_map(|each| each.get("name").and_then(Json::as_str)).map(str::to_owned).collect())
}

/// The name of a copied database: asked, filled with its own name or its free `_copy` name.
fn database_name(
    context: &Context,
    answers: &Answers,
    places: (&ConnectionView, &ConnectionView, &str),
    database: &str,
) -> Result<String, Outcome> {
    let (source, on, verb) = places;
    let names = databases_of(context, answers, on)?;
    let same = source.saved.id == on.saved.id;
    let typed = answer_text(answers.get("name"));
    if !typed.is_empty() && name_error(NameKind::Database, &typed).is_none() && !(same && typed == database) {
        return Ok(typed);
    }
    let taken: HashSet<String> = names.iter().cloned().collect();
    let default = if taken.contains(database) { copy_name(database, &taken) } else { database.to_owned() };
    let mut rules = name_rules(NameKind::Database);
    if same {
        rules.push(TextRule::NotOneOf { values: vec![database.to_owned()], message: text::BEING_COPIED.to_owned() });
    }
    let title = text::paste_database(verb, database, &on.saved.name);
    let field = TextField {
        key: "name".to_owned(),
        label: text::DATABASE_NAME_LABEL.to_owned(),
        default: Some(default),
        placeholder: None,
        secret: None,
        selection: None,
        rules: Some(rules),
    };
    Err(question(title, Field::Text(field)))
}

/// The database collections are pasted in: the node's, or picked on the heading **Databases**.
fn picked_database(
    context: &Context,
    answers: &Answers,
    on: (&ConnectionView, &str),
    first: &str,
) -> Result<String, Outcome> {
    let (on, verb) = on;
    let names: Vec<String> = databases_of(context, answers, on)?
        .into_iter()
        .filter(|name| !HIDDEN_DATABASES.contains(&name.as_str()))
        .collect();
    let picked = answers.get("database").and_then(Json::as_str);
    let Some(picked) = picked.filter(|picked| *picked == NEW_DATABASE || names.iter().any(|name| name == picked))
    else {
        let ordered = names.iter().filter(|name| *name == first).chain(names.iter().filter(|name| *name != first));
        let choices = ordered
            .map(|name| choice(name, name, None))
            .chain([choice(NEW_DATABASE, destination_text::NEW_DATABASE, None)])
            .collect();
        let title = text::database_step(verb, &on.saved.name);
        let field = PickOne { key: "database".to_owned(), label: title.clone(), choices, default: None };
        return Err(question(title, Field::PickOne(field)));
    };
    if picked != NEW_DATABASE {
        return Ok(picked.to_owned());
    }
    let typed = answer_text(answers.get("new-database"));
    if typed.is_empty() || names.contains(&typed) || name_error(NameKind::Database, &typed).is_some() {
        let mut rules = name_rules(NameKind::Database);
        rules.push(TextRule::NotOneOf { values: names, message: destination_text::DATABASE_EXISTS.to_owned() });
        return Err(text_question(text::new_database(&on.saved.name), "new-database", None, rules));
    }
    Ok(typed)
}

/// The connections of a paste: the source's and the destination's, with the database the target names.
fn connections_of(
    context: &Context,
    clipboard: &TreeClipboard,
    refusals: &Refusals,
) -> Result<(ConnectionView, ConnectionView, Option<String>), Outcome> {
    let connections = &context.state.connections;
    let Some(source) = saved_connection(connections, &clipboard.connection) else {
        return Err((refusals.source_removed)());
    };
    let (on, database) = match &context.target {
        Target::Connection { connection } => (connection, None),
        Target::Database { connection, database } | Target::Collection { connection, database, .. } => {
            (connection, Some(database.clone()))
        }
        _ => return Err((refusals.no_destination)()),
    };
    let Some(destination) = saved_connection(connections, on).filter(|on| on.saved.engine == EngineName::Mongodb)
    else {
        return Err((refusals.no_destination)());
    };
    if destination.saved.read_only {
        return Err((refusals.read_only)(&destination.saved.name));
    }
    for each in [source, destination] {
        is_connected(context, each).map_err(|message| (refusals.not_connected)(&message))?;
    }
    Ok((source.clone(), destination.clone(), database))
}

/// The sources of the paste: the collections copied, or every collection and view of the copied database.
fn sources_of(clipboard: &TreeClipboard, listed: &BothListed) -> Vec<PasteSource> {
    if let Holds::Collections { collections, .. } = &clipboard.holds {
        return collections.clone();
    }
    let names: HashSet<&str> = listed.sources.iter().map(|each| each.name.as_str()).collect();
    let bucket_of = |name: &str| {
        let bucket = name.strip_suffix(".files").or_else(|| name.strip_suffix(".chunks"))?;
        (names.contains(format!("{bucket}.files").as_str()) && names.contains(format!("{bucket}.chunks").as_str()))
            .then(|| bucket.to_owned())
    };
    listed
        .sources
        .iter()
        .map(|each| PasteSource { name: each.name.clone(), view: each.type_ == "view", bucket: bucket_of(&each.name) })
        .collect()
}

fn mode_of(answers: &Answers, exist: &[String], all: usize, place: &str) -> Result<ExistingMode, Outcome> {
    match answers.get("mode").and_then(Json::as_str) {
        Some("skip") => return Ok(ExistingMode::Skip),
        Some("append") => return Ok(ExistingMode::Append),
        Some("replace") => return Ok(ExistingMode::Replace),
        Some("drop") => return Ok(ExistingMode::Drop),
        _ => {}
    }
    let choices = vec![
        choice("skip", text::SKIP_LABEL, Some(text::SKIP_DESCRIPTION)),
        choice("append", copy_text::MODES_APPEND_LABEL, Some(copy_text::MODES_APPEND_DESCRIPTION)),
        choice("replace", copy_text::MODES_REPLACE_LABEL, Some(copy_text::MODES_REPLACE_DESCRIPTION)),
        choice("drop", copy_text::MODES_DROP_LABEL, Some(text::DROP_DESCRIPTION)),
    ];
    let title = text::exist(exist, all, place);
    let field = PickOne { key: "mode".to_owned(), label: text::MODE_LABEL.to_owned(), choices, default: None };
    Err(ask(Question {
        title,
        text: Some(exist.join(", ")),
        button: destination_text::NEXT.to_owned(),
        fields: vec![Field::PickOne(field)],
        element: None,
        about: None,
        key: None,
    }))
}

/// The databases asked: the copied one and the destination one.
fn databases(
    context: &Context,
    answers: &Answers,
    clipboard: &TreeClipboard,
    places: (&ConnectionView, &ConnectionView, Option<String>, &str),
) -> Result<(String, String, bool), Outcome> {
    let (source, on, database, verb) = places;
    match &clipboard.holds {
        Holds::Databases { databases } => {
            let first = databases.first().cloned().unwrap_or_default();
            let name = database_name(context, answers, (source, on, verb), &first)?;
            Ok((first, name, true))
        }
        Holds::Collections { database: copied, .. } => {
            let to = match database {
                Some(database) => database,
                None => picked_database(context, answers, (on, verb), copied)?,
            };
            Ok((copied.clone(), to, false))
        }
    }
}

/// Everything a paste or a move needs before its plan, or the question, read or refusal that comes first.
///
/// # Errors
/// The outcome that comes before the plan.
pub fn prepare(context: &Context, answers: &Answers, refusals: &Refusals) -> Result<Prepared, Outcome> {
    let Some(clipboard) = clipboard_of(context, answers) else {
        return Err((refusals.empty)());
    };
    let (source, destination, database) = connections_of(context, &clipboard, refusals)?;
    let (source_database, database, whole) =
        databases(context, answers, &clipboard, (&source, &destination, database, refusals.verb))?;
    let Some(listed) =
        answers.get("listed").and_then(|listed| serde_json::from_value::<BothListed>(listed.clone()).ok())
    else {
        let args = json!({
            "source": { "connection": source.saved.id, "database": source_database },
            "destination": { "connection": destination.saved.id, "database": database },
        });
        return Err(need_read("listed", "transfer.paste:list", args));
    };
    let sources = sources_of(&clipboard, &listed);
    if sources.is_empty() {
        return Err((refusals.empty_database)(&source_database));
    }
    let existing: BTreeMap<String, ExistingKind> = listed
        .existing
        .iter()
        .map(|each| {
            (each.name.clone(), if each.type_ == "view" { ExistingKind::View } else { ExistingKind::Collection })
        })
        .collect();
    let same = source.saved.id == destination.saved.id && source_database == database;
    let exist: Vec<String> =
        sources.iter().filter(|each| existing.contains_key(&each.name)).map(|each| each.name.clone()).collect();
    let place = format!("{} › {database}", destination.saved.name);
    let mode = if same || exist.is_empty() { None } else { Some(mode_of(answers, &exist, sources.len(), &place)?) };
    let items = paste_plan(&sources, same, &existing, mode.unwrap_or(ExistingMode::Skip));
    if items.iter().all(|item| matches!(item.action, PasteAction::Skip { .. })) {
        return Err((refusals.nothing_left)(&place));
    }
    let Some(details) = answers.get("details").and_then(|details| serde_json::from_value(details.clone()).ok()) else {
        let names: Vec<&str> = items
            .iter()
            .filter(|item| !item.view && !matches!(item.action, PasteAction::Skip { .. }))
            .map(|item| item.source.as_str())
            .collect();
        let args = json!({ "connection": source.saved.id, "database": source_database, "collections": names });
        return Err(need_read("details", "transfer.paste:read", args));
    };
    Ok(Prepared { clipboard, source, source_database, destination, database, whole, listed, details, items, mode })
}

/// The clipboard of the databases still to paste after the first, for the next paste.
#[must_use]
pub fn remaining(clipboard: &TreeClipboard) -> Option<Json> {
    let Holds::Databases { databases } = &clipboard.holds else {
        return None;
    };
    let rest: Vec<String> = databases.iter().skip(1).cloned().collect();
    (!rest.is_empty())
        .then(|| to_json(&TreeClipboard { holds: Holds::Databases { databases: rest }, ..clipboard.clone() }))
}
