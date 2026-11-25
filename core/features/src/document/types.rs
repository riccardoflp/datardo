//! Ported from `src/features/document/types.ts`
//! What the cards of the document area share: where the documents are (the collection, its connection and how that
//! connection is now), the arguments a feature is started with, what the undo history keeps of a write, and what a
//! write says once the runner gives it the replies of its steps.
//!
//! A feature of this area is started on a collection: by `args.connection`, `args.database` and `args.collection` when
//! the window sends them, otherwise by the tab named by `args.tab` (or the active tab) when it is a collection tab or a
//! document tab, otherwise by the target. Values cross as canonical Extended JSON (R5.5): an `_id` is
//! `{ "$oid": "…" }`, `{ "$numberInt": "7" }`.

use datardo_shared::feature::{After, Answers, Context, Failure};
use datardo_shared::ids::{ConnectionId, RefusalCode, TabId};
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use datardo_shared::state::tabs::{Tab, TabShows};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// A collection of a saved connection, with how the connection is when the feature is started (D14).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentPlace {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// Whether the collection is a view.
    pub view: bool,
    /// The tab the feature was started from, when it was a collection tab or a document tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<TabId>,
    /// The name of the connection, or its identifier when it is no longer saved.
    pub connection_name: String,
    /// Whether the connection is still saved: a document history page can outlive it (`document.restore-version`).
    pub saved: bool,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// Whether the connection keeps its undo history (`undo.per-connection`).
    pub keeps_undo: bool,
}

/// A JSON object, as a reader of arguments sees it.
pub type JsonRecord = JsonObject;

/// Whether a value is a JSON object (not an array, not null).
#[must_use]
pub fn is_record(value: &Json) -> bool {
    value.is_object()
}

/// The arguments a feature was started with, as an object; empty when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> Cow<'_, JsonRecord> {
    match answers.get("args") {
        Some(Json::Object(args)) => Cow::Borrowed(args),
        _ => Cow::Owned(JsonRecord::new()),
    }
}

/// A text argument, or `None`.
#[must_use]
pub fn text_arg<'a>(args: &'a JsonRecord, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Json::as_str)
}

/// The tab named by `args.tab`, or the active tab.
#[must_use]
pub fn tab_of<'a>(context: &'a Context, answers: &Answers) -> Option<&'a Tab> {
    let args = start_args(answers);
    let id = match text_arg(&args, "tab") {
        Some(named) => TabId::from(named),
        None => context.state.tabs.active.clone()?,
    };
    context.state.tabs.tabs.iter().find(|tab| tab.id == id)
}

struct Namespace {
    connection: ConnectionId,
    database: String,
    collection: String,
    view: bool,
    tab: Option<TabId>,
}

fn view_asked(args: &JsonRecord) -> bool {
    args.get("view") == Some(&Json::Bool(true))
}

fn namespace_of_args(args: &JsonRecord) -> Option<Namespace> {
    Some(Namespace {
        connection: ConnectionId::from(text_arg(args, "connection")?),
        database: text_arg(args, "database")?.to_owned(),
        collection: text_arg(args, "collection")?.to_owned(),
        view: view_asked(args),
        tab: None,
    })
}

fn namespace_of_tab(tab: Option<&Tab>, args: &JsonRecord) -> Option<Namespace> {
    let tab = tab?;
    let (TabShows::Collection { connection, database, collection, view }
    | TabShows::Document { connection, database, collection, view, .. }) = &tab.shows
    else {
        return None;
    };
    Some(Namespace {
        connection: connection.clone(),
        database: database.clone(),
        collection: collection.clone(),
        view: *view == Some(true) || view_asked(args),
        tab: Some(tab.id.clone()),
    })
}

fn namespace_of_target(target: &Target, args: &JsonRecord) -> Option<Namespace> {
    match target {
        Target::Collection { connection, database, collection } => Some(Namespace {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
            view: view_asked(args),
            tab: None,
        }),
        _ => None,
    }
}

/// The collection a feature works on, and how its connection is now; `None` when it was started on none.
#[must_use]
pub fn place_of(context: &Context, answers: &Answers) -> Option<DocumentPlace> {
    let args = start_args(answers);
    let place = namespace_of_args(&args)
        .or_else(|| namespace_of_tab(tab_of(context, answers), &args))
        .or_else(|| namespace_of_target(&context.target, &args))?;
    let saved = context.state.connections.saved.iter().find(|each| each.saved.id == place.connection);
    Some(DocumentPlace {
        connection_name: saved.map_or_else(|| place.connection.as_str().to_owned(), |saved| saved.saved.name.clone()),
        saved: saved.is_some(),
        read_only: saved.is_some_and(|saved| saved.saved.read_only),
        keeps_undo: saved.is_none_or(|saved| saved.saved.keeps_undo),
        connection: place.connection,
        database: place.database,
        collection: place.collection,
        view: place.view,
        tab: place.tab,
    })
}

/// The collection a feature works on. Every control that starts a feature of this area names one, so a start without
/// one is a fault of the caller, not something the user can cause.
///
/// # Errors
/// When the feature was started on no collection.
pub fn required_place(context: &Context, answers: &Answers) -> Result<DocumentPlace, Failure> {
    place_of(context, answers).ok_or_else(|| Failure::new(format!("{} is started on a collection.", context.feature)))
}

/// A value of the arguments that the feature cannot do without, such as the `_id` of the document it is started on.
///
/// # Errors
/// When the arguments do not hold it.
pub fn required_arg(context: &Context, answers: &Answers, name: &str) -> Result<Json, Failure> {
    start_args(answers)
        .get(name)
        .cloned()
        .ok_or_else(|| Failure::new(format!("{} is started with {name}.", context.feature)))
}

/// The target of the collection of a place.
#[must_use]
pub fn collection_target(place: &DocumentPlace) -> Target {
    Target::Collection {
        connection: place.connection.clone(),
        database: place.database.clone(),
        collection: place.collection.clone(),
    }
}

/// `shop.orders`, as the cards write a namespace.
#[must_use]
pub fn namespace_text(place: &DocumentPlace) -> String {
    format!("{}.{}", place.database, place.collection)
}

/// What the undo history keeps before the steps of a write (`undo.record`, "Reads"): the documents matching the filter
/// the steps send, the documents with given `_id`s, or the documents the steps insert, whose `_id`s are those of the
/// replies when the documents have none. `count` is the number the plan announces (`undo.note`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum KeptDocuments {
    /// The documents matching a filter.
    Filter {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The filter the steps send.
        filter: Json,
        /// The filter as the user wrote it, when the steps send a narrower one (D39).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        written: Option<Json>,
        /// The number the plan announces.
        #[serde(serialize_with = "serialize_js_number")]
        count: f64,
    },
    /// The documents with given `_id`s.
    Ids {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The `_id`s.
        ids: Vec<Json>,
        /// The number the plan announces.
        #[serde(serialize_with = "serialize_js_number")]
        count: f64,
    },
    /// The documents the steps insert.
    Inserted {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The `_id`s of the documents that carry one; the others are taken from the replies of the steps.
        ids: Vec<Json>,
        /// The number the plan announces.
        #[serde(serialize_with = "serialize_js_number")]
        count: f64,
    },
}

/// The collection of a place, as what the undo history keeps names it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeptCollection {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// The collection of a place, as what the undo history keeps names it.
#[must_use]
pub fn kept_collection(place: &DocumentPlace) -> KeptCollection {
    KeptCollection {
        connection: place.connection.clone(),
        database: place.database.clone(),
        collection: place.collection.clone(),
    }
}

/// What a write says once its steps have run, from their replies: what follows it (a notification with the counts the
/// server gave, reading the pages again), or a refusal when the reply shows that nothing was written for a reason the
/// card names. Each write of this area exports it as `after_replies(context, answers, replies)`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ReplyOutcome {
    /// What follows.
    After {
        /// What follows.
        after: Vec<After>,
    },
    /// A refusal, with its code.
    Refuse {
        /// The code, written whole where it is raised.
        code: RefusalCode,
        /// What the user is shown.
        message: String,
    },
}

/// Reads the pages of the connection again: the table runs its query again, the tree is refreshed.
#[must_use]
pub fn refresh_after(place: &DocumentPlace) -> After {
    After::Refresh { connection: Some(place.connection.clone()) }
}
