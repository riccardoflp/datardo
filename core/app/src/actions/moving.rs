//! The actions the runner carries out for a move (`transfer.move`) and a renamed database (`manage.rename-database`):
//! what Datardo keeps for a collection or a database follows it, and a database a move left without collections is
//! dropped. A collection moved within its database is renamed as `manage.rename-collection` renames it; moved to another
//! database or connection, its formatting rules follow it and its open tabs are closed.

use super::{action, fields};
use crate::formatting::{
    DroppedCollections, forget_dropped_formatting, move_collection_formatting, move_database_formatting,
};
use crate::services::Services;
use crate::tabs::{Remembered, close_tab};
use datardo_features::table::types::TableCollection;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, CancellationToken, StateHolder};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::tabs::TabShows;
use serde_json::json;
use std::sync::Arc;

fn text_of(args: &Json, name: &str) -> Result<String, Thrown> {
    match fields(args).get(name).and_then(Json::as_str) {
        Some(text) if !text.is_empty() => Ok(text.to_owned()),
        _ => Err(Thrown::message(format!("The action needs {name}."))),
    }
}

fn place_of(args: &Json, name: &str) -> Result<TableCollection, Thrown> {
    let place = fields(args).get(name).cloned().unwrap_or(Json::Null);
    Ok(TableCollection {
        connection: text_of(&place, "connection")?,
        database: text_of(&place, "database")?,
        collection: fields(&place).get("collection").and_then(Json::as_str).unwrap_or_default().to_owned(),
    })
}

/// The open tabs of a collection, or of every collection of a database when `collection` is empty, closed.
fn close_tabs_of(services: &Services, place: &TableCollection) {
    let tabs = services.state.get().tabs.tabs.clone();
    for tab in &tabs {
        if let TabShows::Collection { connection, database, collection, .. } = &tab.shows
            && connection.as_str() == place.connection
            && *database == place.database
            && (place.collection.is_empty() || *collection == place.collection)
        {
            close_tab(services, tab, Remembered::Forget);
        }
    }
}

/// `transfer.move-kept` `{ from, to }`: within one database, what `manage.rename-collection` moves; to another database
/// or connection, the formatting rules, and the open tabs of the source closed.
fn move_kept(services: &Arc<Services>, args: &Json) -> Result<Json, Thrown> {
    let (from, to) = (place_of(args, "from")?, place_of(args, "to")?);
    if from.connection == to.connection && from.database == to.database {
        let renamed = json!({
            "connection": from.connection, "database": from.database, "from": from.collection, "to": to.collection,
        });
        super::manage::move_collection(services, &renamed)?;
        return Ok(Json::Null);
    }
    move_collection_formatting(services, &from, &to);
    close_tabs_of(services, &from);
    Ok(Json::Null)
}

/// `transfer.move-database-kept` `{ from, to }`: the formatting rules of a database moved or renamed follow it, and the
/// open tabs of its collections are closed.
fn move_database_kept(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let (from, to) = (place_of(args, "from")?, place_of(args, "to")?);
    move_database_formatting(services, (&from.connection, &from.database), (&to.connection, &to.database));
    close_tabs_of(services, &from);
    Ok(Json::Null)
}

/// `transfer.drop-emptied-database` `{ connection, database }`: dropped when only `system.` collections are left in
/// it; its formatting rules are forgotten. Gives whether it was dropped.
async fn drop_emptied(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let connection = ConnectionId::from(text_of(&args, "connection")?.as_str());
    let database = text_of(&args, "database")?;
    let request = |method: &str, arguments: Vec<Json>| ConnectionRequest {
        connection: connection.clone(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: database.clone(),
            collection: None,
            method: method.to_owned(),
            arguments,
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
    };
    let thrown = |error: datardo_engines::EngineError| Thrown::Error(error.to_json());
    let listed = services
        .engines
        .send(&request("listCollections", vec![json!({}), json!({ "nameOnly": true })]), &cancel)
        .await
        .map_err(thrown)?
        .to_json();
    let names: Vec<&str> = listed.as_array().into_iter().flatten().filter_map(|each| each["name"].as_str()).collect();
    if names.iter().any(|name| !name.starts_with("system.")) {
        return Ok(Json::Bool(false));
    }
    services.engines.send(&request("dropDatabase", vec![]), &cancel).await.map_err(thrown)?;
    forget_dropped_formatting(&services, connection.as_str(), &database, &DroppedCollections::WholeDatabase);
    Ok(Json::Bool(true))
}

/// The actions of a move.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let (kept, database, dropping) = (Arc::clone(services), Arc::clone(services), Arc::clone(services));
    vec![
        (
            "transfer.move-kept",
            action(move |args, _, _| {
                let services = Arc::clone(&kept);
                async move { move_kept(&services, &args) }
            }),
        ),
        (
            "transfer.move-database-kept",
            action(move |args, _, _| {
                let services = Arc::clone(&database);
                async move { move_database_kept(&services, &args) }
            }),
        ),
        (
            "transfer.drop-emptied-database",
            action(move |args, cancel, _| drop_emptied(Arc::clone(&dropping), args, cancel)),
        ),
    ]
}
