//! The actions of the playground area the runner carries out for app steps and app reads (playground.md): opening a
//! playground's tab, its connection and database, its text as the editor types it, the remembered target of its file,
//! the file dialogs, the statements of a script, and the start and the stop of a run, which the host carries out in a
//! process of its own. Ported from `src/main/actions/playground.ts` and `src/main/playgrounds.ts`; the save of a
//! playground tab before it closes (`savePlaygroundTab`) comes with `tab.save`.

use super::{action, at_once, fields};
use crate::playground_host::RunArgs;
use crate::services::Services;
use crate::tabs::{Opening, open_tab};
use datardo_features::playground::target::databases_request;
use datardo_features::playground::text::{open as open_text, open_file as open_file_text};
use datardo_features::playground::types::has_unsaved_changes;
use datardo_features::tab::title::new_playground_title;
use datardo_playground::PlaygroundProcess;
use datardo_runner::Thrown;
use datardo_runner::notify::Notice;
use datardo_runner::ports::{AppAction, CancellationToken, StateHolder};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::{ConnectionRequest, EngineName};
use datardo_shared::feature::Level;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::Json;
use datardo_shared::state::connections::connection_state;
use datardo_shared::state::playgrounds::{PlaygroundState, PlaygroundsEvent, ResultLayout, TextRange};
use datardo_shared::state::tabs::{Draft, Tab, TabSeed, TabShows, TabsEvent};
use datardo_shared::state::{AppEvent, AppState};
use datardo_storage::connection_state::{StoredPlaygroundTarget, playground_target_in, with_playground_target};
use serde_json::json;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

/// The database a playground opened on a connection starts on.
const CONNECTION_DATABASE: &str = "test";

fn text_field<'a>(args: &'a Json, name: &str) -> Result<&'a str, Thrown> {
    fields(args).get(name).and_then(Json::as_str).ok_or_else(|| Thrown::message(format!("The action needs {name}.")))
}

/// The playground tab the arguments name, with its connection, title and file.
pub(crate) fn playground_tab(
    services: &Services,
    id: &str,
) -> Result<(Tab, ConnectionId, String, Option<String>), Thrown> {
    let state = services.state.get();
    let tab = state.tabs.tabs.iter().find(|each| each.id.as_str() == id);
    match tab.map(|tab| (tab, &tab.shows)) {
        Some((tab, TabShows::Playground { connection, title, file })) => {
            Ok((tab.clone(), connection.clone(), title.clone(), file.clone()))
        }
        _ => Err(Thrown::message("That playground is not open.")),
    }
}

fn dispatch(services: &Services, event: PlaygroundsEvent) {
    services.state.dispatch(AppEvent::Playgrounds(event));
}

/// The unsaved changes of a tab and its draft (D33), as its playground's text now says.
fn follow_unsaved(services: &Services, tab: &TabId) {
    let Some(playground) = services.state.get().playgrounds.get(tab.as_str()).cloned() else { return };
    let unsaved = has_unsaved_changes(&playground);
    let draft = unsaved.then(|| Draft { text: playground.text.clone(), original: None });
    services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
        tab: tab.clone(),
        section: None,
        memory: None,
        unsaved: Some(unsaved),
        draft: Some(draft),
    }));
}

/// The layout the results are shown in: the one last chosen in any playground, else the table.
fn current_layout(state: &AppState) -> ResultLayout {
    state.playgrounds.values().next().map_or(ResultLayout::Table, |playground| playground.layout)
}

/// The length of a text as JavaScript counts it.
fn js_length(text: &str) -> u64 {
    u64::try_from(text.encode_utf16().count()).unwrap_or(u64::MAX)
}

/// `playground.open` `{ connection, database, title, text, caret, file? }`: the tab, with its playground.
fn open(services: &Services, args: &Json) -> Result<(), Thrown> {
    let script = text_field(args, "text")?.to_owned();
    let file = fields(args).get("file").and_then(Json::as_str).map(str::to_owned);
    let shows = TabShows::Playground {
        connection: ConnectionId::from(text_field(args, "connection")?),
        title: text_field(args, "title")?.to_owned(),
        file,
    };
    let state = services.state.get();
    let tab = TabId::from(format!("tab-{}", state.tabs.next_id));
    let caret = if fields(args).get("caret").and_then(Json::as_str) == Some("end") { js_length(&script) } else { 0 };
    dispatch(
        services,
        PlaygroundsEvent::Opened {
            playground: Box::new(PlaygroundState {
                tab,
                default_database: text_field(args, "database")?.to_owned(),
                text: script.clone(),
                saved_text: script,
                selection: Some(TextRange { from: caret, to: caret }),
                run: None,
                result: None,
                failed_line: None,
                layout: current_layout(&state),
                closed: None,
            }),
        },
    );
    open_tab(services, TabSeed { shows, section: None, memory: None, draft: None }, Opening::shown());
    Ok(())
}

/// `playground.set-target` `{ tab, connection, database }`: the tab moves to the group of its new connection.
fn set_target(services: &Services, args: &Json) -> Result<(), Thrown> {
    let (tab, before, title, file) = playground_tab(services, text_field(args, "tab")?)?;
    let connection = ConnectionId::from(text_field(args, "connection")?);
    dispatch(
        services,
        PlaygroundsEvent::TargetSet { tab: tab.id.clone(), database: text_field(args, "database")?.to_owned() },
    );
    if connection != before {
        let state = services.state.get();
        let siblings: Vec<&TabShows> = state
            .tabs
            .tabs
            .iter()
            .map(|each| &each.shows)
            .filter(|shows| matches!(shows, TabShows::Playground { connection: of, .. } if *of == connection))
            .collect();
        let taken =
            siblings.iter().any(|shows| matches!(shows, TabShows::Playground { title: other, .. } if *other == title));
        let title = if file.is_none() && taken {
            new_playground_title(&siblings.iter().map(|shows| (*shows).clone()).collect::<Vec<_>>())
        } else {
            title
        };
        services.state.dispatch(AppEvent::Tabs(TabsEvent::ShowsChanged {
            tab: tab.id,
            shows: TabShows::Playground { connection, title, file },
        }));
    }
    Ok(())
}

/// The file's name, from its path: `report.mongodb.js`.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

/// The MongoDB connections saved.
fn mongo_connections(services: &Services) -> Vec<ConnectionId> {
    services
        .state
        .get()
        .connections
        .saved
        .iter()
        .filter(|each| each.saved.engine == EngineName::Mongodb)
        .map(|each| each.saved.id.clone())
        .collect()
}

/// The connection and the database remembered for a playground file, among the saved connections.
fn remembered_target(services: &Arc<Services>, path: &str) -> Option<(ConnectionId, String)> {
    mongo_connections(services).into_iter().find_map(|connection| {
        let store = services.connection_states.of(services, &connection).ok()?;
        store.read(|state| playground_target_in(state, path)).map(|kept| (connection, kept.database))
    })
}

/// Remembers the connection and the database of a playground file, and forgets them on every other connection.
fn remember_target(services: &Arc<Services>, path: &str, target: &ConnectionId, database: &str) -> Result<(), Thrown> {
    for connection in mongo_connections(services) {
        let store = services.connection_states.of(services, &connection)?;
        let kept = (connection == *target).then(|| StoredPlaygroundTarget { database: database.to_owned() });
        if kept.is_some() || store.read(|state| playground_target_in(state, path)).is_some() {
            store.change(|state| with_playground_target(state, path, kept.as_ref()));
        }
    }
    Ok(())
}

/// `playground.remember` `{ tab, path, connection, database, text }`: after the file is written.
fn remember(services: &Arc<Services>, args: &Json) -> Result<(), Thrown> {
    let (tab, ..) = playground_tab(services, text_field(args, "tab")?)?;
    let path = text_field(args, "path")?;
    let connection = ConnectionId::from(text_field(args, "connection")?);
    dispatch(services, PlaygroundsEvent::Saved { tab: tab.id.clone(), text: text_field(args, "text")?.to_owned() });
    services.state.dispatch(AppEvent::Tabs(TabsEvent::ShowsChanged {
        tab: tab.id.clone(),
        shows: TabShows::Playground {
            connection: connection.clone(),
            title: file_name(path),
            file: Some(path.to_owned()),
        },
    }));
    follow_unsaved(services, &tab.id);
    remember_target(services, path, &connection, text_field(args, "database")?)
}

fn selection_of(value: Option<&Json>) -> Option<TextRange> {
    let fields = value?.as_object()?;
    let from = fields.get("from")?.as_f64()?;
    let to = fields.get("to")?.as_f64()?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(TextRange { from: from.max(0.0) as u64, to: to.max(0.0) as u64 })
}

/// `playground.edit` `{ tab, text, selection? }`: the text as the editor has it, with its dot and its draft.
fn edit(services: &Services, args: &Json) -> Result<(), Thrown> {
    let tab = TabId::from(text_field(args, "tab")?);
    dispatch(
        services,
        PlaygroundsEvent::Edited {
            tab: tab.clone(),
            text: text_field(args, "text")?.to_owned(),
            selection: selection_of(fields(args).get("selection")),
        },
    );
    follow_unsaved(services, &tab);
    Ok(())
}

/// `playground.layout` `{ tab, layout }`: the results as a table or as JSON, for every playground from now on.
fn layout(services: &Services, args: &Json) -> Result<(), Thrown> {
    let layout = if fields(args).get("layout").and_then(Json::as_str) == Some("json") {
        ResultLayout::Json
    } else {
        ResultLayout::Table
    };
    dispatch(services, PlaygroundsEvent::LayoutChosen { tab: TabId::from(text_field(args, "tab")?), layout });
    Ok(())
}

/// Connects a connection when it is not: null once connected, or why it could not be.
async fn connected(services: &Arc<Services>, id: &str, cancel: CancellationToken) -> Json {
    let connection = ConnectionId::from(id);
    if connection_state(&services.state.get().connections, &connection) != ConnectionStateName::Connected
        && let Some(connect) = services.runner().and_then(|runner| runner.ports().app_actions.get("engine.connect"))
    {
        let _ = connect(json!({ "connection": id }), cancel, None).await;
    }
    let state = services.state.get();
    match state.connections.live.get(connection.as_str()) {
        Some(live) if live.state == ConnectionStateName::Connected => Json::Null,
        Some(live) => Json::from(live.reason.clone().unwrap_or_else(|| "not connected".to_owned())),
        None => Json::from("not connected"),
    }
}

/// `playground.list-databases` `{ connection }`: the reply of `listDatabases`, or `{ error }`.
async fn list_databases(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let connection = text_field(&args, "connection")?.to_owned();
    let error = connected(&services, &connection, cancel.clone()).await;
    if !error.is_null() {
        return Ok(json!({ "error": error }));
    }
    let request = ConnectionRequest { connection: ConnectionId::from(connection), request: databases_request() };
    Ok(match services.engines.send(&request, &cancel).await {
        Ok(reply) => crate::ports::reply_of(reply).to_json(),
        Err(error) => json!({ "error": error.message }),
    })
}

/// `playground.choose-file` `{ mode, title, name?, filters }`: the system's open or save dialog; the path, or null.
async fn choose_file(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let given = fields(&args);
    let save = given.get("mode").and_then(Json::as_str) == Some("save");
    let mut dialog = crate::shell::FileDialog::new(
        if save { crate::shell::Choosing::SaveFile } else { crate::shell::Choosing::OpenFile },
        given.get("title").and_then(Json::as_str).unwrap_or_default(),
    );
    dialog.filters = given
        .get("filters")
        .and_then(Json::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|each| {
                    let name = each.get("name")?.as_str()?.to_owned();
                    let extensions = each
                        .get("extensions")
                        .and_then(Json::as_array)
                        .map(|all| all.iter().filter_map(Json::as_str).map(str::to_owned).collect())
                        .unwrap_or_default();
                    Some(crate::shell::Filter { name, extensions })
                })
                .collect()
        })
        .unwrap_or_default();
    if save {
        dialog.default_path = given.get("name").and_then(Json::as_str).map(Into::into);
    }
    let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
    Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())))
}

/// Whether a file can be written (`playground.save:writable`): null, or the system's reason. A file that exists is
/// opened to append, which changes nothing; one that does not is made, then removed, so that the folder is tried.
fn writable_problem(path: &str) -> Json {
    let exists = std::path::Path::new(path).exists();
    let opened = std::fs::OpenOptions::new().append(true).create_new(!exists).open(path);
    match opened {
        Ok(_) => {
            if !exists {
                let _ = std::fs::remove_file(path);
            }
            Json::Null
        }
        Err(error) => Json::from(error.to_string()),
    }
}

/// Reads a file as a playground's text: refused over `largest` bytes, or when it is not UTF-8.
fn read_playground_file(path: &str, largest: f64) -> Json {
    let found = match std::fs::metadata(path) {
        Ok(found) => found,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return json!({ "kind": "missing" }),
        Err(error) => return json!({ "kind": "failed", "error": error.to_string() }),
    };
    #[allow(clippy::cast_precision_loss)]
    if found.len() as f64 > largest {
        return json!({ "kind": "too-large" });
    }
    match std::fs::read(path) {
        Err(error) => json!({ "kind": "failed", "error": error.to_string() }),
        Ok(bytes) => {
            // A byte order mark is left out, as `TextDecoder` does.
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
            match std::str::from_utf8(bytes) {
                Ok(text) => json!({ "kind": "text", "text": text }),
                Err(_) => json!({ "kind": "not-text" }),
            }
        }
    }
}

fn run_args(args: &Json) -> Result<RunArgs, Thrown> {
    let first_line = fields(args).get("firstLine").and_then(Json::as_f64).unwrap_or(1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(RunArgs {
        tab: TabId::from(text_field(args, "tab")?),
        title: text_field(args, "title")?.to_owned(),
        connection: ConnectionId::from(text_field(args, "connection")?),
        database: text_field(args, "database")?.to_owned(),
        first_line: first_line.max(1.0) as u64,
        text: text_field(args, "text")?.to_owned(),
        writes: fields(args).get("writes") == Some(&Json::Bool(true)),
    })
}

/// The tabs whose playground is being loaded.
#[derive(Default)]
pub struct Loading(Mutex<HashSet<TabId>>);

/// The example script of a new playground opened on a connection, as the card writes it.
fn example_script() -> String {
    [open_text::FIRST_COMMENT, open_text::SECOND_COMMENT, "", "db.getMongo().getDBNames();"].join("\n")
}

/// Loads the playground of a tab that has none: restored at start, or reopened.
fn load(services: &Arc<Services>, tab: &Tab, file: Option<&String>) {
    let mut saved = None;
    let mut database = CONNECTION_DATABASE.to_owned();
    if let Some(file) = file {
        let found = read_playground_file(file, f64::MAX);
        let Some(text) = found.get("text").and_then(Json::as_str) else {
            services.state.dispatch(AppEvent::Tabs(TabsEvent::Closed {
                tab: tab.id.clone(),
                key: None,
                at: services.now(),
            }));
            services.notify(Notice::new("playground.open-file", Level::Warning, open_file_text::no_file(file)));
            return;
        };
        saved = Some(text.to_owned());
        if let Some((_, remembered)) = remembered_target(services, file) {
            database = remembered;
        }
    }
    let now = services.state.get();
    if now.playgrounds.get(tab.id.as_str()).is_some() || !now.tabs.tabs.iter().any(|each| each.id == tab.id) {
        return;
    }
    let draft = tab.draft.as_ref().map(|draft| draft.text.clone());
    let saved_text = saved.unwrap_or_else(|| if draft.is_none() { example_script() } else { String::new() });
    dispatch(
        services,
        PlaygroundsEvent::Opened {
            playground: Box::new(PlaygroundState {
                tab: tab.id.clone(),
                default_database: database,
                text: draft.unwrap_or_else(|| saved_text.clone()),
                saved_text,
                selection: None,
                run: None,
                result: None,
                failed_line: None,
                layout: current_layout(&now),
                closed: None,
            }),
        },
    );
}

/// Keeps the playgrounds with the tabs: loads those missing, forgets those of the tabs closed.
fn follow(services: &Arc<Services>, loading: &Arc<Loading>) {
    let state = services.state.get();
    for (key, playground) in state.playgrounds.iter() {
        if !state.tabs.tabs.iter().any(|tab| tab.id.as_str() == key) && playground.closed != Some(true) {
            dispatch(services, PlaygroundsEvent::Closed { tab: TabId::from(key) });
        }
    }
    for tab in &state.tabs.tabs {
        let TabShows::Playground { file, .. } = &tab.shows else { continue };
        if state.playgrounds.get(tab.id.as_str()).is_none() && crate::stores::lock(&loading.0).insert(tab.id.clone()) {
            let (services, loading, tab, file) = (Arc::clone(services), Arc::clone(loading), tab.clone(), file.clone());
            tokio::spawn(async move {
                load(&services, &tab, file.as_ref());
                crate::stores::lock(&loading.0).remove(&tab.id);
            });
        }
    }
}

/// Starts the area: the playgrounds follow the tabs.
pub fn start(services: &Arc<Services>) {
    let loading = Arc::new(Loading::default());
    follow(services, &loading);
    let weak = Arc::downgrade(services);
    services.state.listen(Arc::new(move |event, _| {
        if let (AppEvent::Tabs(_), Some(services)) = (event, weak.upgrade()) {
            let loading = Arc::clone(&loading);
            // Out of the listener: it dispatches.
            tokio::spawn(async move { follow(&services, &loading) });
        }
    }));
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Services, &Json) -> Result<(), Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args).map(|()| Json::Null))
    };
    let (remembering, connecting, listing, choosing, recalling, running, stopping, splitting) = (
        Arc::clone(services),
        Arc::clone(services),
        Arc::clone(services),
        Arc::clone(services),
        Arc::clone(services),
        Arc::clone(services),
        Arc::clone(services),
        Arc::clone(services),
    );
    vec![
        ("playground.open", with(open)),
        ("playground.set-target", with(set_target)),
        ("playground.remember", at_once(move |args| remember(&remembering, args).map(|()| Json::Null))),
        ("playground.edit", with(edit)),
        ("playground.layout", with(layout)),
        (
            "playground.connect",
            action(move |args, cancel, _| {
                let services = Arc::clone(&connecting);
                async move { Ok(connected(&services, text_field(&args, "connection")?, cancel).await) }
            }),
        ),
        (
            "playground.list-databases",
            action(move |args, cancel, _| list_databases(Arc::clone(&listing), args, cancel)),
        ),
        ("playground.choose-file", action(move |args, _, _| choose_file(Arc::clone(&choosing), args))),
        ("playground.writable", at_once(|args| Ok(writable_problem(text_field(args, "path")?)))),
        (
            "playground.read-file",
            at_once(|args| {
                let largest = fields(args).get("largest").and_then(Json::as_f64).unwrap_or(9_007_199_254_740_991.0);
                Ok(read_playground_file(text_field(args, "path")?, largest))
            }),
        ),
        (
            "playground.remembered",
            at_once(move |args| {
                Ok(remembered_target(&recalling, text_field(args, "path")?).map_or(
                    Json::Null,
                    |(connection, database)| json!({ "connection": connection, "database": database }),
                ))
            }),
        ),
        (
            "playground.run",
            at_once(move |args| {
                running.playgrounds.start(&running, run_args(args)?)?;
                Ok(Json::Null)
            }),
        ),
        (
            "playground.stop",
            action(move |_, _, _| {
                let services = Arc::clone(&stopping);
                async move {
                    services.playgrounds.stop(&services).await;
                    Ok(Json::Null)
                }
            }),
        ),
        // The statements of a script, for **Run statement**: the process of a run parses it, as the core parses no
        // JavaScript.
        (
            "playground.statements",
            action(move |args, _, _| {
                let services = Arc::clone(&splitting);
                async move {
                    let text = text_field(&args, "text").unwrap_or_default().to_owned();
                    PlaygroundProcess::statements(&services.playground_program, &text)
                        .await
                        .map_err(|error| Thrown::message(error.to_string()))
                }
            }),
        ),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    mod the_files {
        use super::*;

        #[test]
        fn are_named_by_the_end_of_their_path() {
            assert_eq!(file_name("/home/me/report.mongodb.js"), "report.mongodb.js");
            assert_eq!(file_name(r"C:\q\a.js"), "a.js");
        }

        #[test]
        fn are_read_as_text_only_when_they_are_utf8() {
            let folder = tempfile::tempdir().unwrap();
            let text = folder.path().join("a.js");
            std::fs::write(&text, b"\xEF\xBB\xBFdb.x").unwrap();
            let binary = folder.path().join("b.js");
            std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
            let path = |path: &std::path::Path| path.to_string_lossy().into_owned();
            assert_eq!(read_playground_file(&path(&text), f64::MAX), json!({ "kind": "text", "text": "db.x" }));
            assert_eq!(read_playground_file(&path(&binary), f64::MAX), json!({ "kind": "not-text" }));
            assert_eq!(read_playground_file(&path(&text), 2.0), json!({ "kind": "too-large" }));
            let missing = folder.path().join("c.js");
            assert_eq!(read_playground_file(&path(&missing), f64::MAX), json!({ "kind": "missing" }));
            assert_eq!(writable_problem(&path(&missing)), Json::Null);
            assert!(!missing.exists());
        }
    }
}
