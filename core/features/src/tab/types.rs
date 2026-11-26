//! Ported from `src/features/tab/types.ts`
//! What the features of the tab area share: what a tab is named in the steps of a plan, the arguments an Operation of
//! the area is started with, and what a tab shows read back from JSON (from the bridge or from `session.json`).

use super::text;
use crate::nav::text::page_title;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::Answers;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppState;
use datardo_shared::state::Record;
use datardo_shared::state::tabs::{Tab, TabMemory, TabShows, TabsState, tab_connection_of};
use datardo_shared::state::watch::{EventCategory, WatchMemory};

/// What the strip shows when its last tab closes and when nothing is restored at start: the Home tab (`home.show`).
#[must_use]
pub fn tab_when_none_left() -> Option<TabShows> {
    Some(TabShows::App { page: "home".to_owned(), edits: None, engine: None, folder: None })
}

/// The name of a saved connection, or its identifier while the connections are not read.
#[must_use]
pub fn connection_name(state: &AppState, connection: &ConnectionId) -> String {
    state
        .connections
        .saved
        .iter()
        .find(|saved| &saved.saved.id == connection)
        .map_or_else(|| connection.as_str().to_owned(), |saved| saved.saved.name.clone())
}

/// Whether a connection is saved.
#[must_use]
pub fn is_saved(state: &AppState, connection: &ConnectionId) -> bool {
    state.connections.saved.iter().any(|saved| &saved.saved.id == connection)
}

fn shown_name(shows: &TabShows) -> String {
    match shows {
        TabShows::App { page, .. } => page_title(page),
        TabShows::Collection { database, collection, .. } => format!("{database}.{collection}"),
        TabShows::Document { database, collection, id, .. } => format!("{database}.{collection} {id}"),
        TabShows::Keys { database, namespace, .. } => match namespace {
            None => format!("db{database}"),
            Some(namespace) => format!("{namespace} in db{database}"),
        },
        TabShows::Key { database, key, .. } => format!("{key} in db{database}"),
        TabShows::Page { title, database, .. } => match database {
            None => title.clone(),
            Some(database) => format!("{title} · {database}"),
        },
        TabShows::Playground { title, .. } => title.clone(),
        TabShows::Console { .. } => text::titles::CONSOLE.to_owned(),
    }
}

/// What a tab is named in the steps of a plan: `shop.orders of Local`, `Settings`.
#[must_use]
pub fn step_name(state: &AppState, shows: &TabShows) -> String {
    let name = shown_name(shows);
    match datardo_shared::state::tabs::connection_of_shows(shows) {
        None => name,
        Some(connection) => text::steps::of(&name, &connection_name(state, connection)),
    }
}

/// A tab by its identifier.
#[must_use]
pub fn find_tab<'a>(tabs: &'a TabsState, id: Option<&TabId>) -> Option<&'a Tab> {
    let id = id?;
    tabs.tabs.iter().find(|tab| &tab.id == id)
}

/// The tabs that are shown, in the order of the strip: the tabs of a collapsed group are not, except the active one
/// (`tab.groups`).
#[must_use]
pub fn shown_tabs(tabs: &TabsState) -> Vec<&Tab> {
    tabs.tabs
        .iter()
        .filter(|tab| match tab_connection_of(tab) {
            None => true,
            Some(connection) => !tabs.collapsed.contains(connection) || Some(&tab.id) == tabs.active.as_ref(),
        })
        .collect()
}

/// The arguments an Operation was started with: an object, or the variant of a command (`next`, `others`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum StartedWith<'a> {
    /// An object of arguments.
    Object(&'a JsonObject),
    /// The variant of a command.
    Variant(&'a str),
    /// Nothing usable.
    None,
}

/// The arguments of `answers.args`.
#[must_use]
pub fn started_with(answers: &Answers) -> StartedWith<'_> {
    match answers.get("args") {
        Some(Json::String(variant)) => StartedWith::Variant(variant),
        Some(Json::Object(args)) => StartedWith::Object(args),
        _ => StartedWith::None,
    }
}

/// The tab an Operation was started on: `args.tab`, or the active tab.
#[must_use]
pub fn tab_of_args<'a>(tabs: &'a TabsState, answers: &Answers) -> Option<&'a Tab> {
    let named = match started_with(answers) {
        StartedWith::Object(args) => args.get("tab").and_then(Json::as_str),
        _ => None,
    };
    match named {
        Some(named) => find_tab(tabs, Some(&TabId::from(named))),
        None => find_tab(tabs, tabs.active.as_ref()),
    }
}

/// A text field of an object, when it is text.
fn text_of(object: &JsonObject, name: &str) -> Option<String> {
    object.get(name).and_then(Json::as_str).map(str::to_owned)
}

/// A whole number, 0 or more, as `Number.isInteger(value) && value >= 0` takes it.
fn whole_of(value: Option<&Json>) -> Option<f64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number.fract() == 0.0 && number >= 0.0).then_some(number)
}

/// The number of a Redis database: a whole number that the state can hold.
fn database_number(value: Option<&Json>) -> Option<u32> {
    let number = whole_of(value)?;
    // A whole number of `f64` within `u32` converts exactly.
    (number <= f64::from(u32::MAX)).then_some(number as u32)
}

/// `view: true` when the field is `true`.
fn view_of(object: &JsonObject) -> Option<bool> {
    (object.get("view") == Some(&Json::Bool(true))).then_some(true)
}

fn read_connection_shows(object: &JsonObject, connection: ConnectionId) -> Option<TabShows> {
    let database = object.get("database");
    match object.get("kind").and_then(Json::as_str) {
        Some("collection") => Some(TabShows::Collection {
            connection,
            database: database?.as_str()?.to_owned(),
            collection: text_of(object, "collection")?,
            view: view_of(object),
        }),
        Some("document") => Some(TabShows::Document {
            connection,
            database: database?.as_str()?.to_owned(),
            collection: text_of(object, "collection")?,
            id: text_of(object, "id")?,
            id_json: text_of(object, "idJson"),
            // A whole number of `f64` converts exactly; one beyond `u64` is saturated.
            new_document: whole_of(object.get("newDocument")).map(|number| number as u64),
            view: view_of(object),
        }),
        Some("keys") => {
            let database = database_number(database)?;
            let separator = text_of(object, "separator")?;
            Some(TabShows::Keys { connection, database, namespace: text_of(object, "namespace"), separator })
        }
        Some("key") => {
            let database = database_number(database)?;
            let key = text_of(object, "key")?;
            let separator = text_of(object, "separator")?;
            Some(TabShows::Key { connection, database, key, key_hex: text_of(object, "keyHex"), separator })
        }
        _ => read_other_shows(object, connection),
    }
}

fn read_other_shows(object: &JsonObject, connection: ConnectionId) -> Option<TabShows> {
    match object.get("kind").and_then(Json::as_str) {
        Some("page") => {
            let of = object.get("of").and_then(Json::as_array).and_then(|sides| {
                sides.iter().map(|side| side.as_str().map(str::to_owned)).collect::<Option<Vec<String>>>()
            });
            let page = text_of(object, "page")?;
            let title = text_of(object, "title")?;
            Some(TabShows::Page { connection, title, page, database: text_of(object, "database"), of })
        }
        Some("playground") => {
            let title = text_of(object, "title")?;
            Some(TabShows::Playground { connection, title, file: text_of(object, "file") })
        }
        Some("console") => Some(TabShows::Console { connection }),
        _ => None,
    }
}

/// What a tab shows, read from JSON; `None` when it is not one. Fields that are not part of it are left out.
#[must_use]
pub fn read_tab_shows(value: &Json) -> Option<TabShows> {
    let object = value.as_object()?;
    if object.get("kind").and_then(Json::as_str) == Some("app") {
        let page = text_of(object, "page")?;
        let engine = match object.get("engine").and_then(Json::as_str) {
            Some("mongodb") => Some(EngineName::Mongodb),
            Some("redis") => Some(EngineName::Redis),
            _ => None,
        };
        return Some(TabShows::App {
            page,
            edits: text_of(object, "edits").map(ConnectionId::from),
            engine,
            folder: text_of(object, "folder"),
        });
    }
    let connection = text_of(object, "connection")?;
    read_connection_shows(object, ConnectionId::from(connection))
}

/// What a tab keeps, read from JSON; `None` when nothing is kept.
#[must_use]
pub fn read_memory(value: &Json) -> Option<TabMemory> {
    let object = value.as_object()?;
    let read = TabMemory {
        query: text_of(object, "query"),
        pipeline: text_of(object, "pipeline"),
        pattern: text_of(object, "pattern"),
        type_filter: text_of(object, "typeFilter"),
        choices: object.get("choices").and_then(read_choices),
        watch: object.get("watch").and_then(read_watch_memory),
    };
    if read == TabMemory::default() { None } else { Some(read) }
}

/// How many choices a page keeps: what is read back is bounded (R14.4).
pub const CHOICES_COUNT: usize = 40;

/// How long each choice may be, in UTF-16 code units, as JavaScript counts a length.
pub const CHOICE_LENGTH: usize = 1000;

/// The choices of a page of sections, read from JSON: text values only, within [`CHOICES_COUNT`] and
/// [`CHOICE_LENGTH`], in the order JavaScript lists the keys of an object.
fn read_choices(value: &Json) -> Option<Record<String>> {
    let object = value.as_object()?;
    let ordered: Record<&Json> = object.iter().map(|(key, value)| (key.as_str(), value)).collect();
    let kept: Record<String> = ordered
        .iter()
        .filter_map(|(key, value)| {
            let text = value.as_str()?;
            (text.encode_utf16().count() <= CHOICE_LENGTH).then(|| (key, text.to_owned()))
        })
        .take(CHOICES_COUNT)
        .collect();
    if kept.is_empty() { None } else { Some(kept) }
}

const CATEGORIES: [(EventCategory, &str); 5] = [
    (EventCategory::Insert, "insert"),
    (EventCategory::Update, "update"),
    (EventCategory::Replace, "replace"),
    (EventCategory::Delete, "delete"),
    (EventCategory::Other, "other"),
];

/// What a Watch changes page remembers, read from JSON; `None` when it is not that.
fn read_watch_memory(value: &Json) -> Option<WatchMemory> {
    let object = value.as_object()?;
    let filter = text_of(object, "filter")?;
    let search = text_of(object, "search")?;
    let hidden: &[Json] = object.get("hiddenTypes").and_then(Json::as_array).map_or(&[], Vec::as_slice);
    Some(WatchMemory {
        filter,
        full_document: object.get("fullDocument") != Some(&Json::Bool(false)),
        hidden_types: CATEGORIES
            .iter()
            .filter(|(_, name)| hidden.iter().any(|each| each.as_str() == Some(name)))
            .map(|(category, _)| *category)
            .collect(),
        search,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::tab::testing::document;
    use datardo_shared::json::to_json;
    use serde_json::json;

    mod tab_open {
        use super::*;

        // The part of this case on two new documents is `tab.same-target`'s, ported with it.
        #[test]
        fn tells_two_new_documents_apart_and_keeps_the_view_of_a_document_of_a_view() {
            let mut shown = to_json(&document("7", Some("{\"$numberInt\":\"7\"}")));
            shown["view"] = json!(true);
            let read = to_json(&read_tab_shows(&shown).unwrap());
            assert_eq!(read["kind"], "document");
            assert_eq!(read["id"], "7");
            assert_eq!(read["view"], true);
            let new_document = json!({
                "kind": "document", "connection": "local", "database": "shop", "collection": "orders",
                "id": "New document 1", "newDocument": 1,
            });
            assert_eq!(to_json(&read_tab_shows(&new_document).unwrap())["newDocument"], json!(1));
        }
    }
}
