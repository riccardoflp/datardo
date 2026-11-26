//! Ported from `src/main/undo-actions.ts`
//!
//! The actions of the undo history the runner carries out (`undo.*`): its reads, which compute fingerprints, writing an
//! operation's file and adding it to `undo/index.json`, removing operations with their files, and marking one undone;
//! and `connection.set-keeps-undo`, which saves whether a connection keeps its undo history (`undo.per-connection`).
//! An operation's file is written before its entry is added, so that an entry never names a file that is not there.

use crate::actions::{action, at_once, fields};
use crate::connections::{find_connection, write_connection};
use crate::files::io_thrown;
use crate::services::Services;
use crate::stores::lock;
use crate::undo::entry_of_stored;
use crate::undo_reads::{keep, read_current};
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, CancellationToken, StateHolder};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::connection::SavedConnection;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppEvent;
use datardo_shared::state::undo::{OperationId, PageMessage, UndoEntry, UndoEvent};
use datardo_shared::target::Target;
use datardo_storage::undo::{
    OperationFile, delete_operation_files, delete_orphan_files, entry_of, read_operation_file, write_operation_file,
};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

fn operation_of(args: &Json) -> Result<OperationId, Thrown> {
    fields(args)
        .get("operation")
        .and_then(Json::as_str)
        .map(OperationId::from)
        .ok_or_else(|| Thrown::message("The action needs an operation."))
}

fn texts_of(value: Option<&Json>) -> Vec<String> {
    value
        .and_then(Json::as_array)
        .map(|all| all.iter().filter_map(Json::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn object_of(value: Option<&Json>) -> JsonObject {
    value.and_then(Json::as_object).cloned().unwrap_or_default()
}

/// Runs a blocking change of the data folder on tokio's threads for it.
async fn on_disk<T: Send + 'static>(
    run: impl FnOnce(PathBuf) -> std::io::Result<T> + Send + 'static,
    folder: PathBuf,
) -> Result<T, Thrown> {
    match tokio::task::spawn_blocking(move || run(folder)).await {
        Ok(done) => done.map_err(|error| io_thrown(&error)),
        Err(error) => Err(Thrown::message(error.to_string())),
    }
}

/// `undo.write-operation` `{ operation, records }`: writes the operation's file once; gives its size.
async fn write_operation(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let operation = operation_of(&args)?;
    let records = object_of(fields(&args).get("records"));
    let id = operation.as_str().to_owned();
    let size =
        on_disk(move |folder| write_operation_file(&folder, &id, &records), services.data_folder.clone()).await?;
    lock(&services.undo.written).insert(operation.as_str().to_owned(), size);
    Ok(Json::from(size))
}

/// `undo.add-operation` `{ entry }`: adds the operation to the history, with the size of its file.
fn add_operation(services: &Services, args: &Json) -> Result<(), Thrown> {
    let mut stored = entry_of(&object_of(fields(args).get("entry"))).map_err(|error| Thrown::message(error.0))?;
    if let Some(size) = lock(&services.undo.written).remove(&stored.id) {
        #[allow(clippy::cast_precision_loss)]
        let size = size as f64;
        stored.size = size;
    }
    let entry = entry_of_stored(&stored).ok_or_else(|| Thrown::message("The operation could not be read."))?;
    services.state.dispatch(AppEvent::Undo(UndoEvent::Recorded { entry }));
    services.undo.write_entries(&services.state.get().undo.entries)
}

/// Removes operations from the history, then deletes their files.
async fn remove_operations(services: &Services, operations: Vec<OperationId>) -> Result<(), Thrown> {
    if operations.is_empty() {
        return Ok(());
    }
    services.state.dispatch(AppEvent::Undo(UndoEvent::Removed { operations: operations.clone() }));
    services.undo.write_entries(&services.state.get().undo.entries)?;
    let ids: Vec<String> = operations.iter().map(|each| each.as_str().to_owned()).collect();
    on_disk(move |folder| delete_operation_files(&folder, &ids), services.data_folder.clone()).await
}

/// `undo.forget-connection` `{ connection }` (or the connection's id): the operations of a connection removed.
async fn forget_connection(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let connection = match &args {
        Json::String(id) => Some(id.as_str()),
        _ => fields(&args).get("connection").and_then(Json::as_str),
    };
    let operations: Vec<OperationId> = services
        .state
        .get()
        .undo
        .entries
        .iter()
        .filter(|each| Some(each.connection.as_str()) == connection)
        .map(|each| each.id.clone())
        .collect();
    remove_operations(&services, operations).await.map(|()| Json::Null)
}

/// `undo.mark-undone` `{ operation, pageMessage? }`: the operation stays listed as undone, and its file is deleted.
async fn mark_undone(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let operation = operation_of(&args)?;
    services.state.dispatch(AppEvent::Undo(UndoEvent::Undone { operation: operation.clone(), time: services.now() }));
    services.undo.write_entries(&services.state.get().undo.entries)?;
    let ids = vec![operation.as_str().to_owned()];
    on_disk(move |folder| delete_operation_files(&folder, &ids), services.data_folder.clone()).await?;
    if let Some(message) = fields(&args).get("pageMessage").and_then(Json::as_str) {
        let message = Some(PageMessage { text: message.to_owned(), failed: false });
        services.state.dispatch(AppEvent::Undo(UndoEvent::Message { message }));
    }
    Ok(Json::Null)
}

/// An undo connects first a connection that is not connected (`undo.revert`, `connection.connect`).
async fn connect_first(services: &Services, entry: &UndoEntry) -> Result<(), Thrown> {
    if services.engines.is_connected(&entry.connection) {
        return Ok(());
    }
    let intent = Intent {
        feature: "connection.connect".into(),
        target: Target::Connection { connection: entry.connection.clone() },
        place: None,
        args: None,
    };
    match services.start(intent).await {
        IntentResult::Failed { message, .. } | IntentResult::Refused { message, .. } => Err(Thrown::message(message)),
        _ => Ok(()),
    }
}

/// `undo.read-operation` `{ operation, first? }`: the operation's records, how many, and how they are now. The read of
/// an undo, which reads them all, connects first; the details of a row (`first`) do not.
async fn read_operation(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let operation = operation_of(&args)?;
    let entry = services.state.get().undo.entries.iter().find(|each| each.id == operation).cloned();
    let id = operation.as_str().to_owned();
    let file = on_disk(move |folder| read_operation_file(&folder, &id), services.data_folder.clone()).await?;
    let (Some(entry), OperationFile::Read(content)) = (entry, file) else {
        return Ok(json!({ "kind": "missing" }));
    };
    let first = fields(&args).get("first");
    if first.is_none() {
        connect_first(&services, &entry).await?;
    }
    let all: &[Json] =
        content.get("docs").or_else(|| content.get("keys")).and_then(Json::as_array).map_or(&[], Vec::as_slice);
    let shown: Vec<Json> = match first.and_then(Json::as_f64) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(first) => all.iter().take(first.max(0.0) as usize).cloned().collect(),
        None => all.to_vec(),
    };
    let mut records = JsonObject::new();
    let name = if content.get("docs").is_none() { "keys" } else { "docs" };
    records.insert(name.to_owned(), Json::Array(shown));
    let current = read_current(&services.engines, &entry, &records, &cancel).await?;
    Ok(json!({ "kind": "read", "records": records, "total": all.len(), "current": current }))
}

/// `connection.set-keeps-undo` `{ connection, keepsUndo }`.
fn set_keeps_undo(services: &Services, args: &Json) -> Result<(), Thrown> {
    let connection = fields(args)
        .get("connection")
        .and_then(Json::as_str)
        .and_then(|id| find_connection(services, &ConnectionId::from(id)))
        .ok_or_else(|| Thrown::message("The connection no longer exists."))?;
    let keeps_undo = fields(args).get("keepsUndo") == Some(&Json::Bool(true));
    write_connection(services, SavedConnection { keeps_undo, ..connection })
}

/// The actions, by name.
pub fn undo_actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let keeping = Arc::clone(services);
    let reading = Arc::clone(services);
    let writing = Arc::clone(services);
    let adding = Arc::clone(services);
    let pruning = Arc::clone(services);
    let removing = Arc::clone(services);
    let clearing = Arc::clone(services);
    let forgetting = Arc::clone(services);
    let marking = Arc::clone(services);
    let deleting = Arc::clone(services);
    let setting = Arc::clone(services);
    vec![
        (
            "undo.keep",
            action(move |args, cancel, _| {
                let services = Arc::clone(&keeping);
                async move { keep(&services.engines, &args, &cancel).await }
            }),
        ),
        ("undo.read-operation", action(move |args, cancel, _| read_operation(Arc::clone(&reading), args, cancel))),
        ("undo.write-operation", action(move |args, _, _| write_operation(Arc::clone(&writing), args))),
        ("undo.add-operation", at_once(move |args| add_operation(&adding, args).map(|()| Json::Null))),
        (
            "undo.prune",
            action(move |args, _, _| {
                let services = Arc::clone(&pruning);
                async move {
                    let operations = texts_of(fields(&args).get("operations"))
                        .iter()
                        .map(|id| OperationId::from(id.as_str()))
                        .collect();
                    remove_operations(&services, operations).await.map(|()| Json::Null)
                }
            }),
        ),
        (
            "undo.remove",
            action(move |args, _, _| {
                let services = Arc::clone(&removing);
                async move { remove_operations(&services, vec![operation_of(&args)?]).await.map(|()| Json::Null) }
            }),
        ),
        (
            "undo.clear",
            action(move |_, _, _| {
                let services = Arc::clone(&clearing);
                async move {
                    let all = services.state.get().undo.entries.iter().map(|each| each.id.clone()).collect();
                    remove_operations(&services, all).await.map(|()| Json::Null)
                }
            }),
        ),
        ("undo.forget-connection", action(move |args, _, _| forget_connection(Arc::clone(&forgetting), args))),
        ("undo.mark-undone", action(move |args, _, _| mark_undone(Arc::clone(&marking), args))),
        (
            "undo.delete-files",
            action(move |args, _, _| {
                let services = Arc::clone(&deleting);
                async move {
                    let names = texts_of(fields(&args).get("files"));
                    let found = services.undo.found();
                    on_disk(move |folder| delete_orphan_files(&folder, &names, &found), services.data_folder.clone())
                        .await
                        .map(|_| Json::Null)
                }
            }),
        ),
        ("connection.set-keeps-undo", at_once(move |args| set_keeps_undo(&setting, args).map(|()| Json::Null))),
    ]
}
