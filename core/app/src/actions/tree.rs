//! Ported from `src/main/actions/tree.ts`
//!
//! The actions of the tree area the runner carries out for app steps: the own colors of databases and collections,
//! kept on the connection's entry of `connections.json` (`tree.set-database-color`, `tree.set-collection-color`), the
//! exclusions from searches kept beside them (`tree.exclude-from-searches`), and both forgotten when Datardo drops
//! what they name (`manage.drop-collection`, `manage.drop-database`, `gridfs.drop-bucket`). The maps and the list
//! change through the pure functions of `tree.color-of` and `tree.excluded`.

use super::{at_once, fields};
use crate::connections::{find_connection, write_connection};
use crate::formatting::{DroppedCollections, forget_dropped_formatting};
use crate::services::Services;
use datardo_features::tree::color_of::{ColorMaps, Dropped, bucket_collection, dropped_colors, with_color};
use datardo_features::tree::excluded::{dropped_exclusions, renamed_exclusions, with_exclusions};
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::color::own_color_of_text;
use datardo_shared::connection::SavedConnection;
use datardo_shared::exclusion::{Exclusions, True};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use std::sync::Arc;

/// A text field the action needs, not empty.
fn text_field<'a>(args: &'a Json, name: &str) -> Result<&'a str, Thrown> {
    match fields(args).get(name).and_then(Json::as_str) {
        Some(text) if !text.is_empty() => Ok(text),
        _ => Err(Thrown::message(format!("The action needs {name}."))),
    }
}

fn connection_of(services: &Services, args: &Json) -> Result<SavedConnection, Thrown> {
    let id = ConnectionId::from(text_field(args, "connection")?);
    find_connection(services, &id).ok_or_else(|| Thrown::message(format!("No connection is saved with the id {id}.")))
}

/// The connection with its two maps as given, each left out when it is empty.
#[must_use]
pub fn with_maps(connection: SavedConnection, maps: ColorMaps) -> SavedConnection {
    SavedConnection { database_colors: maps.database_colors, collection_colors: maps.collection_colors, ..connection }
}

/// The connection with the list of its exclusions as given, left out when it is empty.
fn with_list(connection: SavedConnection, exclusions: Option<Exclusions>) -> SavedConnection {
    SavedConnection { exclusions, ..connection }
}

/// `tree.exclude-from-searches` `{ connection, keys?, excluded }`: the keys added to `exclusions`, or removed; without
/// keys, the connection's `excluded` written, or removed.
fn set_excluded(services: &Services, args: &Json) -> Result<(), Thrown> {
    let connection = connection_of(services, args)?;
    let values = fields(args);
    let excluded = values.get("excluded") == Some(&Json::Bool(true));
    let Some(keys) = values.get("keys") else {
        return write_connection(services, SavedConnection { excluded: excluded.then_some(True), ..connection });
    };
    let keys: Option<Vec<String>> = keys
        .as_array()
        .and_then(|keys| keys.iter().map(|key| key.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>());
    let Some(keys) = keys else {
        return Err(Thrown::message("The action needs the keys of databases and collections."));
    };
    let exclusions = with_exclusions(connection.exclusions.as_ref(), &keys, excluded);
    write_connection(services, with_list(connection, exclusions))
}

/// What a collection renamed from Datardo was called, and what it is called now.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RenamedCollection {
    /// Its connection.
    pub connection: ConnectionId,
    /// Its database.
    pub database: String,
    /// Its name before.
    pub from: String,
    /// Its name now.
    pub to: String,
}

/// The exclusion of a collection renamed from Datardo moves to the new name (`manage.rename-collection`); the saved
/// connections are read and written only when it has one.
///
/// # Errors
/// When the connections cannot be written.
pub fn move_exclusion(services: &Services, renamed: &RenamedCollection) -> Result<(), Thrown> {
    let state = services.state.get();
    let shown = state.connections.saved.iter().find(|each| each.saved.id == renamed.connection);
    let before = shown.and_then(|shown| shown.saved.exclusions.as_ref());
    if renamed_exclusions(before, &renamed.database, &renamed.from, &renamed.to).as_ref() == before {
        return Ok(());
    }
    let Some(connection) = find_connection(services, &renamed.connection) else { return Ok(()) };
    let exclusions = renamed_exclusions(connection.exclusions.as_ref(), &renamed.database, &renamed.from, &renamed.to);
    write_connection(services, with_list(connection, exclusions))
}

/// `tree.set-color` `{ connection, map, key, color }`: a color or `none` for the entry, or `null` to remove it.
fn set_color(services: &Services, args: &Json) -> Result<(), Thrown> {
    let connection = connection_of(services, args)?;
    let map = text_field(args, "map")?;
    if map != "databaseColors" && map != "collectionColors" {
        return Err(Thrown::message(format!("The action needs a map of colors, not {map}.")));
    }
    let given = fields(args).get("color").filter(|given| !given.is_null());
    let color = given.and_then(Json::as_str).and_then(own_color_of_text);
    if given.is_some() && color.is_none() {
        return Err(Thrown::message("The action needs a color, none, or null."));
    }
    let key = text_field(args, "key")?;
    let mut maps = ColorMaps {
        database_colors: connection.database_colors.clone(),
        collection_colors: connection.collection_colors.clone(),
    };
    if map == "databaseColors" {
        maps.database_colors = with_color(maps.database_colors.as_ref(), key, color.as_ref());
    } else {
        maps.collection_colors = with_color(maps.collection_colors.as_ref(), key, color.as_ref());
    }
    write_connection(services, with_maps(connection, maps))
}

fn dropped_of(args: &Json) -> Result<Dropped, Thrown> {
    let database = text_field(args, "database")?.to_owned();
    let values = fields(args);
    if let Some(bucket) = values.get("bucket").and_then(Json::as_str) {
        return Ok(Dropped::Bucket { database, bucket: bucket.to_owned() });
    }
    Ok(match values.get("collection").and_then(Json::as_str) {
        Some(collection) => Dropped::Collection { database, collection: collection.to_owned() },
        None => Dropped::Database { database },
    })
}

/// The collections whose formatting rules a drop forgets: a collection, the two of a bucket, or the whole database.
fn dropped_collections(dropped: &Dropped) -> DroppedCollections {
    match dropped {
        Dropped::Collection { collection, .. } => DroppedCollections::Some(vec![collection.clone()]),
        Dropped::Bucket { bucket, .. } => {
            DroppedCollections::Some(vec![bucket_collection(bucket), format!("{bucket}.chunks")])
        }
        Dropped::Database { .. } => DroppedCollections::WholeDatabase,
    }
}

fn database_of(dropped: &Dropped) -> &str {
    match dropped {
        Dropped::Collection { database, .. } | Dropped::Bucket { database, .. } | Dropped::Database { database } => {
            database
        }
    }
}

/// `tree.forget-colors` `{ connection, database, collection? | bucket? }`: the entries of colors and the exclusions of
/// what was dropped, as the connection holds them now, and its formatting rules (`table.format-scopes`).
fn forget_colors(services: &Services, args: &Json) -> Result<(), Thrown> {
    let connection = connection_of(services, args)?;
    let dropped = dropped_of(args)?;
    let id = connection.id.clone();
    let exclusions = dropped_exclusions(connection.exclusions.as_ref(), &dropped);
    let maps = dropped_colors(&connection, &dropped);
    write_connection(services, with_list(with_maps(connection, maps), exclusions))?;
    forget_dropped_formatting(services, id.as_str(), database_of(&dropped), &dropped_collections(&dropped));
    Ok(())
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Services, &Json) -> Result<(), Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args).map(|()| Json::Null))
    };
    vec![
        ("tree.set-color", with(set_color)),
        ("tree.forget-colors", with(forget_colors)),
        ("tree.exclude-from-searches", with(set_excluded)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    mod the_dropped_collections {
        use super::*;

        #[test]
        fn are_a_collection_the_two_of_a_bucket_or_the_whole_database() {
            let collection = dropped_of(&json!({ "database": "shop", "collection": "orders" })).ok();
            let bucket = dropped_of(&json!({ "database": "shop", "bucket": "fs" })).ok();
            let database = dropped_of(&json!({ "database": "shop" })).ok();
            assert_eq!(
                collection.as_ref().map(dropped_collections),
                Some(DroppedCollections::Some(vec!["orders".to_owned()]))
            );
            assert_eq!(
                bucket.as_ref().map(dropped_collections),
                Some(DroppedCollections::Some(vec!["fs.files".to_owned(), "fs.chunks".to_owned()]))
            );
            assert_eq!(database.as_ref().map(dropped_collections), Some(DroppedCollections::WholeDatabase));
            assert!(dropped_of(&json!({ "collection": "orders" })).is_err());
        }
    }
}
