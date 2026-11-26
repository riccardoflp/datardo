//! Ported from `src/main/undo.ts`
//!
//! The undo history in the core: `undo/index.json` at version 1 (data.md), loaded at start into the app's state and
//! written a moment after each change and at quit; the limits applied at start, with the files of the folder
//! (`undo.limits`), and again after each change of a `datardo.undo` setting. An index that could not be read, or was
//! written by a newer Datardo, deletes no file (RS4).

use crate::areas::tell_how_found;
use crate::services::{Services, spawn};
use crate::stores::{Flushable, Kept, lock};
use datardo_features::undo::text::store_text;
use datardo_runner::Thrown;
use datardo_runner::ports::StateHolder;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppEvent;
use datardo_shared::state::settings::SettingsEvent;
use datardo_shared::state::undo::{UndoEntry, UndoEvent};
use datardo_storage::Found;
use datardo_storage::undo::{
    StoredUndoEntry, UndoIndexFile, entry_of, has_damaged_index, list_operation_files, with_operations,
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The identifier of the feature that applies the limits.
const LIMITS_FEATURE: &str = "undo.limits";

/// `undo/index.json`, how it was found in this run, and the sizes of the operations' files written until their
/// operation is added to it.
pub struct UndoHistory {
    store: Arc<Kept<UndoIndexFile>>,
    found: Mutex<Found>,
    /// The sizes of the files written, until their operation is added to the index (`undo.write-operation`).
    pub(crate) written: Mutex<HashMap<String, u64>>,
}

/// An entry of the state as the index stores it.
#[must_use]
pub fn stored_of(entry: &UndoEntry) -> Option<StoredUndoEntry> {
    entry_of(to_json(entry).as_object()?).ok()
}

/// An entry of the index as the state lists it.
#[must_use]
pub fn entry_of_stored(stored: &StoredUndoEntry) -> Option<UndoEntry> {
    serde_json::to_value(stored).ok().and_then(|value| serde_json::from_value(value).ok())
}

impl UndoHistory {
    /// Opens nothing yet: [`start`] reads the file.
    #[must_use]
    pub fn new(store: Kept<UndoIndexFile>) -> Self {
        Self { store: Arc::new(store), found: Mutex::new(Found::Missing), written: Mutex::new(HashMap::new()) }
    }

    /// How the index was found in this run: what decides whether files with no operation may be deleted (RS4).
    #[must_use]
    pub fn found(&self) -> Found {
        lock(&self.found).clone()
    }

    /// The operations as the state lists them, from the index.
    #[must_use]
    pub fn entries(&self) -> Vec<UndoEntry> {
        self.store.read(|index| index.operations.iter().filter_map(entry_of_stored).collect())
    }

    /// Writes the operations of the history, as the state now lists them.
    ///
    /// # Errors
    /// When the index may not be written: it was written by a newer Datardo.
    pub fn write_entries(&self, entries: &[UndoEntry]) -> Result<(), Thrown> {
        let operations: Vec<StoredUndoEntry> = entries.iter().filter_map(stored_of).collect();
        if self.store.change(|index| with_operations(index, operations)) {
            Ok(())
        } else {
            Err(Thrown::message(store_text::NEWER))
        }
    }
}

/// The kind of how the index was found, as `undo.limits` is told: `missing`, `current`, `older`, `newer`, `damaged`.
fn kind_of(found: &Found) -> Json {
    to_json(found).get("kind").cloned().unwrap_or(Json::Null)
}

/// Applies the limits; at start, with how the index was found and the files of the folder.
async fn apply_limits(services: Arc<Services>, at_start: bool) {
    let args = if at_start {
        let folder = services.data_folder.clone();
        let read =
            tokio::task::spawn_blocking(move || (list_operation_files(&folder), has_damaged_index(&folder))).await;
        let (files, damaged_before) = match read {
            Ok((files, damaged)) => (files.unwrap_or_default(), damaged.unwrap_or(false)),
            Err(_) => (Vec::new(), false),
        };
        let files: Vec<Json> =
            files.iter().map(|file| json!({ "name": file.name, "time": to_json(file)["time"] })).collect();
        json!({ "start": { "index": kind_of(&services.undo.found()), "files": files, "damagedBefore": damaged_before } })
    } else {
        json!({})
    };
    services.start(Services::app_intent(LIMITS_FEATURE, Some(args))).await;
}

/// Loads `undo/index.json`, says when it was set aside or is newer, and applies the limits.
pub fn start(services: &Arc<Services>) {
    let history = &services.undo;
    let found = history.store.load();
    if let Ok(found) = &found {
        *lock(&history.found) = found.clone();
    }
    services.state.dispatch(AppEvent::Undo(UndoEvent::Loaded {
        entries: history.entries(),
        writable: history.store.is_writable(),
    }));
    services.stores.add(Arc::clone(&history.store) as Arc<dyn Flushable>);
    tell_how_found(services, found, "the undo history", "undo.show");
    let weak = Arc::downgrade(services);
    services.state.listen(Arc::new(move |event, _| {
        if let AppEvent::Settings(SettingsEvent::Changed { name, .. }) = event
            && name.starts_with("datardo.undo.")
            && let Some(services) = weak.upgrade()
        {
            spawn(apply_limits(services, false));
        }
    }));
    spawn(apply_limits(Arc::clone(services), true));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    mod the_entries {
        use super::*;

        #[test]
        fn go_from_the_state_to_the_index_and_back_as_they_were() {
            let listed = json!({
                "id": "mh2k1", "time": 1_762_900_000_000_i64, "connection": "c-local", "connectionName": "Local",
                "title": "Delete 3 documents from shop.orders", "inserted": 0, "updated": 0, "deleted": 3,
                "size": 812, "engine": "mongodb", "database": "shop", "collection": "orders"
            });
            let entry: UndoEntry = serde_json::from_value(listed.clone()).unwrap();
            let stored = stored_of(&entry).unwrap();
            assert_eq!(stored.deleted, 3.0);
            assert_eq!(to_json(&entry_of_stored(&stored).unwrap()), listed);
        }

        #[test]
        fn of_redis_keep_their_database() {
            let listed = json!({
                "id": "mh2k2", "time": 1, "connection": "c", "connectionName": "Cache", "title": "Delete 1 key",
                "inserted": 0, "updated": 0, "deleted": 1, "size": 10, "undone": 5, "engine": "redis", "database": 2
            });
            let entry: UndoEntry = serde_json::from_value(listed.clone()).unwrap();
            assert_eq!(to_json(&entry_of_stored(&stored_of(&entry).unwrap()).unwrap()), listed);
        }
    }
}
