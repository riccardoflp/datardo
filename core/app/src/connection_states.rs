//! `state/<connection id>.json` in the core: one store for each connection's file, opened the first time an area
//! needs it and shared by every area that keeps something there (the columns of `table.columns`, the recent queries of
//! `saved-query.recent`, the playgrounds' databases, the console's history), so that one never writes over what
//! another set. A connection removed forgets its store. Ported from `src/main/connection-state.ts`.

use crate::services::Services;
use crate::stores::{Flushable, Kept, Stores, lock};
use datardo_runner::Thrown;
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::runner::LogKind;
use datardo_storage::Found;
use datardo_storage::connection_state::{ConnectionStateKind, connection_state_file};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The source of the lines these stores write in the Log.
const LOG_SOURCE: &str = "Datardo";

/// The store of each connection's state file, read the first time it is needed.
#[derive(Default)]
pub struct ConnectionStates {
    opened: Mutex<HashMap<ConnectionId, Arc<Kept<ConnectionStateKind>>>>,
}

impl ConnectionStates {
    /// The store of a connection's state file, read the first time it is needed and written with the others.
    ///
    /// # Errors
    /// For an id that cannot name a file.
    pub fn of(
        &self,
        services: &Arc<Services>,
        connection: &ConnectionId,
    ) -> Result<Arc<Kept<ConnectionStateKind>>, Thrown> {
        if let Some(known) = lock(&self.opened).get(connection) {
            return Ok(Arc::clone(known));
        }
        let kind = connection_state_file(connection.as_str()).map_err(|error| Thrown::message(error.to_string()))?;
        let weak = Arc::downgrade(services);
        let store = Arc::new(Kept::new(
            &services.data_folder,
            kind,
            Box::new(move |error| {
                if let Some(services) = weak.upgrade() {
                    let text = format!("What Datardo remembers of a connection could not be saved: {error}");
                    services.log(LOG_SOURCE, LogKind::Info, text);
                }
            }),
        ));
        match store.load() {
            Ok(Found::Damaged { set_aside_as }) => services.log(
                LOG_SOURCE,
                LogKind::Info,
                format!("What Datardo remembers of a connection was set aside as {}.", set_aside_as.display()),
            ),
            Err(error) => services.log(
                LOG_SOURCE,
                LogKind::Info,
                format!("What Datardo remembers of a connection could not be read: {error}"),
            ),
            Ok(_) => {}
        }
        let mut opened = lock(&self.opened);
        // Another area may have opened it meanwhile: the first one is kept.
        if let Some(known) = opened.get(connection) {
            return Ok(Arc::clone(known));
        }
        opened.insert(connection.clone(), Arc::clone(&store));
        drop(opened);
        services.stores.add(Arc::clone(&store) as Arc<dyn Flushable>);
        Ok(store)
    }

    /// Forgets the store of a connection removed: its file is deleted, and a new one starts empty. The store is no
    /// longer written with the others either, so that nothing writes the file again and the store goes.
    pub fn forget(&self, stores: &Stores, connection: &ConnectionId) {
        let forgotten = lock(&self.opened).remove(connection);
        if let Some(store) = forgotten {
            stores.remove(&(store as Arc<dyn Flushable>));
        }
    }
}
