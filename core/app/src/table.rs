//! Ported from `src/main/table.ts`
//!
//! What the table area does in the core: it loads what `state/<connection id>.json` remembers of the columns of each
//! collection into the app's state when Datardo starts, and writes it again when `table.expand`, `table.collapse` or
//! `table.arrange-columns` change it (`table.save-columns`). The file keeps every field it does not know, so the recent
//! queries and the other parts data.md lists stay as they are. The one store of each connection's file is
//! [`crate::connection_states`], shared with the other areas that keep something there.

use crate::actions::fields;
use crate::services::Services;
use datardo_runner::Thrown;
use datardo_runner::ports::StateHolder;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppEvent;
use datardo_shared::state::record::Record;
use datardo_shared::state::table::{RememberedColumns, RememberedLayout, TableEvent, columns_key, remembered_columns};
use datardo_shared::state::tabs::TabsEvent;
use datardo_storage::connection_state::{StoredColumns, columns_in, with_columns};
use std::sync::Arc;

/// A collection of a connection, as the actions of the table area name it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CollectionWhere {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// The layout as the state keeps it, from what the file keeps; what is not one is left out.
fn layout_of(object: &JsonObject) -> RememberedLayout {
    serde_json::from_value(Json::Object(object.clone())).unwrap_or_default()
}

/// The layout as the file keeps it.
fn object_of(layout: &RememberedLayout) -> JsonObject {
    match serde_json::to_value(layout) {
        Ok(Json::Object(object)) => object,
        _ => JsonObject::new(),
    }
}

/// Loads the columns a connection's file remembers into the app's state.
fn load_columns(services: &Arc<Services>, connection: &ConnectionId) {
    let Ok(store) = services.connection_states.of(services, connection) else { return };
    let columns: Record<RememberedColumns> = store
        .read(columns_in)
        .into_iter()
        .map(|each| {
            let remembered =
                RememberedColumns { layout: layout_of(&each.columns.layout), expanded: each.columns.expanded };
            (columns_key(connection.as_str(), &each.database, &each.collection), remembered)
        })
        .collect();
    services.state.dispatch(AppEvent::Table(TableEvent::ColumnsLoaded { connection: connection.clone(), columns }));
}

/// Loads the columns of every saved connection, and forgets those of a connection removed (its state file's store
/// too).
pub fn start(services: &Arc<Services>) {
    let saved: Vec<ConnectionId> =
        services.state.get().connections.saved.iter().map(|each| each.saved.id.clone()).collect();
    for connection in &saved {
        load_columns(services, connection);
    }
    let weak = Arc::downgrade(services);
    services.state.listen(Arc::new(move |event, _| {
        if let (AppEvent::Tabs(TabsEvent::ConnectionRemoved { connection, .. }), Some(services)) =
            (event, weak.upgrade())
        {
            services.connection_states.forget(&services.stores, connection);
            let connection = connection.clone();
            // Out of the listener: it dispatches, and the state holder calls listeners after each event.
            crate::services::spawn(async move {
                services.state.dispatch(AppEvent::Table(TableEvent::ConnectionForgotten { connection }));
            });
        }
    }));
}

/// A text field the action needs.
///
/// # Errors
/// *The action needs `name`.*
pub fn text_field(args: &Json, name: &str) -> Result<String, Thrown> {
    fields(args)
        .get(name)
        .and_then(Json::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Thrown::message(format!("The action needs {name}.")))
}

/// `table.save-columns`: remembers the expanded paths (`{ connection, database, collection, expanded }`) or the layout
/// (`{ …, layout }`) of a collection, in the app's state and in the connection's file.
///
/// # Errors
/// When a name is missing, or the connection's id cannot name a file.
pub fn save_columns(services: &Arc<Services>, args: &Json) -> Result<(), Thrown> {
    let place = CollectionWhere {
        connection: text_field(args, "connection")?,
        database: text_field(args, "database")?,
        collection: text_field(args, "collection")?,
    };
    let before = remembered_columns(&services.state.get().table, &place.connection, &place.database, &place.collection);
    let given = fields(args);
    let layout = match given.get("layout") {
        Some(Json::Object(layout)) => layout_of(layout),
        _ => before.layout,
    };
    let expanded = match given.get("expanded") {
        Some(Json::Array(expanded)) => expanded.iter().filter_map(Json::as_str).map(str::to_owned).collect(),
        _ => before.expanded,
    };
    let after = RememberedColumns { layout, expanded };
    let key = columns_key(&place.connection, &place.database, &place.collection);
    services.state.dispatch(AppEvent::Table(TableEvent::ColumnsSaved { key, columns: after.clone() }));
    let store = services.connection_states.of(services, &ConnectionId::from(place.connection.as_str()))?;
    let stored = StoredColumns { layout: object_of(&after.layout), expanded: after.expanded };
    store.change(|state| with_columns(state, &place.database, &place.collection, &stored));
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    mod the_layout {
        use super::*;

        #[test]
        fn goes_from_the_file_to_the_state_and_back_as_it_was() {
            let kept = json!({ "hidden": ["a"], "order": ["b", "a"], "widths": { "a": 120 } });
            let layout = layout_of(kept.as_object().unwrap());
            assert_eq!(layout.hidden, Some(vec!["a".to_owned()]));
            assert_eq!(Json::Object(object_of(&layout)), kept);
        }

        #[test]
        fn is_natural_when_the_file_keeps_none_it_can_read() {
            let layout = layout_of(json!({ "hidden": "a" }).as_object().unwrap());
            assert_eq!(layout, RememberedLayout::default());
        }
    }
}
