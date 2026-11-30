//! The actions the runner carries out for a move (`transfer.move`) and a renamed database (`manage.rename-database`):
//! what Datardo keeps for a collection or a database follows it, and a database a move left without collections is
//! dropped. A collection moved within its database is renamed as `manage.rename-collection` renames it; moved to another
//! database or connection, its recent queries, its columns, its saved queries *for me*, its pin and its formatting rules
//! follow it, where the destination keeps none of its own, and its open tabs are closed; its color and its exclusion
//! from searches follow it on the same connection and are forgotten on the old one otherwise. A database moved or
//! renamed takes its own color and exclusion along on the same connection, and the references found for it are
//! forgotten (`relation.detect`).

use super::{action, fields};
use crate::connections::{find_connection, write_connection};
use crate::formatting::{
    DroppedCollections, forget_dropped_formatting, move_collection_formatting, move_database_formatting,
};
use crate::services::Services;
use crate::tabs::{Remembered, close_tab};
use datardo_features::relation::kept::references::KeptEvent;
use datardo_features::table::types::TableCollection;
use datardo_features::tree::color_of::{ColorMaps, collection_key, with_color};
use datardo_features::tree::excluded::with_exclusions;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, CancellationToken, StateHolder};
use datardo_shared::connection::SavedConnection;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::nav::{NavChange, NavEvent, Pin};
use datardo_shared::state::table::{TableEvent, columns_key, nothing_remembered, remembered_columns};
use datardo_shared::state::tabs::TabShows;
use datardo_storage::connection_state::{collection_kept_in, with_collection_kept};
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

/// The recent queries and the columns with their expanded paths, in the connections' files and in the app's state;
/// the destination's own are kept when it has some.
fn move_connection_state(services: &Arc<Services>, from: &TableCollection, to: &TableCollection) -> Result<(), Thrown> {
    let (source, target) = (ConnectionId::from(from.connection.as_str()), ConnectionId::from(to.connection.as_str()));
    let (source, target) =
        (services.connection_states.of(services, &source)?, services.connection_states.of(services, &target)?);
    let kept = source.read(|state| collection_kept_in(state, &from.database, &from.collection));
    if let Some(kept) = kept {
        source.change(|state| with_collection_kept(state, &from.database, &from.collection, None));
        target.change(|state| match collection_kept_in(state, &to.database, &to.collection) {
            Some(_) => state.clone(),
            None => with_collection_kept(state, &to.database, &to.collection, Some(kept.clone())),
        });
    }
    let table = &services.state.get().table;
    let columns = remembered_columns(table, &from.connection, &from.database, &from.collection);
    let theirs = remembered_columns(table, &to.connection, &to.database, &to.collection);
    if columns != nothing_remembered() && theirs == nothing_remembered() {
        let key = columns_key(&to.connection, &to.database, &to.collection);
        services.state.dispatch(AppEvent::Table(TableEvent::ColumnsSaved { key, columns }));
    }
    let key = columns_key(&from.connection, &from.database, &from.collection);
    services.state.dispatch(AppEvent::Table(TableEvent::ColumnsSaved { key, columns: nothing_remembered() }));
    Ok(())
}

/// The pin of a collection, of a view or of one of its saved queries, at its new place.
fn moved_pin(pin: &Pin, from: &TableCollection, to: &TableCollection) -> Pin {
    let mut moved = pin.clone();
    match &mut moved {
        Pin::Collection { database, collection, .. } | Pin::SavedQuery { database, collection, .. }
            if *database == from.database && *collection == from.collection =>
        {
            database.clone_from(&to.database);
            collection.clone_from(&to.collection);
        }
        _ => {}
    }
    moved
}

/// The pins of the collection and of its saved queries: in place on the same connection, at the end of the other
/// connection's pins otherwise.
fn move_pins(services: &Services, from: &TableCollection, to: &TableCollection) {
    let mut all = services.state.get().nav.pins.clone();
    let Some(pins) = all.get(&from.connection).cloned() else { return };
    let moved: Vec<Pin> = pins.iter().map(|pin| moved_pin(pin, from, to)).collect();
    if moved == pins {
        return;
    }
    if from.connection == to.connection {
        all.insert(&from.connection, moved);
    } else {
        let (going, staying): (Vec<Pin>, Vec<Pin>) =
            pins.iter().cloned().partition(|pin| moved_pin(pin, from, to) != *pin);
        let mut theirs = all.get(&to.connection).cloned().unwrap_or_default();
        theirs.extend(
            going.iter().map(|pin| moved_pin(pin, from, to)).filter(|pin| !theirs.contains(pin)).collect::<Vec<_>>(),
        );
        all.insert(&from.connection, staying);
        all.insert(&to.connection, theirs);
    }
    services
        .state
        .dispatch(AppEvent::Nav(NavEvent::Changed { nav: NavChange { pins: Some(all), ..NavChange::default() } }));
}

/// The connection with the own color and the exclusion of `from` moved to `to`, or forgotten for none.
fn with_key_moved(connection: SavedConnection, map: Map, from: &str, to: Option<&str>) -> SavedConnection {
    let colors = match map {
        Map::Database => connection.database_colors.as_ref(),
        Map::Collection => connection.collection_colors.as_ref(),
    };
    let color = colors.and_then(|colors| colors.get(from)).cloned();
    let moved = with_color(colors, from, None);
    let moved = match (to, &color) {
        (Some(to), Some(color)) => with_color(moved.as_ref(), to, Some(color)),
        _ => moved,
    };
    let excluded = connection.exclusions.as_ref().is_some_and(|list| list.contains(&from.to_owned()));
    let exclusions = with_exclusions(connection.exclusions.as_ref(), &[from.to_owned()], false);
    let exclusions = match (to, excluded) {
        (Some(to), true) => with_exclusions(exclusions.as_ref(), &[to.to_owned()], true),
        _ => exclusions,
    };
    let maps = match map {
        Map::Database => ColorMaps { database_colors: moved, collection_colors: connection.collection_colors.clone() },
        Map::Collection => ColorMaps { database_colors: connection.database_colors.clone(), collection_colors: moved },
    };
    SavedConnection { exclusions, ..super::tree::with_maps(connection, maps) }
}

/// Which map of colors a key is in.
#[derive(Clone, Copy)]
enum Map {
    Database,
    Collection,
}

/// The own color and the exclusion from searches of a collection or a database moved: they follow it on the same
/// connection, and are forgotten on the old one otherwise; the saved connections are written only when they change.
fn move_color_and_exclusion(
    services: &Services,
    connection: &str,
    map: Map,
    from: &str,
    to: Option<&str>,
) -> Result<(), Thrown> {
    let Some(saved) = find_connection(services, &ConnectionId::from(connection)) else { return Ok(()) };
    let moved = with_key_moved(saved.clone(), map, from, to);
    if moved == saved {
        return Ok(());
    }
    write_connection(services, moved)
}

/// `transfer.move-kept` `{ from, to }`: within one database, what `manage.rename-collection` moves; to another database
/// or connection, the recent queries, the columns, the saved queries *for me*, the pin and the formatting rules, the
/// color and the exclusion on the same connection, and the open tabs of the source closed.
fn move_kept(services: &Arc<Services>, args: &Json) -> Result<Json, Thrown> {
    let (from, to) = (place_of(args, "from")?, place_of(args, "to")?);
    if from.connection == to.connection && from.database == to.database {
        let renamed = json!({
            "connection": from.connection, "database": from.database, "from": from.collection, "to": to.collection,
        });
        super::manage::move_collection(services, &renamed)?;
        return Ok(Json::Null);
    }
    move_connection_state(services, &from, &to)?;
    let (source, target) = (ConnectionId::from(from.connection.as_str()), ConnectionId::from(to.connection.as_str()));
    services.saved_queries.move_collection(
        services,
        (&source, &from.database, &from.collection),
        (&target, &to.database, &to.collection),
    )?;
    move_pins(services, &from, &to);
    let to_key = collection_key(&to.database, &to.collection);
    let same = from.connection == to.connection;
    let from_key = collection_key(&from.database, &from.collection);
    move_color_and_exclusion(services, &from.connection, Map::Collection, &from_key, same.then_some(to_key.as_str()))?;
    move_collection_formatting(services, &from, &to);
    close_tabs_of(services, &from);
    Ok(Json::Null)
}

/// `transfer.move-database-kept` `{ from, to }`: the formatting rules of a database moved or renamed follow it, and on
/// the same connection its color and its exclusion; the references found for both databases are forgotten, and the open
/// tabs of its collections are closed.
fn move_database_kept(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let (from, to) = (place_of(args, "from")?, place_of(args, "to")?);
    move_database_formatting(services, (&from.connection, &from.database), (&to.connection, &to.database));
    let same = from.connection == to.connection;
    move_color_and_exclusion(
        services,
        &from.connection,
        Map::Database,
        &from.database,
        same.then_some(to.database.as_str()),
    )?;
    for place in [&from, &to] {
        let forgotten = KeptEvent::DatabaseForgotten {
            connection: ConnectionId::from(place.connection.as_str()),
            database: place.database.clone(),
        };
        crate::relations::change(services, &forgotten);
    }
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "what a test does not expect fails it")]

    use super::*;

    fn place(connection: &str, database: &str, collection: &str) -> TableCollection {
        TableCollection {
            connection: connection.to_owned(),
            database: database.to_owned(),
            collection: collection.to_owned(),
        }
    }

    fn teal_shop() -> SavedConnection {
        serde_json::from_value(json!({
            "id": "c-local", "name": "Local", "engine": "mongodb", "hosts": "127.0.0.1:27017", "readOnly": false, "keepsUndo": true,
            "databaseColors": { "shop": "teal" },
            "collectionColors": { "shop.people": "red" },
            "exclusions": ["shop", "shop.people"],
        }))
        .unwrap()
    }

    fn json_of(connection: &SavedConnection) -> Json {
        serde_json::to_value(connection).unwrap()
    }

    mod transfer_move {
        use super::*;

        #[test]
        fn the_pin_of_people_and_of_its_saved_queries_follows_it_to_crm() {
            let (from, to) = (place("c-local", "shop", "people"), place("c-local", "crm", "people"));
            let pin = Pin::Collection { database: "shop".to_owned(), collection: "people".to_owned(), view: None };
            let other = Pin::Collection { database: "shop".to_owned(), collection: "orders".to_owned(), view: None };
            assert_eq!(
                moved_pin(&pin, &from, &to),
                Pin::Collection { database: "crm".to_owned(), collection: "people".to_owned(), view: None }
            );
            assert_eq!(moved_pin(&other, &from, &to), other);
        }

        #[test]
        fn the_color_and_the_exclusion_of_people_follow_it_on_the_same_connection_and_are_forgotten_otherwise() {
            let same = json_of(&with_key_moved(teal_shop(), Map::Collection, "shop.people", Some("crm.people")));
            assert_eq!(same["collectionColors"], json!({ "crm.people": "red" }));
            assert_eq!(same["exclusions"], json!(["crm.people", "shop"]));
            let other = json_of(&with_key_moved(teal_shop(), Map::Collection, "shop.people", None));
            assert_eq!(other.get("collectionColors"), None);
            assert_eq!(other["exclusions"], json!(["shop"]));
        }
    }

    mod manage_rename_database {
        use super::*;

        #[test]
        fn the_teal_shop_excluded_from_searches_renamed_to_store_is_the_teal_store_excluded() {
            let renamed = json_of(&with_key_moved(teal_shop(), Map::Database, "shop", Some("store")));
            assert_eq!(renamed["databaseColors"], json!({ "store": "teal" }));
            assert_eq!(renamed["exclusions"], json!(["shop.people", "store"]));
            assert_eq!(renamed["collectionColors"], json!({ "shop.people": "red" }));
        }
    }
}
