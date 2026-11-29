//! Ported from `src/main/actions/manage.ts`
//!
//! The action of the manage area the runner carries out for the second step of `manage.rename-collection`: what
//! Datardo keeps for `shop.orders` moves to `shop.orders_2024` once MongoDB renamed the collection. The recent queries
//! and the columns with their expanded paths (`state/<connection id>.json`, and the columns in the app's state), the
//! saved queries *for me* (`saved-queries/<connection id>.json`), the pins of the collection and of its saved queries,
//! its own color on the connection (`tree.color-of`), its formatting rules (`table.format-scopes`), and the open tab of
//! the collection, which shows the new name with the same query. The saved queries in the folder, the undo history and
//! the other tabs stay under the old name (the card's acceptance).

use super::tree::{RenamedCollection, move_exclusion, with_maps};
use super::{action, fields};
use crate::connections::{find_connection, write_connection};
use crate::formatting::move_formatting;
use crate::services::Services;
use datardo_features::table::types::TableCollection;
use datardo_features::tree::color_of::{ColorMaps, renamed_colors};
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::nav::{NavChange, NavEvent, Pin};
use datardo_shared::state::table::{TableEvent, columns_key, nothing_remembered, remembered_columns};
use datardo_shared::state::tabs::{TabShows, TabsEvent};
use datardo_storage::connection_state::with_collection_renamed;
use std::sync::Arc;

fn text_field(args: &Json, name: &str) -> Result<String, Thrown> {
    match fields(args).get(name).and_then(Json::as_str) {
        Some(text) if !text.is_empty() => Ok(text.to_owned()),
        _ => Err(Thrown::message(format!("The action needs {name}."))),
    }
}

/// What the action is given: `{ connection, database, from, to }`.
fn renamed_of(args: &Json) -> Result<RenamedCollection, Thrown> {
    Ok(RenamedCollection {
        connection: ConnectionId::from(text_field(args, "connection")?.as_str()),
        database: text_field(args, "database")?,
        from: text_field(args, "from")?,
        to: text_field(args, "to")?,
    })
}

/// The recent queries, the columns and the expanded paths, in the connection's file and in the app's state.
fn move_connection_state(services: &Arc<Services>, renamed: &RenamedCollection) -> Result<(), Thrown> {
    let store = services.connection_states.of(services, &renamed.connection)?;
    store.change(|state| with_collection_renamed(state, &renamed.database, &renamed.from, &renamed.to));
    let connection = renamed.connection.as_str();
    let columns = remembered_columns(&services.state.get().table, connection, &renamed.database, &renamed.from);
    let from_key = columns_key(connection, &renamed.database, &renamed.from);
    let to_key = columns_key(connection, &renamed.database, &renamed.to);
    services.state.dispatch(AppEvent::Table(TableEvent::ColumnsSaved { key: to_key, columns }));
    services.state.dispatch(AppEvent::Table(TableEvent::ColumnsSaved { key: from_key, columns: nothing_remembered() }));
    Ok(())
}

fn moved_pin(pin: &Pin, renamed: &RenamedCollection) -> Pin {
    let mut moved = pin.clone();
    match &mut moved {
        Pin::Collection { database, collection, .. } | Pin::SavedQuery { database, collection, .. }
            if *database == renamed.database && *collection == renamed.from =>
        {
            collection.clone_from(&renamed.to);
        }
        _ => {}
    }
    moved
}

/// The pins of the collection and of its saved queries.
fn move_pins(services: &Services, renamed: &RenamedCollection) {
    let mut all = services.state.get().nav.pins.clone();
    let Some(pins) = all.get(renamed.connection.as_str()).cloned() else { return };
    let moved: Vec<Pin> = pins.iter().map(|pin| moved_pin(pin, renamed)).collect();
    if moved != pins {
        all.insert(renamed.connection.as_str(), moved);
        services
            .state
            .dispatch(AppEvent::Nav(NavEvent::Changed { nav: NavChange { pins: Some(all), ..NavChange::default() } }));
    }
}

/// The tab of the collection shows the new name; its page keeps its query and runs it again on the refresh.
fn move_tab(services: &Services, renamed: &RenamedCollection) {
    for tab in &services.state.get().tabs.tabs {
        if let TabShows::Collection { connection, database, collection, view } = &tab.shows
            && *connection == renamed.connection
            && *database == renamed.database
            && *collection == renamed.from
        {
            let shows = TabShows::Collection {
                connection: connection.clone(),
                database: database.clone(),
                collection: renamed.to.clone(),
                view: *view,
            };
            services.state.dispatch(AppEvent::Tabs(TabsEvent::ShowsChanged { tab: tab.id.clone(), shows }));
        }
    }
}

/// The own color of the collection, kept on the connection, moves to the new name; the saved connections are read and
/// written only when it has one.
fn move_color(services: &Services, renamed: &RenamedCollection) -> Result<(), Thrown> {
    let state = services.state.get();
    let shown = state.connections.saved.iter().find(|each| each.saved.id == renamed.connection);
    let colors = shown.and_then(|shown| shown.saved.collection_colors.as_ref());
    if renamed_colors(colors, &renamed.database, &renamed.from, &renamed.to).as_ref() == colors {
        return Ok(());
    }
    let Some(connection) = find_connection(services, &renamed.connection) else { return Ok(()) };
    let collection_colors =
        renamed_colors(connection.collection_colors.as_ref(), &renamed.database, &renamed.from, &renamed.to);
    let database_colors = connection.database_colors.clone();
    write_connection(services, with_maps(connection, ColorMaps { database_colors, collection_colors }))
}

/// `manage.rename-collection`: what Datardo keeps for a collection follows its new name.
pub(crate) fn move_collection(services: &Arc<Services>, args: &Json) -> Result<(), Thrown> {
    let renamed = renamed_of(args)?;
    move_connection_state(services, &renamed)?;
    services.saved_queries.rename_collection(
        services,
        &renamed.connection,
        &renamed.database,
        &renamed.from,
        &renamed.to,
    )?;
    move_pins(services, &renamed);
    move_color(services, &renamed)?;
    move_exclusion(services, &renamed)?;
    let place = TableCollection {
        connection: renamed.connection.as_str().to_owned(),
        database: renamed.database.clone(),
        collection: renamed.from.clone(),
    };
    move_formatting(services, &place, &renamed.to);
    move_tab(services, &renamed);
    Ok(())
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let moving = Arc::clone(services);
    vec![(
        "manage.rename-collection",
        action(move |args, _, _| {
            let services = Arc::clone(&moving);
            async move { move_collection(&services, &args).map(|()| Json::Null) }
        }),
    )]
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_pins {
        use super::*;

        #[test]
        fn of_the_collection_and_its_saved_queries_follow_its_new_name() {
            let renamed = RenamedCollection {
                connection: ConnectionId::from("c"),
                database: "shop".to_owned(),
                from: "orders".to_owned(),
                to: "orders_2024".to_owned(),
            };
            let pin = Pin::Collection { database: "shop".to_owned(), collection: "orders".to_owned(), view: None };
            let other = Pin::Collection { database: "crm".to_owned(), collection: "orders".to_owned(), view: None };
            assert_eq!(
                moved_pin(&pin, &renamed),
                Pin::Collection { database: "shop".to_owned(), collection: "orders_2024".to_owned(), view: None }
            );
            assert_eq!(moved_pin(&other, &renamed), other);
        }
    }
}
