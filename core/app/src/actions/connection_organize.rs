//! The actions of the connection area that organize and share the saved connections: copy, duplicate, folders,
//! colors, links, the host keys, and the files of connections that import reads and export writes. The secrets read
//! here stay in the core: what goes back to the runner is a count, a name or a choice (R14.3). Ported from
//! `src/main/actions/connection-organize.ts`.

use super::{action, at_once, fields, text};
use crate::connections::{
    dispatch, find_connection, full_connection_string, option_secrets, saved_connections, view_of, write_connection,
    write_connections, write_given_secrets,
};
use crate::files::StorageCrypto;
use crate::formatting::copy_connection_formatting;
use crate::known_hosts::remember_host_key;
use crate::services::Services;
use crate::shell::{Choosing, FileDialog, Filter};
use datardo_features::connection::read_file::{IMPORT_FILTERS, LARGEST_FILE, connections_from_text};
use datardo_features::connection::text::{file_text, transfer_text};
use datardo_features::connection::types::{FileConnections, OptionSecrets};
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::color::color_of_text;
use datardo_shared::connection::SavedConnection;
use datardo_shared::engine_request::EngineName;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::connections::ConnectionsEvent;
use serde_json::json;
use std::sync::Arc;

fn id_field(args: &Json, name: &str) -> Result<ConnectionId, Thrown> {
    match text(args, name) {
        Some(id) if !id.is_empty() => Ok(ConnectionId::from(id)),
        _ => Err(Thrown::message(format!("The action needs the id of a connection in {name}."))),
    }
}

fn need_connection(services: &Services, id: &ConnectionId) -> Result<SavedConnection, Thrown> {
    find_connection(services, id).ok_or_else(|| Thrown::message(format!("No connection is saved with the id {id}.")))
}

/// `connection.copy-string` `{ connection }`: its connection string, secrets included, on the clipboard.
fn copy_string(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let id = id_field(args, "connection")?;
    let connection = need_connection(services, &id)?;
    let Some(full) = full_connection_string(services, &id) else {
        return Err(Thrown::message(format!(
            "The connection string of {} is not in the secret storage.",
            connection.name
        )));
    };
    services.shell.write_clipboard(full.expose()).map_err(Thrown::message)?;
    Ok(json!({ "copied": true, "name": connection.name }))
}

/// `connection.duplicate` `{ connection, copy, name, folder? }`: a copy with its secrets and the formatting rules of
/// the connection and of its databases, under the new id and name, in the folder given.
fn duplicate(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let original = need_connection(services, &id_field(args, "connection")?)?;
    let copy = id_field(args, "copy")?;
    if find_connection(services, &copy).is_some() {
        return Err(Thrown::message(format!("A connection is already saved with the id {copy}.")));
    }
    if let Some(full) = full_connection_string(services, &original.id) {
        write_given_secrets(services, &copy, full.expose().to_owned(), &option_secrets(services, &original.id))?;
    }
    let name = text(args, "name").map_or_else(|| original.name.clone(), str::to_owned);
    // `folder` given, `null` for none, is the folder pasted on (`connection.paste`); missing, the original's.
    let folder = match fields(args).get("folder") {
        Some(folder) => folder.as_str().map(str::trim).filter(|folder| !folder.is_empty()).map(str::to_owned),
        None => original.folder.clone(),
    };
    let from = original.id.clone();
    write_connection(services, SavedConnection { id: copy.clone(), name, folder, ..original })?;
    copy_connection_formatting(services, from.as_str(), copy.as_str());
    Ok(Json::Null)
}

/// `connection.set-color` `{ connection, color }`: a preset or `#rrggbb`; `null` takes the color away.
fn set_color(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let mut connection = need_connection(services, &id_field(args, "connection")?)?;
    connection.color = text(args, "color").and_then(color_of_text);
    write_connection(services, connection)?;
    Ok(Json::Null)
}

/// `connection.set-folder` `{ connection, folder }`: `null` or an empty name takes it out of its folder.
fn set_folder(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let mut connection = need_connection(services, &id_field(args, "connection")?)?;
    let folder = text(args, "folder").map(str::trim).unwrap_or_default();
    connection.folder = (!folder.is_empty()).then(|| folder.to_owned());
    write_connection(services, connection)?;
    Ok(Json::Null)
}

/// `connection.rename-folder` `{ folder, name }`: every connection of the folder moves; `null` takes them out of it.
fn rename_folder(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let folder = text(args, "folder");
    let name = text(args, "name").map(str::trim).unwrap_or_default();
    let before = saved_connections(services);
    let in_folder = |each: &SavedConnection| each.folder.as_deref() == folder;
    let moved: Vec<SavedConnection> = before
        .iter()
        .map(|each| {
            if !in_folder(each) {
                return each.clone();
            }
            SavedConnection { folder: (!name.is_empty()).then(|| name.to_owned()), ..each.clone() }
        })
        .collect();
    write_connections(services, moved.clone())?;
    for (each, was) in moved.iter().zip(before.iter()) {
        if in_folder(was) {
            dispatch(services, ConnectionsEvent::Saved { connection: Box::new(view_of(services, each)) });
        }
    }
    Ok(Json::Null)
}

/// `connection.link` `{ connection, to }`: the MongoDB connection publishes its changes to the Redis one (D7).
fn link(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let mut connection = need_connection(services, &id_field(args, "connection")?)?;
    let to = need_connection(services, &id_field(args, "to")?)?;
    if connection.engine != EngineName::Mongodb || to.engine != EngineName::Redis {
        return Err(Thrown::message("A MongoDB connection is linked to a Redis connection."));
    }
    connection.publishes_to = Some(to.id);
    write_connection(services, connection)?;
    Ok(Json::Null)
}

/// `connection.remember-host-key` `{ server, fingerprint }`.
fn remember_key(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let (Some(server), Some(fingerprint)) = (text(args, "server"), text(args, "fingerprint")) else {
        return Err(Thrown::message("The action needs a server and the fingerprint of its key."));
    };
    remember_host_key(services, server, fingerprint);
    Ok(Json::Null)
}

/// `connection.import-one` `{ saved, connectionString, secrets }`: a connection of a file, new or replacing one.
async fn import_one(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let given = fields(&args);
    let saved: Option<SavedConnection> =
        given.get("saved").and_then(|saved| serde_json::from_value(saved.clone()).ok());
    let (Some(saved), Some(connection_string)) = (saved, given.get("connectionString").and_then(Json::as_str)) else {
        return Err(Thrown::message("The action needs the connection to save."));
    };
    let secrets: OptionSecrets =
        given.get("secrets").and_then(|secrets| serde_json::from_value(secrets.clone()).ok()).unwrap_or_default();
    if find_connection(&services, &saved.id).is_some() {
        services.engines.disconnect(&saved.id).await;
    }
    write_given_secrets(&services, &saved.id, connection_string.to_owned(), &secrets)?;
    write_connection(&services, saved)?;
    Ok(Json::Null)
}

/// Where import reads from: `{ source: 'file' | 'clipboard' }`; the text and its name, or null when cancelled.
async fn import_source(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    if text(&args, "source") == Some("clipboard") {
        let read = services.shell.read_clipboard().unwrap_or_default();
        if read.encode_utf16().count() > LARGEST_FILE {
            return Err(Thrown::message(file_text::TOO_LARGE));
        }
        return Ok(json!({ "text": read, "name": transfer_text::THE_CLIPBOARD }));
    }
    let mut dialog = FileDialog::new(Choosing::OpenFile, transfer_text::IMPORT_TITLE);
    dialog.button = Some(transfer_text::IMPORT_BUTTON.to_owned());
    dialog.filters = IMPORT_FILTERS
        .iter()
        .map(|each| Filter {
            name: each.name.to_owned(),
            extensions: each.extensions.iter().map(|e| (*e).to_owned()).collect(),
        })
        .collect();
    let Some(path) = services.shell.choose(dialog).await else { return Ok(Json::Null) };
    let size = std::fs::metadata(&path).map_err(|error| crate::files::io_thrown(&error))?.len();
    if usize::try_from(size).unwrap_or(usize::MAX) > LARGEST_FILE {
        return Err(Thrown::message(file_text::TOO_LARGE));
    }
    let read = std::fs::read_to_string(&path).map_err(|error| crate::files::io_thrown(&error))?;
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(json!({ "text": read, "name": name }))
}

fn same_indexes(services: &Services, file: &FileConnections) -> Vec<usize> {
    let saved = saved_connections(services);
    file.connections
        .iter()
        .enumerate()
        .filter(|(_, each)| {
            saved.iter().any(|one| {
                one.name == each.name
                    && full_connection_string(services, &one.id)
                        .is_some_and(|full| full.expose() == each.connection_string)
            })
        })
        .map(|(index, _)| index)
        .collect()
}

/// `{ text, passphrase }`: the connections of the text, which stay in the core with their secrets.
fn import_parse(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let read = connections_from_text(text(args, "text").unwrap_or_default(), text(args, "passphrase"), &StorageCrypto);
    match read {
        Err(problem) if problem.wrong_passphrase == Some(true) => Ok(json!({ "wrongPassphrase": true })),
        Err(problem) => Err(Thrown::message(transfer_text::could_not_import(&problem.problem))),
        Ok(file) => Ok(json!({ "file": to_json(&file), "same": same_indexes(services, &file) })),
    }
}

/// `{ name }`: the system's save dialog, in the home folder with the proposed name; the path, or null.
async fn export_path(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let mut dialog = FileDialog::new(Choosing::SaveFile, transfer_text::EXPORT_TITLE);
    dialog.button = Some(transfer_text::EXPORT_BUTTON.to_owned());
    let name = text(&args, "name").unwrap_or("connections.json");
    dialog.default_path = Some(services.shell.home().map_or_else(|| name.into(), |home| home.join(name)));
    Ok(services
        .shell
        .choose(dialog)
        .await
        .filter(|path| !path.as_os_str().is_empty())
        .map_or(Json::Null, |path| json!({ "path": path.to_string_lossy() })))
}

/// The actions of this part of the area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Services, &Json) -> Result<Json, Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args))
    };
    let importing = Arc::clone(services);
    let sourcing = Arc::clone(services);
    let exporting = Arc::clone(services);
    vec![
        ("connection.copy-string", with(copy_string)),
        ("connection.duplicate", with(duplicate)),
        ("connection.set-color", with(set_color)),
        ("connection.set-folder", with(set_folder)),
        ("connection.rename-folder", with(rename_folder)),
        ("connection.link", with(link)),
        ("connection.remember-host-key", with(remember_key)),
        ("connection.import-one", action(move |args, _, _| import_one(Arc::clone(&importing), args))),
        ("connection.import-source", action(move |args, _, _| import_source(Arc::clone(&sourcing), args))),
        ("connection.import-parse", with(import_parse)),
        ("connection.export-path", action(move |args, _, _| export_path(Arc::clone(&exporting), args))),
    ]
}
