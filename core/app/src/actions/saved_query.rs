//! Ported from `src/main/actions/saved-query.ts`
//!
//! The actions of the saved-query area the runner carries out for app steps and app reads: the lists of a collection
//! and of a connection (`saved-query.list`, `saved-query.connection-list`), the files of a queries folder
//! (`saved-query.read-folder`), the queries saved for me and the recent queries (`saved-query.set-mine`,
//! `saved-query.set-recent`), the queries folder of a connection and the system's folder dialog
//! (`saved-query.set-folder`, `saved-query.pick-folder`), the file manager (`saved-query.reveal`), the query put back in
//! its tab (`saved-query.load`), the pin that follows a query (`saved-query.set-pin`), and what a connection removed
//! leaves (`saved-query.forget-connection`, `connection.removal-counts`).

use super::{action, at_once, fields};
use crate::connections::{connection_name, find_connection, write_connection};
use crate::saved_queries::{
    CollectionWhere, changed, connection_of_args, reading, recent_of, set_pin, set_recent, watch,
};
use crate::services::Services;
use crate::shell::{Choosing, FileDialog};
use crate::tabs::{Opening, open_tab};
use datardo_features::connection::form::CHOOSE_BUTTON;
use datardo_features::saved_query::text::reveal as reveal_text;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::connection::SavedConnection;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppEvent;
use datardo_shared::state::saved_query::SavedQueryEvent;
use datardo_shared::state::tabs::{Tab, TabSeed, TabShows};
use datardo_storage::queries_folder::path_in_queries_folder;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn text_of<'a>(args: &'a Json, name: &str) -> Result<&'a str, Thrown> {
    fields(args).get(name).and_then(Json::as_str).ok_or_else(|| Thrown::message(format!("The action needs {name}.")))
}

fn list_of<'a>(args: &'a Json, name: &str) -> &'a [Json] {
    fields(args).get(name).and_then(Json::as_array).map_or(&[], Vec::as_slice)
}

fn folder_of(args: &Json) -> Option<&str> {
    fields(args).get("queriesFolder").and_then(Json::as_str).filter(|folder| !folder.trim().is_empty())
}

fn where_of(args: &Json) -> Result<CollectionWhere, Thrown> {
    Ok(CollectionWhere {
        connection: connection_of_args(args)?,
        database: text_of(args, "database")?.to_owned(),
        collection: text_of(args, "collection")?.to_owned(),
    })
}

fn to_json<T: serde::Serialize>(value: &T) -> Json {
    serde_json::to_value(value).unwrap_or(Json::Null)
}

/// The files of the queries folder of the arguments, which is then watched while a connection has it.
async fn folder_reading(services: &Arc<Services>, args: &Json) -> Json {
    match folder_of(args) {
        Some(folder) => {
            watch(services, folder);
            reading(services, folder).await
        }
        None => Json::Null,
    }
}

/// `saved-query.list` `{ connection, database, collection, queriesFolder }`: the queries of one collection.
async fn list(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let place = where_of(&args)?;
    let mine: Vec<_> = services
        .saved_queries
        .mine_of(&services, &place.connection)?
        .into_iter()
        .filter(|each| each.database == place.database && each.collection == place.collection)
        .collect();
    let recent = recent_of(&services, &place)?;
    let mut listed = JsonObject::new();
    listed.insert("connectionName".to_owned(), Json::from(connection_name(&services, &place.connection)));
    listed.insert("mine".to_owned(), to_json(&mine));
    listed.insert("recent".to_owned(), to_json(&recent));
    listed.insert("folder".to_owned(), folder_reading(&services, &args).await);
    Ok(Json::Object(listed))
}

/// `saved-query.connection-list` `{ connection, queriesFolder, databases? }`: the saved queries of a connection.
async fn connection_list(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let connection = connection_of_args(&args)?;
    let mine = services.saved_queries.mine_of(&services, &connection)?;
    let mut listed = JsonObject::new();
    listed.insert("connectionName".to_owned(), Json::from(connection_name(&services, &connection)));
    listed.insert("mine".to_owned(), to_json(&mine));
    listed.insert("folder".to_owned(), folder_reading(&services, &args).await);
    if let Some(databases) = fields(&args).get("databases").filter(|databases| databases.is_array()) {
        listed.insert("databases".to_owned(), databases.clone());
    }
    Ok(Json::Object(listed))
}

/// `saved-query.set-folder` `{ connection, queriesFolder }`: saves the connection with its queries folder.
fn set_folder(services: &Services, args: &Json) -> Result<(), Thrown> {
    let id = connection_of_args(args)?;
    let connection = find_connection(services, &id)
        .ok_or_else(|| Thrown::message(format!("No connection is saved with the id {id}.")))?;
    let queries_folder = Some(text_of(args, "queriesFolder")?.to_owned());
    write_connection(services, SavedConnection { queries_folder, ..connection })?;
    changed(services, &id);
    Ok(())
}

/// `saved-query.pick-folder` `{ title, start }`: the system's folder dialog; the folder chosen, or `null`.
async fn pick_folder(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let given = fields(&args);
    let title = given.get("title").and_then(Json::as_str).unwrap_or_default();
    let mut dialog = FileDialog::new(Choosing::Folder, title);
    dialog.button = Some(CHOOSE_BUTTON.to_owned());
    dialog.default_path =
        given.get("start").and_then(Json::as_str).map(PathBuf::from).or_else(|| services.shell.home());
    let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
    Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())))
}

/// `saved-query.reveal` `{ queriesFolder, file }`: the file selected in the system's file manager.
async fn reveal(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let failed = |reason: String| Thrown::message(format!("{} {reason}", reveal_text::COULD_NOT_OPEN));
    let folder = text_of(&args, "queriesFolder").map_err(|error| failed(error.text()))?;
    let file = text_of(&args, "file").map_err(|error| failed(error.text()))?;
    let path = path_in_queries_folder(Path::new(folder), file).map_err(|error| failed(error.to_string()))?;
    tokio::fs::metadata(&path).await.map_err(|error| failed(error.to_string()))?;
    services.shell.reveal(&path.to_string_lossy()).map_err(failed)?;
    Ok(Json::Null)
}

/// `saved-query.load` `{ connection, database, collection, tab?, query }`: the query put in the collection tab, which
/// is opened, or made active, first; the window shows it there and runs it.
fn load(services: &Services, args: &Json) -> Result<(), Thrown> {
    let place = where_of(args)?;
    let named = fields(args).get("tab").and_then(Json::as_str);
    let shows = |tab: &Tab| {
        matches!(&tab.shows, TabShows::Collection { connection, database, collection, .. }
            if *connection == place.connection && *database == place.database && *collection == place.collection)
    };
    let mut tab =
        services.state.get().tabs.tabs.iter().find(|each| Some(each.id.as_str()) == named && shows(each)).cloned();
    if tab.is_none() {
        let seed = TabSeed {
            shows: TabShows::Collection {
                connection: place.connection.clone(),
                database: place.database.clone(),
                collection: place.collection.clone(),
                view: None,
            },
            section: None,
            memory: None,
            draft: None,
        };
        open_tab(services, seed, Opening::shown());
        let state = services.state.get();
        tab = state
            .tabs
            .tabs
            .iter()
            .find(|each| Some(&each.id) == state.tabs.active.as_ref() && shows(each))
            .or_else(|| state.tabs.tabs.iter().find(|each| shows(each)))
            .cloned();
    }
    let Some(tab) = tab else {
        return Err(Thrown::message(format!(
            "The tab of {}.{} could not be opened.",
            place.database, place.collection
        )));
    };
    let query = fields(args).get("query").cloned().unwrap_or(Json::Null);
    services.state.dispatch(AppEvent::SavedQuery(SavedQueryEvent::Loaded { tab: tab.id, query }));
    Ok(())
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Arc<Services>, &Json) -> Result<(), Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args).map(|()| Json::Null))
    };
    let listing = Arc::clone(services);
    let listing_all = Arc::clone(services);
    let reading_folder = Arc::clone(services);
    let picking = Arc::clone(services);
    let revealing = Arc::clone(services);
    let forgetting = Arc::clone(services);
    let counting = Arc::clone(services);
    vec![
        ("saved-query.list", action(move |args, _, _| list(Arc::clone(&listing), args))),
        ("saved-query.connection-list", action(move |args, _, _| connection_list(Arc::clone(&listing_all), args))),
        (
            "saved-query.read-folder",
            action(move |args, _, _| {
                let services = Arc::clone(&reading_folder);
                async move { Ok(folder_reading(&services, &args).await) }
            }),
        ),
        ("saved-query.set-folder", with(|services, args| set_folder(services, args))),
        ("saved-query.pick-folder", action(move |args, _, _| pick_folder(Arc::clone(&picking), args))),
        ("saved-query.reveal", action(move |args, _, _| reveal(Arc::clone(&revealing), args))),
        ("saved-query.load", with(|services, args| load(services, args))),
        (
            "saved-query.set-mine",
            with(|services, args| {
                services.saved_queries.set_mine(services, &where_of(args)?, list_of(args, "queries"))
            }),
        ),
        (
            "saved-query.set-recent",
            with(|services, args| set_recent(services, &where_of(args)?, list_of(args, "recent"))),
        ),
        (
            "saved-query.set-pin",
            with(|services, args| {
                let given = fields(args);
                let (from, to) = (given.get("from").unwrap_or(&Json::Null), given.get("to").unwrap_or(&Json::Null));
                set_pin(services, &connection_of_args(args)?, from, to);
                Ok(())
            }),
        ),
        (
            "saved-query.forget-connection",
            action(move |args, _, _| {
                let services = Arc::clone(&forgetting);
                async move {
                    let connection: ConnectionId = connection_of_args(&args)?;
                    services.saved_queries.forget_connection(&services, &connection).await.map(|()| Json::Null)
                }
            }),
        ),
        (
            "connection.removal-counts",
            action(move |args, _, _| {
                let services = Arc::clone(&counting);
                async move { services.saved_queries.removal_counts(&services, &connection_of_args(&args)?).await }
            }),
        ),
    ]
}
