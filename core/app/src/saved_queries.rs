//! Ported from `src/main/saved-queries.ts`
//!
//! The saved-query area in the core: the queries saved *for me* of each connection (`saved-queries/<connection
//! id>.json`), the recent queries of each collection (in `state/<connection id>.json`), and the queries folders, read
//! with the limits of T5 (`saved-query.read-folder`). After each change it tells the window which connection's queries
//! changed (the `changed` event of the saved-query slice), so that the open queries list, Go to and **Pinned** read
//! them again.
//!
//! Each reading warns once about the files it could not read that were not reported yet (`skipped_warning`), for the
//! first connection with the folder.
//!
//! A queries folder that was read is watched while a connection has it ([`watch`]): TypeScript's `fs.watch` became a
//! look at the folder every 500 ms, since no crate of D79 watches files.

use crate::files::io_thrown;
use crate::services::Services;
use crate::stores::{Flushable, Kept, lock};
use datardo_features::nav::pin::is_same_pin;
use datardo_features::saved_query::read_folder::{READ_FOLDER_ACTION, folder_queries_of, skipped_warning};
use datardo_runner::Thrown;
use datardo_runner::notify::Notice;
use datardo_runner::ports::StateHolder;
use datardo_shared::feature::After;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::to_json;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppEvent;
use datardo_shared::state::nav::{NavChange, NavEvent, Pin};
use datardo_shared::state::runner::LogKind;
use datardo_shared::state::saved_query::SavedQueryEvent;
use datardo_storage::Found;
use datardo_storage::StoredFile;
use datardo_storage::connection_state::{
    StoredRecentQuery, connection_state_file, recent_queries_in, with_recent_queries,
};
use datardo_storage::queries_folder::{
    QueryFolderReading, delete_query_file, read_queries_folder, rename_query_file, write_query_file,
};
use datardo_storage::saved_queries::{
    SavedQueriesFile, SavedQueriesKind, StoredSavedQuery, saved_queries_file, saved_query_of, stored_query_of,
    with_collection_queries, with_collection_renamed, with_queries_moved, without_collection,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The source of the lines this area writes in the Log.
const SOURCE: &str = "saved-query";

/// A collection of a connection.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CollectionWhere {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// What a file step does to a file of a queries folder (`saved-query.file`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileChange {
    /// Writes it.
    Write,
    /// Renames it.
    Rename,
    /// Deletes it.
    Delete,
}

/// The queries saved for me of every connection, opened when first needed.
#[derive(Default)]
pub struct SavedQueries {
    mine: Mutex<HashMap<ConnectionId, Arc<Kept<SavedQueriesKind>>>>,
    /// The files skipped already reported, by queries folder (`folder_key`): each is warned about once.
    reported: Mutex<HashMap<String, Json>>,
    /// The queries folders watched (`folder_key`): each once, whatever the connections that share it.
    watched: Mutex<HashSet<String>>,
}

/// How often a watched folder is looked at.
const WATCH_EVERY: Duration = Duration::from_millis(500);

/// How long a folder must stay as it is after a change before it is read again.
const SETTLED_AFTER: Duration = Duration::from_millis(250);

/// The most entries a look at a folder counts, beyond the 2,000 files read.
const MOST_WATCHED: usize = 10_000;

/// What a look at a folder sees: each file below it, at most six levels down, with its size and its time of change.
fn fingerprint(folder: &Path) -> u64 {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut seen = Vec::new();
    let mut folders = vec![(folder.to_path_buf(), 0_usize)];
    while let Some((at, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else { continue };
        for entry in entries.flatten() {
            if seen.len() >= MOST_WATCHED {
                break;
            }
            let Ok(metadata) = entry.metadata() else { continue };
            if metadata.is_dir() {
                if depth < 6 {
                    folders.push((entry.path(), depth + 1));
                }
                continue;
            }
            seen.push((entry.path(), metadata.len(), metadata.modified().ok()));
        }
    }
    seen.sort();
    let mut hasher = DefaultHasher::new();
    seen.hash(&mut hasher);
    hasher.finish()
}

async fn look_at(folder: &Path) -> u64 {
    let folder = folder.to_path_buf();
    tokio::task::spawn_blocking(move || fingerprint(&folder)).await.unwrap_or_default()
}

/// Watches a queries folder, with its folders, while a connection has it: a file created, changed or deleted, by
/// Datardo, by git or by hand, tells its connections 250 ms after the last change, and the window reads it again.
/// The folder is looked at every 500 ms, with no watcher of the system (no crate of D79 has one).
pub fn watch(services: &Arc<Services>, folder: &str) {
    let key = folder_key(folder);
    if !lock(&services.saved_queries.watched).insert(key.clone()) {
        return;
    }
    let weak = Arc::downgrade(services);
    let path = resolved(folder);
    tokio::spawn(async move {
        let mut last = look_at(&path).await;
        loop {
            tokio::time::sleep(WATCH_EVERY).await;
            let Some(services) = weak.upgrade() else { return };
            if connections_of_folder(&services, &key).is_empty() {
                lock(&services.saved_queries.watched).remove(&key);
                return;
            }
            drop(services);
            let mut now = look_at(&path).await;
            if now == last {
                continue;
            }
            loop {
                tokio::time::sleep(SETTLED_AFTER).await;
                let again = look_at(&path).await;
                if again == now {
                    break;
                }
                now = again;
            }
            last = now;
            let Some(services) = weak.upgrade() else { return };
            for connection in connections_of_folder(&services, &key) {
                changed(&services, &connection);
            }
        }
    });
}

fn log(services: &Services, text: &str) {
    services.log(SOURCE, LogKind::Info, text);
}

/// A path made absolute, with its `.` and `..` resolved, as Node's `path.resolve` gives it.
fn resolved(path: &str) -> PathBuf {
    use std::path::Component;
    let full = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
    let mut out = PathBuf::new();
    for component in full.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The key of a queries folder: the same folder written two ways is the same one.
fn folder_key(folder: &str) -> String {
    let text = resolved(folder).to_string_lossy().into_owned();
    if cfg!(any(windows, target_os = "macos")) { text.to_lowercase() } else { text }
}

/// Tells the window that the queries of a connection changed.
pub fn changed(services: &Services, connection: &ConnectionId) {
    services.state.dispatch(AppEvent::SavedQuery(SavedQueryEvent::Changed { connection: connection.clone() }));
}

/// The connections whose queries folder is this one.
fn connections_of_folder(services: &Services, key: &str) -> Vec<ConnectionId> {
    services
        .state
        .get()
        .connections
        .saved
        .iter()
        .filter(|each| {
            let folder = each.saved.queries_folder.as_deref().unwrap_or_default().trim();
            !folder.is_empty() && folder_key(folder) == key
        })
        .map(|each| each.saved.id.clone())
        .collect()
}

impl SavedQueries {
    fn store(
        &self,
        services: &Arc<Services>,
        connection: &ConnectionId,
    ) -> Result<Arc<Kept<SavedQueriesKind>>, Thrown> {
        if let Some(known) = lock(&self.mine).get(connection) {
            return Ok(Arc::clone(known));
        }
        let kind = saved_queries_file(connection.as_str()).map_err(|error| io_thrown(&error))?;
        let weak = Arc::downgrade(services);
        let store = Arc::new(Kept::new(
            &services.data_folder,
            kind,
            Box::new(move |error| {
                if let Some(services) = weak.upgrade() {
                    log(&services, &format!("The saved queries could not be saved: {error}"));
                }
            }),
        ));
        match store.load() {
            Ok(Found::Damaged { set_aside_as }) => log(
                services,
                &format!("The saved queries of a connection were set aside as {}.", set_aside_as.display()),
            ),
            Err(error) => log(services, &format!("The saved queries of a connection could not be read: {error}")),
            Ok(_) => {}
        }
        let mut mine = lock(&self.mine);
        if let Some(known) = mine.get(connection) {
            return Ok(Arc::clone(known));
        }
        mine.insert(connection.clone(), Arc::clone(&store));
        drop(mine);
        services.stores.add(Arc::clone(&store) as Arc<dyn Flushable>);
        Ok(store)
    }

    /// Every query saved for me on a connection.
    ///
    /// # Errors
    /// For an id that cannot name a file.
    pub fn mine_of(
        &self,
        services: &Arc<Services>,
        connection: &ConnectionId,
    ) -> Result<Vec<StoredSavedQuery>, Thrown> {
        Ok(self.store(services, connection)?.read(|file| file.queries.clone()))
    }

    /// `saved-query.set-mine`: the queries saved for me of one collection, the whole list after the change.
    ///
    /// # Errors
    /// When the file was written by a newer Datardo.
    pub fn set_mine(&self, services: &Arc<Services>, place: &CollectionWhere, queries: &[Json]) -> Result<(), Thrown> {
        let store = self.store(services, &place.connection)?;
        let read: Vec<StoredSavedQuery> =
            queries.iter().filter_map(Json::as_object).filter_map(saved_query_of).collect();
        if !store.change(|file| with_collection_queries(file, &place.database, &place.collection, &read)) {
            return Err(Thrown::message("The saved queries were written by a newer Datardo: they are not changed."));
        }
        changed(services, &place.connection);
        Ok(())
    }

    /// The queries saved for me of a collection renamed take its new name (`manage.rename-collection`), written now.
    ///
    /// # Errors
    /// When the file was written by a newer Datardo, or cannot be written.
    pub fn rename_collection(
        &self,
        services: &Arc<Services>,
        connection: &ConnectionId,
        database: &str,
        from: &str,
        to: &str,
    ) -> Result<(), Thrown> {
        let store = self.store(services, connection)?;
        if !store.read(|file| file.queries.iter().any(|each| each.database == database && each.collection == from)) {
            return Ok(());
        }
        if !store.change(|file| with_collection_renamed(file, database, from, to)) {
            return Err(Thrown::message("The saved queries were written by a newer Datardo and were not moved."));
        }
        Flushable::flush(store.as_ref()).map_err(|error| io_thrown(&error))?;
        changed(services, connection);
        Ok(())
    }

    /// The queries saved *for me* of a collection moved to another database or connection (`transfer.move`) follow
    /// it; one whose name is taken there is kept under `<name> (<database>.<collection>)`.
    ///
    /// # Errors
    /// When a file is of a newer Datardo, or cannot be written.
    pub fn move_collection(
        &self,
        services: &Arc<Services>,
        from: (&ConnectionId, &str, &str),
        to: (&ConnectionId, &str, &str),
    ) -> Result<(), Thrown> {
        let (source, target) = (self.store(services, from.0)?, self.store(services, to.0)?);
        let (without, moved) = source.read(|file| without_collection(file, from.1, from.2));
        if moved.is_empty() {
            return Ok(());
        }
        let newer = || Thrown::message("The saved queries were written by a newer Datardo and were not moved.");
        if from.0 == to.0 {
            if !source.change(|_| with_queries_moved(&without, &moved, to.1, to.2)) {
                return Err(newer());
            }
        } else if !target.change(|file| with_queries_moved(file, &moved, to.1, to.2)) || !source.set(without) {
            return Err(newer());
        }
        for (store, connection) in [(&source, from.0), (&target, to.0)] {
            Flushable::flush(store.as_ref()).map_err(|error| io_thrown(&error))?;
            changed(services, connection);
        }
        Ok(())
    }

    /// `saved-query.forget-connection`: deletes the file of the queries saved for me of a connection removed.
    ///
    /// # Errors
    /// When the file cannot be deleted.
    pub async fn forget_connection(&self, services: &Arc<Services>, connection: &ConnectionId) -> Result<(), Thrown> {
        let forgotten = lock(&self.mine).remove(connection);
        if let Some(store) = forgotten {
            store.set(SavedQueriesFile::default());
            services.stores.remove(&(store as Arc<dyn Flushable>));
        }
        let kind = saved_queries_file(connection.as_str()).map_err(|error| io_thrown(&error))?;
        match tokio::fs::remove_file(services.data_folder.join(kind.path())).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io_thrown(&error)),
            _ => Ok(()),
        }
    }

    /// How many queries are saved for me on a connection, and whether it has a file of `state/`.
    ///
    /// # Errors
    /// For an id that cannot name a file.
    pub async fn removal_counts(&self, services: &Arc<Services>, connection: &ConnectionId) -> Result<Json, Thrown> {
        let saved_queries = self.mine_of(services, connection)?.len();
        let state = connection_state_file(connection.as_str()).map_err(|error| io_thrown(&error))?;
        let remembers = tokio::fs::metadata(services.data_folder.join(state.path())).await.is_ok();
        Ok(serde_json::json!({ "savedQueries": saved_queries, "remembers": remembers }))
    }
}

/// The recent queries of a collection, newest first.
///
/// # Errors
/// For an id that cannot name a file.
pub fn recent_of(services: &Arc<Services>, place: &CollectionWhere) -> Result<Vec<StoredRecentQuery>, Thrown> {
    let store = services.connection_states.of(services, &place.connection)?;
    Ok(store.read(|state| recent_queries_in(state, &place.database, &place.collection)))
}

/// `saved-query.set-recent`: the recent queries of one collection, the whole list after the change.
///
/// # Errors
/// When the file was written by a newer Datardo.
pub fn set_recent(services: &Arc<Services>, place: &CollectionWhere, recent: &[Json]) -> Result<(), Thrown> {
    let store = services.connection_states.of(services, &place.connection)?;
    let read: Vec<StoredRecentQuery> = recent
        .iter()
        .filter_map(Json::as_object)
        .filter_map(|each| {
            let query = stored_query_of(each.get("query"))?;
            let at = each.get("at").and_then(Json::as_f64)?;
            Some(StoredRecentQuery { query, at })
        })
        .collect();
    if !store.change(|state| with_recent_queries(state, &place.database, &place.collection, &read)) {
        return Err(Thrown::message(
            "What Datardo remembers of the connection was written by a newer Datardo: it is not changed.",
        ));
    }
    changed(services, &place.connection);
    Ok(())
}

/// The reading of a queries folder as the window receives it: the folder as given, and its files.
fn reading_json(folder: &str, reading: &QueryFolderReading) -> Json {
    serde_json::json!({ "folder": folder, "files": reading.files })
}

/// Reads the folder now; when it exists, the pins of its queries whose file is gone are taken away.
async fn read_now(services: &Services, folder: &str) -> QueryFolderReading {
    let path = PathBuf::from(folder);
    let read = tokio::task::spawn_blocking(move || {
        let reading = read_queries_folder(&path);
        let exists = path.is_dir();
        (reading, exists)
    })
    .await;
    match read {
        Ok((Ok(reading), exists)) => {
            report(services, &folder_key(folder), &reading);
            if exists {
                forget_pins_of_gone_files(services, &folder_key(folder), &reading);
            }
            reading
        }
        Ok((Err(error), _)) => {
            log(services, &format!("The queries folder {folder} could not be read: {error}"));
            QueryFolderReading { folder: PathBuf::from(folder), files: Vec::new() }
        }
        Err(error) => {
            log(services, &format!("The queries folder {folder} could not be read: {error}"));
            QueryFolderReading { folder: PathBuf::from(folder), files: Vec::new() }
        }
    }
}

/// The warning about the files skipped that were not reported yet, for the first connection with this folder.
fn report(services: &Services, key: &str, reading: &QueryFolderReading) {
    let read = {
        let mut reported = lock(&services.saved_queries.reported);
        let read = folder_queries_of(Some(&serde_json::json!({ "files": reading.files })), reported.get(key));
        reported.insert(key.to_owned(), to_json(&read.reported));
        read
    };
    let Some(connection) = connections_of_folder(services, key).into_iter().next() else {
        return;
    };
    let Some(After::Notify { level, text, actions, .. }) = skipped_warning(&read.fresh, &connection) else {
        return;
    };
    let mut notice = Notice::new(READ_FOLDER_ACTION, level, text);
    notice.actions = actions;
    notice.element = Some("saved-query.read-folder@notification".to_owned());
    notice.connection = Some(connection.as_str().to_owned());
    services.notify(notice);
}

/// The files of a queries folder, `{ folder, files }`.
pub async fn reading(services: &Services, folder: &str) -> Json {
    reading_json(folder, &read_now(services, folder).await)
}

/// The pins of the queries in the folder whose file is no longer there are taken away.
fn forget_pins_of_gone_files(services: &Services, key: &str, reading: &QueryFolderReading) {
    let files: Vec<&str> = reading.files.iter().map(|each| each.file.as_str()).collect();
    let mut pins = services.state.get().nav.pins.clone();
    let mut any = false;
    for connection in connections_of_folder(services, key) {
        let before = pins.get(connection.as_str()).cloned().unwrap_or_default();
        let after: Vec<Pin> = before
            .iter()
            .filter(|pin| match pin {
                Pin::SavedQuery {
                    place: Some(datardo_shared::state::nav::SavedQueryPlace::Folder),
                    file: Some(file),
                    ..
                } => files.contains(&file.as_str()),
                _ => true,
            })
            .cloned()
            .collect();
        if after.len() != before.len() {
            pins.insert(connection.as_str(), after);
            any = true;
        }
    }
    if any {
        services
            .state
            .dispatch(AppEvent::Nav(NavEvent::Changed { nav: NavChange { pins: Some(pins), ..NavChange::default() } }));
    }
}

/// Something in the folder was changed by Datardo: it is read again at once, and its connections told.
pub async fn folder_changed(services: &Services, folder: &str) {
    read_now(services, folder).await;
    for connection in connections_of_folder(services, &folder_key(folder)) {
        changed(services, &connection);
    }
}

/// Writes, renames or deletes a file of a queries folder (`saved-query.file`); the error starts with `failure`.
///
/// # Errors
/// *`failure` `<the system's reason>`*.
pub async fn change_file(
    services: &Services,
    change: FileChange,
    folder: &str,
    file: &str,
    given: (Option<String>, Option<String>),
    failure: &str,
) -> Result<(), Thrown> {
    let (text, to) = given;
    let (queries_folder, file_name) = (PathBuf::from(folder), file.to_owned());
    let done = tokio::task::spawn_blocking(move || {
        let folder: &Path = &queries_folder;
        match change {
            FileChange::Write => write_query_file(folder, &file_name, text.as_deref().unwrap_or_default()),
            FileChange::Rename => rename_query_file(folder, &file_name, to.as_deref().unwrap_or_default()),
            FileChange::Delete => delete_query_file(folder, &file_name),
        }
    })
    .await
    .map_err(|error| std::io::Error::other(error.to_string()))
    .and_then(|done| done);
    if let Err(error) = done {
        return Err(Thrown::message(format!("{failure} {error}")));
    }
    folder_changed(services, folder).await;
    Ok(())
}

/// `saved-query.set-pin`: the pin of a saved query follows it (`to`), or goes with it (`to` is `null`).
pub fn set_pin(services: &Services, connection: &ConnectionId, from: &Json, to: &Json) {
    let Some(before) = crate::stored::read_pin(from) else { return };
    let after = if to.is_null() { None } else { crate::stored::read_pin(to) };
    let mut pins = services.state.get().nav.pins.clone();
    let list = pins.get(connection.as_str()).cloned().unwrap_or_default();
    let next: Vec<Pin> = list
        .into_iter()
        .flat_map(|pin| if is_same_pin(&pin, &before) { after.clone().into_iter().collect() } else { vec![pin] })
        .collect();
    pins.insert(connection.as_str(), next);
    services
        .state
        .dispatch(AppEvent::Nav(NavEvent::Changed { nav: NavChange { pins: Some(pins), ..NavChange::default() } }));
}

/// The connection named by an action's arguments.
///
/// # Errors
/// *The action needs the id of a connection.*
pub fn connection_of_args(args: &Json) -> Result<ConnectionId, Thrown> {
    match crate::actions::fields(args).get("connection").and_then(Json::as_str) {
        Some(id) if !id.is_empty() => Ok(ConnectionId::from(id)),
        _ => Err(Thrown::message("The action needs the id of a connection.")),
    }
}

/// `saved-query.file` `{ queriesFolder, file, text?, to?, failure? }`: a file of a queries folder written, renamed or
/// deleted by its path inside the folder, which it never leaves; the error starts with `failure`. What
/// `crate::files` carries out for the file steps of this writer.
///
/// # Errors
/// When the step names no file, or the change fails.
pub async fn query_file(
    services: &Services,
    change: Option<FileChange>,
    path: &str,
    args: &Json,
) -> Result<(), Thrown> {
    let fields: &JsonObject = crate::actions::fields(args);
    let text_of = |name: &str| fields.get(name).and_then(Json::as_str).map(str::to_owned);
    let (Some(change), Some(folder), Some(file)) = (change, text_of("queriesFolder"), text_of("file")) else {
        return Err(Thrown::message(format!("Datardo has no writer for {path}.")));
    };
    let failure = text_of("failure").unwrap_or_default();
    change_file(services, change, &folder, &file, (text_of("text"), text_of("to")), &failure).await
}

/// The writer of the file steps on the files of a queries folder.
pub const QUERY_FILE_WRITER: &str = "saved-query.file";

#[cfg(test)]
mod tests {
    use super::*;

    mod the_key_of_a_folder {
        use super::*;

        #[test]
        fn is_the_same_for_the_same_folder_written_two_ways() {
            assert_eq!(folder_key("/tmp/other/../queries/."), folder_key("/tmp/queries"));
            assert!(std::path::Path::new(&folder_key("queries")).is_absolute());
        }
    }

    mod a_watched_folder {
        use super::*;

        #[test]
        #[allow(clippy::unwrap_used)]
        fn looks_different_once_a_file_is_added_below_it_and_the_same_otherwise() {
            let folder = std::env::temp_dir().join(format!("datardo-watch-{}", std::process::id()));
            let below = folder.join("shop").join("orders");
            std::fs::create_dir_all(&below).unwrap();
            let before = fingerprint(&folder);
            assert_eq!(fingerprint(&folder), before);
            std::fs::write(below.join("pulled.json"), "{}").unwrap();
            assert_ne!(fingerprint(&folder), before);
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }
}
