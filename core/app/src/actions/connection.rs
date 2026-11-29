//! The actions of the connection area the runner carries out for app steps and app reads: the saved connections and
//! their secrets (`connection.*`, `secrets.*`), and the clients of the engines (`engine.*`). Secrets are read and
//! written here and in `crate::connections` only, and never go back to the window (R14.3). Ported from
//! `src/main/actions/connection.ts`.

use super::{action, at_once, fields};
use crate::connections::{
    client_settings, delete_secrets, dispatch, draft_settings, find_connection, saved_connections, view_of,
    write_connection, write_connections, write_secrets,
};
use crate::ports::reply_of;
use crate::services::Services;
use crate::shell::{Choosing, FileDialog, Filter};
use crate::tabs::{Opening, Remembered, close_tab, open_tab};
use datardo_engines::{Client, ClientSettings, EngineError};
use datardo_features::connection::connect::{MONGO_SERVER_SELECTION_MS, REDIS_CONNECT_MS, server_refusal};
use datardo_features::connection::form::{CERTIFICATE_FILTERS, CHOOSE_BUTTON};
use datardo_features::connection::read_form::{FormResult, connection_from_form};
use datardo_features::connection::server_info::{ServerInfoDepth, server_info_of, server_info_requests};
use datardo_features::connection::state::ping_request;
use datardo_features::connection::test::TEST_TIME_LIMIT_MS;
use datardo_features::connection::text::{connect_text, overview_text};
use datardo_features::connection::tls_in_uri::tls_from_uri;
use datardo_features::connection::types::{FileFacts, connections_of, form_from_json};
use datardo_runner::Thrown;
use datardo_runner::notify::Notice;
use datardo_runner::ports::{AppAction, CancellationToken, StateHolder};
use datardo_shared::connection::{
    ConnectionDraft, ConnectionForm, ConnectionStateName, SavedConnection, ServerInfo, TriedLink, TryReply,
};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Level, Reply, StartedBy};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::connections::ConnectionsEvent;
use datardo_shared::state::runner::LogKind;
use datardo_shared::state::tabs::{TabSeed, TabShows};
use std::collections::BTreeSet;
use std::sync::Arc;

fn id_of(args: &Json) -> Result<ConnectionId, Thrown> {
    match fields(args).get("connection").and_then(Json::as_str) {
        Some(id) if !id.is_empty() => Ok(ConnectionId::from(id)),
        _ => Err(Thrown::message("The action needs the id of a connection.")),
    }
}

fn need_connection(services: &Services, id: &ConnectionId) -> Result<SavedConnection, Thrown> {
    find_connection(services, id).ok_or_else(|| Thrown::message(format!("No connection is saved with the id {id}.")))
}

fn form_of(args: &Json) -> Result<ConnectionForm, Thrown> {
    fields(args)
        .get("form")
        .and_then(form_from_json)
        .ok_or_else(|| Thrown::message("The action needs the fields of the connection form."))
}

/// The files the form names that are not there: what `connection.read-form` refuses.
fn file_facts(form: &ConnectionForm) -> FileFacts {
    let in_uri = if form.engine == EngineName::Mongodb { tls_from_uri(&form.connection_string).tls } else { None };
    let paths = [
        form.tls.ca_file.clone(),
        form.tls.certificate_key_file.clone(),
        form.ssh.private_key_file.clone(),
        form.queries_folder.clone(),
        in_uri.as_ref().and_then(|tls| tls.ca_file.clone()).unwrap_or_default(),
        in_uri.as_ref().and_then(|tls| tls.certificate_key_file.clone()).unwrap_or_default(),
    ];
    let mut seen = BTreeSet::new();
    let missing = paths
        .iter()
        .map(|path| path.trim().to_owned())
        .filter(|path| !path.is_empty() && seen.insert(path.clone()))
        // Not there, or not readable: the form says the file is missing.
        .filter(|path| std::fs::metadata(path).is_err())
        .collect();
    FileFacts { missing }
}

/// The form read with what is known of its files (`connection.read-form`).
fn read_form(services: &Services, form: &ConnectionForm, id: Option<&ConnectionId>) -> FormResult {
    let saved = id.and_then(|id| find_connection(services, id)).map(|saved| view_of(services, &saved));
    connection_from_form(form, saved.as_ref(), &file_facts(form))
}

/// The form read; fails with the refusal of `connection.read-form`.
fn draft_of(services: &Services, form: &ConnectionForm, id: Option<&ConnectionId>) -> Result<ConnectionDraft, Thrown> {
    read_form(services, form, id).map_err(|refused| Thrown::with_code(refused.message, refused.code))
}

fn saved_from(id: ConnectionId, draft: ConnectionDraft, before: Option<&SavedConnection>) -> SavedConnection {
    SavedConnection {
        id,
        name: draft.name,
        engine: draft.engine,
        hosts: draft.hosts,
        folder: draft.folder,
        color: draft.color,
        database_colors: None,
        collection_colors: None,
        excluded: None,
        exclusions: None,
        read_only: draft.read_only,
        keeps_undo: before.is_none_or(|before| before.keeps_undo),
        tls: draft.tls,
        ssh: draft.ssh,
        queries_folder: draft.queries_folder,
        publishes_to: draft.publishes_to,
        oplog: draft.oplog.or_else(|| before.and_then(|before| before.oplog.clone())),
    }
}

/// `connection.write` `{ connection, isNew, form }`: the connection and its secrets, from the form.
fn write(services: &Services, args: &Json) -> Result<(), Thrown> {
    let id = id_of(args)?;
    let before = find_connection(services, &id);
    if fields(args).get("isNew") == Some(&Json::Bool(true)) && before.is_some() {
        return Err(Thrown::message(format!("A connection is already saved with the id {id}.")));
    }
    let draft = draft_of(services, &form_of(args)?, before.as_ref().map(|_| &id))?;
    write_secrets(services, &id, &draft)?;
    write_connection(services, saved_from(id, draft, before.as_ref()))
}

/// `secrets.write` `{ connection, form }`: the secrets the form says, the empty fields keeping the saved ones.
fn write_the_secrets(services: &Services, args: &Json) -> Result<(), Thrown> {
    let id = id_of(args)?;
    need_connection(services, &id)?;
    write_secrets(services, &id, &draft_of(services, &form_of(args)?, Some(&id))?)?;
    let view = view_of(services, &need_connection(services, &id)?);
    dispatch(services, ConnectionsEvent::Saved { connection: Box::new(view) });
    Ok(())
}

/// `connection.delete` `{ connection }`: the connection leaves the saved ones, and its form closes with its other tabs.
async fn remove(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let id = id_of(&args)?;
    services.engines.disconnect(&id).await;
    write_connections(&services, saved_connections(&services).into_iter().filter(|each| each.id != id).collect())?;
    let tabs = services.state.get().tabs.tabs.clone();
    for tab in tabs.iter().filter(|tab| matches!(&tab.shows, TabShows::App { edits: Some(edits), .. } if *edits == id))
    {
        close_tab(&services, tab, Remembered::Forget);
    }
    dispatch(&services, ConnectionsEvent::Removed { connection: id });
    Ok(Json::Null)
}

/// `connection.overview` `{ connection }`: opens the Overview tab of the connection, or makes it active.
fn open_overview(services: &Services, args: &Json) -> Result<(), Thrown> {
    let id = id_of(args)?;
    need_connection(services, &id)?;
    let shows = TabShows::Page {
        connection: id,
        title: overview_text::TITLE.to_owned(),
        page: "overview".to_owned(),
        database: None,
        of: None,
    };
    open_tab(services, TabSeed { shows, section: None, memory: None, draft: None }, Opening::shown());
    Ok(())
}

/// `connection.choose-file` `{ title, kind }`: the system's file dialog of **Browse…**; the path, or null.
async fn choose_file(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let fields = fields(&args);
    let kind = fields.get("kind").and_then(Json::as_str);
    let choosing = if kind == Some("folder") { Choosing::Folder } else { Choosing::OpenFile };
    let mut dialog = FileDialog::new(choosing, fields.get("title").and_then(Json::as_str).unwrap_or_default());
    dialog.button = Some(CHOOSE_BUTTON.to_owned());
    if kind == Some("certificate") {
        dialog.filters = CERTIFICATE_FILTERS
            .iter()
            .map(|filter| Filter {
                name: filter.name.to_owned(),
                extensions: filter.extensions.iter().map(|each| (*each).to_owned()).collect(),
            })
            .collect();
    }
    let chosen = services.shell.choose(dialog).await;
    Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())))
}

/// `connection.set-read-only` `{ connection, readOnly }`.
fn set_read_only(services: &Services, args: &Json) -> Result<(), Thrown> {
    let mut connection = need_connection(services, &id_of(args)?)?;
    connection.read_only = fields(args).get("readOnly") == Some(&Json::Bool(true));
    write_connection(services, connection)
}

/// `connection.unlink` `{ connection }`: the MongoDB connection no longer publishes; what it publishes is kept.
fn unlink(services: &Services, args: &Json) -> Result<(), Thrown> {
    let mut connection = need_connection(services, &id_of(args)?)?;
    connection.publishes_to = None;
    write_connection(services, connection)
}

/// `connection.forget-state` `{ connection }`: deletes `state/<id>.json` (data.md).
fn forget_state(services: &Services, args: &Json) -> Result<(), Thrown> {
    let id = id_of(args)?;
    let named =
        !id.as_str().is_empty() && id.as_str().chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !named {
        return Err(Thrown::message(format!("The id {id} cannot name a file.")));
    }
    let path = services.data_folder.join("state").join(format!("{id}.json"));
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(crate::files::io_thrown(&error)),
        _ => Ok(()),
    }
}

/// What reads the server's info: a connection's client, or a client of its own.
enum Reader<'a> {
    Connection(&'a Services, &'a ConnectionId),
    Own(&'a Client),
}

async fn read_server_info(
    reader: &Reader<'_>,
    engine: EngineName,
    hosts: &str,
    cancel: &CancellationToken,
) -> Result<(ServerInfo, Vec<Json>), EngineError> {
    let mut replies: Vec<Reply> = Vec::new();
    let mut written: Vec<Json> = Vec::new();
    for request in server_info_requests(engine, ServerInfoDepth::Connect) {
        let reply = match reader {
            Reader::Connection(services, id) => {
                let request = datardo_shared::engine_request::ConnectionRequest { connection: (*id).clone(), request };
                services.engines.send(&request, cancel).await?
            }
            Reader::Own(client) => client.send(&request, cancel).await?,
        };
        let reply = reply_of(reply);
        written.push(reply.to_json());
        replies.push(reply.into_reply());
    }
    Ok((server_info_of(&replies, &serde_json::json!({ "hosts": hosts })), written))
}

fn connect_timeout(connection: &SavedConnection) -> u64 {
    if connection.engine == EngineName::Mongodb { MONGO_SERVER_SELECTION_MS } else { REDIS_CONNECT_MS }
}

/// A connect that failed is not kept (connection.connect): the state is **failed** with its reason, the Log writes
/// the refusal code when there is one, and a notification says **Could not connect to <name>: <reason>**.
fn failed(services: &Services, connection: &SavedConnection, reason: &str, code: Option<&str>) {
    dispatch(
        services,
        ConnectionsEvent::State {
            connection: connection.id.clone(),
            state: ConnectionStateName::Failed,
            reason: Some(reason.to_owned()),
            server: None,
        },
    );
    if let Some(code) = code.filter(|code| code.starts_with("connection.connect/")) {
        services.log("connection.connect", LogKind::Refusal, format!("refused: {code} {reason}"));
    }
    let mut notice =
        Notice::new("connection.connect", Level::Error, connect_text::could_not_connect(&connection.name, reason));
    notice.connection = Some(connection.id.to_string());
    services.notify(notice);
}

/// Why opening failed, and its refusal code when it has one.
struct Refused {
    reason: String,
    code: Option<String>,
}

impl From<EngineError> for Refused {
    fn from(error: EngineError) -> Self {
        let code = error.to_json().get("code").and_then(Json::as_str).map(str::to_owned);
        Self { reason: error.message, code }
    }
}

/// Opens the client and reads what the server is; closes it again when either fails.
async fn open_and_read(
    services: &Services,
    connection: &SavedConnection,
    settings: &ClientSettings,
    cancel: &CancellationToken,
) -> Result<ServerInfo, Refused> {
    let id = &connection.id;
    let opened = async {
        services.engines.connect(id, settings, cancel).await?;
        let (info, _) =
            read_server_info(&Reader::Connection(services, id), connection.engine, &connection.hosts, cancel).await?;
        Ok::<ServerInfo, EngineError>(info)
    }
    .await;
    let read = opened.map_err(Refused::from).and_then(|info| match server_refusal(&info) {
        Some(refusal) => Err(Refused { reason: refusal.message, code: Some(refusal.code.to_owned()) }),
        None => Ok(info),
    });
    if read.is_err() {
        services.engines.disconnect(id).await;
    }
    read
}

fn started_by_of(args: &Json) -> StartedBy {
    match fields(args).get("startedBy").and_then(Json::as_str) {
        Some("task") => StartedBy::Task,
        Some("mcp") => StartedBy::Mcp,
        _ => StartedBy::User,
    }
}

/// `engine.connect` `{ connection }`: opens its client, learns what the server is, refuses what Datardo cannot serve.
async fn connect(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let id = id_of(&args)?;
    let connection = need_connection(&services, &id)?;
    let Some(settings) = client_settings(&services, &connection, connect_timeout(&connection), started_by_of(&args))
    else {
        if connections_of(&services.state.get()).keychain {
            failed(
                &services,
                &connection,
                connect_text::NO_CONNECTION_STRING,
                Some("connection.connect/no-connection-string"),
            );
        } else {
            failed(
                &services,
                &connection,
                &connect_text::no_secrets(&connection.name),
                Some("connection.connect/no-secrets"),
            );
        }
        return Ok(Json::Null);
    };
    let state = |state: ConnectionStateName, server: Option<ServerInfo>| ConnectionsEvent::State {
        connection: id.clone(),
        state,
        reason: None,
        server: server.map(Box::new),
    };
    dispatch(&services, state(ConnectionStateName::Connecting, None));
    match open_and_read(&services, &connection, &settings, &cancel).await {
        Ok(info) => dispatch(&services, state(ConnectionStateName::Connected, Some(info))),
        Err(_) if cancel.is_cancelled() => {
            dispatch(&services, state(ConnectionStateName::NotConnected, None));
            return Err(Thrown::cancelled());
        }
        Err(refused) => failed(&services, &connection, &refused.reason, refused.code.as_deref()),
    }
    Ok(Json::Null)
}

/// `engine.disconnect` `{ connection }`.
async fn disconnect(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let id = id_of(&args)?;
    services.engines.disconnect(&id).await;
    dispatch(
        &services,
        ConnectionsEvent::State {
            connection: id,
            state: ConnectionStateName::NotConnected,
            reason: None,
            server: None,
        },
    );
    Ok(Json::Null)
}

/// The linked Redis connection of a MongoDB form answers a ping, or why not.
async fn try_linked(
    services: &Arc<Services>,
    draft: &ConnectionDraft,
    cancel: &CancellationToken,
) -> Option<TriedLink> {
    let linked = find_connection(services, draft.publishes_to.as_ref()?)?;
    let Some(settings) = client_settings(services, &linked, TEST_TIME_LIMIT_MS, StartedBy::User) else {
        return Some(TriedLink { host: linked.hosts, reason: Some(connect_text::NO_CONNECTION_STRING.to_owned()) });
    };
    let pinged = match services.engines.open(&settings, cancel).await {
        Ok(client) => {
            let answered = client.send(&ping_request(EngineName::Redis), cancel).await;
            client.close().await;
            answered.map(|_| ())
        }
        Err(error) => Err(error),
    };
    Some(TriedLink { host: linked.hosts, reason: pinged.err().map(|error| error.message) })
}

/// `engine.try` `{ form, connection }`: opens a client from the form, reads what the server is, closes it.
async fn try_form(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let form = form_of(&args)?;
    let id = fields(&args).get("connection").and_then(Json::as_str).filter(|id| !id.is_empty()).map(ConnectionId::from);
    let draft = match read_form(&services, &form, id.as_ref()) {
        Err(refused) => {
            return Ok(to_json(&TryReply::Refused {
                code: refused.code,
                message: refused.message,
                field: refused.field,
            }));
        }
        Ok(draft) => draft,
    };
    let settings = draft_settings(&services, id.as_ref(), &draft, TEST_TIME_LIMIT_MS);
    let read = match services.engines.open(&settings, &cancel).await {
        Ok(client) => {
            let read = read_server_info(&Reader::Own(&client), draft.engine, &draft.hosts, &cancel).await;
            client.close().await;
            read
        }
        Err(error) => Err(error),
    };
    let reply = match read {
        Err(error) => TryReply::Failed { reason: error.message },
        Ok((_, replies)) => {
            let linked =
                if draft.engine == EngineName::Mongodb { try_linked(&services, &draft, &cancel).await } else { None };
            TryReply::Answered {
                engine: draft.engine,
                host: draft.hosts.clone(),
                through: draft.ssh.as_ref().map(|ssh| format!("{}@{}", ssh.username, ssh.host)),
                replies,
                linked,
            }
        }
    };
    Ok(to_json(&reply))
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Services, &Json) -> Result<(), Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args).map(|()| Json::Null))
    };
    let deleting = Arc::clone(services);
    let choosing = Arc::clone(services);
    let connecting = Arc::clone(services);
    let disconnecting = Arc::clone(services);
    let trying = Arc::clone(services);
    vec![
        ("connection.write", with(write)),
        ("connection.delete", action(move |args, _, _| remove(Arc::clone(&deleting), args))),
        ("connection.overview", with(open_overview)),
        ("connection.choose-file", action(move |args, _, _| choose_file(Arc::clone(&choosing), args))),
        ("connection.set-read-only", with(set_read_only)),
        ("connection.unlink", with(unlink)),
        ("connection.forget-state", with(forget_state)),
        ("secrets.write", with(write_the_secrets)),
        (
            "secrets.delete",
            with(|services, args| {
                delete_secrets(services, &id_of(args)?);
                Ok(())
            }),
        ),
        ("engine.connect", action(move |args, cancel, _| connect(Arc::clone(&connecting), args, cancel))),
        ("engine.disconnect", action(move |args, _, _| disconnect(Arc::clone(&disconnecting), args))),
        ("engine.try", action(move |args, cancel, _| try_form(Arc::clone(&trying), args, cancel))),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    mod connection_save {
        use super::*;

        fn saved_of(connection_string: &str, before: Option<&SavedConnection>) -> SavedConnection {
            let form = form_from_json(&json!({ "engine": "mongodb", "connectionString": connection_string })).unwrap();
            let draft = connection_from_form(&form, None, &FileFacts::default()).unwrap();
            saved_from(ConnectionId::from("c-1"), draft, before)
        }

        #[test]
        fn keeps_no_character_of_a_password_in_the_saved_connections_whatever_it_holds() {
            let saved = saved_of("mongodb://u:pa/ss@h:27017", None);
            assert_eq!((saved.name.as_str(), saved.hosts.as_str()), ("h:27017", "h:27017"));
            assert!(!to_json(&saved).to_string().contains("pa/ss"));
        }

        #[test]
        fn writes_anew_the_hosts_of_a_connection_saved_before_with_part_of_its_password_in_them() {
            let mut before = saved_of("mongodb://u@h:27017", None);
            before.hosts = "u:pa".to_owned();
            let saved = saved_of("mongodb://u:pa/ss@h:27017", Some(&before));
            assert_eq!(saved.hosts, "h:27017");
        }
    }

    mod the_ids {
        use super::*;

        #[test]
        fn are_needed_and_never_empty() {
            assert_eq!(id_of(&json!({ "connection": "c-1" })).unwrap(), ConnectionId::from("c-1"));
            assert_eq!(
                id_of(&json!({ "connection": "" })).unwrap_err().text(),
                "The action needs the id of a connection."
            );
        }
    }
}
