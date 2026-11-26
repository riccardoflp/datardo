//! The background work of the core and the files it writes, driven as the window and the runner drive them: the
//! scheduled tasks saved and run (`task.save`, **Run now**), the reads of files of the transfer and backup areas, the
//! dialogs of the keys and GridFS areas, and, when `MONGOMS_SYSTEM_BINARY` names a `mongod`, a run of a task on a
//! connection the run connects, backup tasks whose archive and folder are read back through the feeds, and the writer
//! of a GridFS download.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::core::{Core, Events};
use datardo::features::AppFeatures;
use datardo::files::Files;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::services::Services;
use datardo::shell::{FileDialog, NoWindow, Shell, WindowAct};
use datardo_features::backup::types::{DocumentsFeed, FeedBatches};
use datardo_features::window::placement::{Placement, Rectangle};
use datardo_runner::ports::{AppActions, CancellationToken, FileWriter, PortFuture, StateHolder};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{FileAction, FileContent, FileStep};
use datardo_shared::json::Json;
use datardo_shared::state::app::Runtime;
use datardo_shared::state::tasks::RunStatus;
use datardo_shared::target::Target;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct FakeCipher;

impl SecretCipher for FakeCipher {
    fn is_available(&self) -> bool {
        true
    }
    fn encrypt(&self, secret: &Secret) -> Result<Vec<u8>, CipherError> {
        Ok(secret.expose().bytes().map(|byte| byte ^ 0x5a).collect())
    }
    fn decrypt(&self, bytes: &[u8]) -> Option<Secret> {
        String::from_utf8(bytes.iter().map(|byte| byte ^ 0x5a).collect()).ok().map(Secret::new)
    }
}

/// A shell whose file dialogs choose what the test says, and which remembers what it was asked to show.
#[derive(Default)]
struct ChoosingShell {
    inner: NoWindow,
    chosen: Mutex<Vec<PathBuf>>,
    asked: Mutex<Vec<FileDialog>>,
    revealed: Mutex<Vec<String>>,
}

impl Shell for ChoosingShell {
    fn act(&self, act: WindowAct) {
        self.inner.act(act);
    }
    fn placement(&self) -> Option<Placement> {
        None
    }
    fn displays(&self) -> Vec<Rectangle> {
        Vec::new()
    }
    fn exit(&self) {}
    fn open_path(&self, _path: &str) -> Result<(), String> {
        Ok(())
    }
    fn open_link(&self, _address: &str) -> Result<(), String> {
        Ok(())
    }
    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        self.inner.write_clipboard(text)
    }
    fn read_clipboard(&self) -> Result<String, String> {
        self.inner.read_clipboard()
    }
    fn choose(&self, dialog: FileDialog) -> PortFuture<'static, Option<PathBuf>> {
        self.asked.lock().unwrap().push(dialog);
        let chosen = self.chosen.lock().unwrap().first().cloned();
        Box::pin(async move { chosen })
    }
    fn choose_many(&self, dialog: FileDialog) -> PortFuture<'static, Option<Vec<PathBuf>>> {
        self.asked.lock().unwrap().push(dialog);
        let chosen = self.chosen.lock().unwrap().clone();
        Box::pin(async move { (!chosen.is_empty()).then_some(chosen) })
    }
    fn home(&self) -> Option<PathBuf> {
        Some(PathBuf::from("/home/ada"))
    }
    fn reveal(&self, path: &str) -> Result<(), String> {
        self.revealed.lock().unwrap().push(path.to_owned());
        Ok(())
    }
}

fn started(folder: &Path, shell: Arc<dyn Shell>) -> Arc<RealCore> {
    let (events, mut received) = Events::channel();
    tokio::spawn(async move { while received.recv().await.is_some() {} });
    RealCore::start(CoreOptions {
        data_folder: folder.to_path_buf(),
        version: "0.0.0-test".to_owned(),
        runtime: Runtime::default(),
        shell,
        cipher: Box::new(FakeCipher),
        electron: Box::new(|| ElectronScheme::Linux { password: None }),
        features: Arc::new(AppFeatures),
        playground_program: PathBuf::from(env!("CARGO_BIN_EXE_datardo")),
        zone: datardo_shared::zone::LocalZone::UTC,
        events,
    })
    .unwrap()
}

/// Carries out an app action of the core by name, as an app step or an app read does.
async fn carry(core: &RealCore, name: &str, args: Json) -> Result<Json, datardo_runner::Thrown> {
    let registry = datardo::actions::app_actions(core.services()).unwrap();
    let action = registry.get(name).unwrap();
    action(args, CancellationToken::new(), None).await
}

fn task(connection: &str, folder: &Path) -> Json {
    json!({
        "id": "t-1", "name": "Export orders", "engine": "mongodb", "kind": "export", "enabled": true,
        "connection": connection, "database": "shop", "collection": "orders", "format": "jsonl",
        "folder": folder.to_string_lossy(), "pattern": "{name}", "schedule": { "kind": "daily", "time": "02:00" },
        "keep": 3, "runMissed": false, "notifySuccess": false, "since": 0
    })
}

fn read_json(path: &Path) -> Json {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn run_now(task: &str) -> Intent {
    Intent { feature: "task.run".into(), target: Target::App, place: None, args: Some(json!({ "task": task })) }
}

#[tokio::test(flavor = "multi_thread")]
async fn saves_a_task_and_logs_a_run_whose_connection_was_removed() {
    let folder = tempfile::tempdir().unwrap();
    let outputs = tempfile::tempdir().unwrap();
    let core = started(folder.path(), Arc::new(NoWindow::default()));
    let saved = carry(&core, "task.save", json!({ "task": task("c-gone", outputs.path()), "message": "Saved." })).await;
    assert_eq!(saved, Ok(Json::Null));
    let state = core.services().state.get();
    assert_eq!(state.tasks.tasks.len(), 1);
    assert_eq!(state.tasks.message.as_ref().map(|message| message.text.as_str()), Some("Saved."));
    // Run now: the plan refuses a task whose connection is gone, and the run is in its log as skipped.
    let result = core.start(run_now("t-1")).await;
    assert!(matches!(result, IntentResult::Refused { .. }), "{result:?}");
    let state = core.services().state.get();
    let run = &state.tasks.states.get("t-1").unwrap().runs[0];
    assert_eq!(run.status, RunStatus::Skipped);
    assert!(state.tasks.running.is_empty());
    core.services().stores.flush();
    let tasks = read_json(&folder.path().join("tasks/tasks.json"));
    assert_eq!(tasks["version"], json!(1));
    assert_eq!(tasks["tasks"][0]["id"], json!("t-1"));
    let log = read_json(&folder.path().join("tasks/t-1.json"));
    assert_eq!(log["runs"][0]["status"], json!("skipped"));
    // A task deleted takes its run log with it.
    assert_eq!(carry(&core, "task.delete", json!({ "task": "t-1" })).await, Ok(Json::Null));
    assert!(!folder.path().join("tasks/t-1.json").exists());
    assert!(core.services().state.get().tasks.tasks.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_the_tasks_a_previous_run_wrote_and_keeps_running_in_the_tray_for_an_enabled_one() {
    let folder = tempfile::tempdir().unwrap();
    let outputs = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.path().join("tasks")).unwrap();
    let file = json!({ "version": 1, "tasks": [task("c-gone", outputs.path())] });
    std::fs::write(folder.path().join("tasks/tasks.json"), file.to_string()).unwrap();
    let core = started(folder.path(), Arc::new(NoWindow::default()));
    let state = core.services().state.get();
    assert_eq!(state.tasks.tasks.len(), 1);
    assert!(state.tasks.writable);
    let keeps = datardo_features::task::tray::keeps_running(&state.settings, &state.tasks.tasks);
    assert_eq!(state.window.close_keeps_running, keeps);
    let disabled = carry(&core, "task.set-enabled", json!({ "task": "t-1", "enabled": false, "since": 5 })).await;
    assert_eq!(disabled, Ok(Json::Null));
    let state = core.services().state.get();
    assert!(!state.tasks.tasks[0].enabled);
    assert!(!state.window.close_keeps_running, "no enabled task keeps Datardo running");
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_import_and_metadata_files_and_remembers_the_folder_chosen() {
    let folder = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let shell = Arc::new(ChoosingShell::default());
    let core = started(folder.path(), Arc::clone(&shell) as Arc<dyn Shell>);
    let import = files.path().join("orders.json");
    std::fs::write(&import, "[{\"a\":1}]").unwrap();
    let read = carry(&core, "transfer.read-file", json!({ "path": import.to_string_lossy(), "most": 1024 })).await;
    assert_eq!(read, Ok(json!("[{\"a\":1}]")));
    let metadata = carry(&core, "backup.read-metadata", json!({ "paths": [import.to_string_lossy(), "/none"] })).await;
    assert_eq!(metadata, Ok(json!(["[{\"a\":1}]", null])));
    let names = carry(&core, "backup.list-names", json!({ "folder": files.path().to_string_lossy() })).await;
    assert_eq!(names, Ok(json!(["orders.json"])));
    // The folder of a new task is that of the last backup chosen, else the home folder.
    assert_eq!(carry(&core, "task.default-folder", Json::Null).await, Ok(json!("/home/ada")));
    let archive = files.path().join("shop.archive");
    shell.chosen.lock().unwrap().push(archive.clone());
    let args = json!({ "mode": "save", "title": "Back up", "button": "Back up", "name": "shop.archive",
                       "filters": [{ "name": "Archive", "extensions": ["archive"] }] });
    assert_eq!(carry(&core, "backup.choose-path", args).await, Ok(json!(archive.to_string_lossy())));
    let asked = shell.asked.lock().unwrap().last().cloned().unwrap();
    assert_eq!(asked.default_path, Some(PathBuf::from("/home/ada/shop.archive")));
    assert_eq!(asked.filters.len(), 1);
    assert_eq!(carry(&core, "task.default-folder", Json::Null).await, Ok(json!(files.path().to_string_lossy())));
    // An export of no step of this session is never opened; Reveal shows any path.
    let refused = carry(&core, "transfer.open-path", json!({ "path": import.to_string_lossy() })).await.unwrap_err();
    assert_eq!(refused.text(), format!("Datardo opens only a file it has just written: {}", import.display()));
    assert_eq!(carry(&core, "transfer.reveal-path", json!({ "path": "/tmp/x" })).await, Ok(Json::Null));
    assert_eq!(*shell.revealed.lock().unwrap(), ["/tmp/x"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn chooses_the_files_of_keys_and_of_gridfs() {
    let folder = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let shell = Arc::new(ChoosingShell::default());
    let core = started(folder.path(), Arc::clone(&shell) as Arc<dyn Shell>);
    assert_eq!(carry(&core, "key.read-file", json!({ "mode": "open" })).await, Ok(Json::Null));
    let keys = files.path().join("keys.redis");
    std::fs::write(&keys, "SET a 1\n").unwrap();
    shell.chosen.lock().unwrap().push(keys.clone());
    let read = carry(&core, "key.read-file", json!({ "mode": "open" })).await.unwrap();
    assert_eq!(read, json!({ "path": keys.to_string_lossy(), "name": "keys.redis", "text": "SET a 1\n" }));
    let chosen = carry(&core, "gridfs.choose-file", json!({ "mode": "open", "title": "Upload", "many": true })).await;
    let chosen = chosen.unwrap();
    assert_eq!(chosen[0]["name"], json!("keys.redis"));
    assert_eq!(chosen[0]["size"], json!(8));
    assert!(chosen[0]["id"]["$oid"].is_string());
    let checked =
        carry(&core, "gridfs.check-files", json!({ "files": [{ "path": keys.to_string_lossy(), "size": 8 }] }));
    assert_eq!(checked.await, Ok(Json::Null));
    let made = carry(&core, "gridfs.temporary-folder", Json::Null).await.unwrap();
    let made = PathBuf::from(made.as_str().unwrap());
    assert!(made.file_name().unwrap().to_string_lossy().starts_with("datardo-gridfs-"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&made).unwrap().permissions().mode() & 0o777, 0o700);
    }
    assert_eq!(carry(&core, "gridfs.temporary-folder", Json::Null).await, Ok(json!(made.to_string_lossy())));
    core.services().run_quit_hooks();
    assert!(!made.exists(), "the copies go when Datardo quits");
}

/// A `mongod` of its own on a free port, stopped when dropped.
struct Mongod {
    child: std::process::Child,
    port: u16,
    _folder: tempfile::TempDir,
}

impl Drop for Mongod {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn mongod() -> Option<Mongod> {
    let binary = std::env::var_os("MONGOMS_SYSTEM_BINARY")?;
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let folder = tempfile::tempdir().unwrap();
    let child = std::process::Command::new(binary)
        .args(["--dbpath", &folder.path().to_string_lossy(), "--port", &port.to_string(), "--bind_ip", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .ok()?;
    Some(Mongod { child, port, _folder: folder })
}

fn form(name: &str, connection_string: &str) -> Json {
    json!({
        "engine": "mongodb", "name": name, "connectionString": connection_string, "password": "",
        "redisMode": "fields", "host": "localhost", "port": "6379", "username": "", "database": "0", "folder": "",
        "color": "", "readOnly": false, "queriesFolder": "",
        "tls": { "on": false, "caFile": "", "certificateKeyFile": "", "keyPassword": "",
                 "allowInvalidCertificates": false, "allowInvalidHostnames": false },
        "ssh": { "on": false, "host": "", "port": "22", "username": "", "authentication": "password",
                 "password": "", "privateKeyFile": "", "passphrase": "" },
        "oplog": { "on": false, "redis": "", "channel": "", "namespace": "" }
    })
}

/// A connection saved to the `mongod`, once the server answers: its id.
async fn saved_connection(core: &RealCore, server: &Mongod) -> String {
    let address = format!("mongodb://127.0.0.1:{}/?directConnection=true", server.port);
    let saved = core
        .start(Services::app_intent(
            "connection.save",
            Some(json!({ "form": form("Here", &address), "connection": null })),
        ))
        .await;
    assert!(matches!(saved, IntentResult::Done), "{saved:?}");
    let state = core.services().state.get();
    let id = state.connections.saved.iter().find(|each| each.saved.name == "Here").unwrap().saved.id.to_string();
    // The server may still be starting: the connection is opened once it answers, then closed for the test.
    for _ in 0..40 {
        let intent = Intent {
            feature: "connection.connect".into(),
            target: Target::Connection { connection: id.as_str().into() },
            place: None,
            args: None,
        };
        let _ = core.start(intent).await;
        if core.services().engines.is_connected(&id.as_str().into()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert!(core.services().engines.is_connected(&id.as_str().into()));
    id
}

#[tokio::test(flavor = "multi_thread")]
async fn connects_the_connection_of_a_run_and_writes_its_output_in_the_folder_of_the_task() {
    let Some(server) = mongod() else {
        eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: the run is not tried.");
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let outputs = tempfile::tempdir().unwrap();
    let core = started(folder.path(), Arc::new(NoWindow::default()));
    let id = saved_connection(&core, &server).await;
    let disconnect = Intent {
        feature: "connection.disconnect".into(),
        target: Target::Connection { connection: id.as_str().into() },
        place: None,
        args: None,
    };
    let disconnected = core.start(disconnect).await;
    assert!(matches!(disconnected, IntentResult::Done), "{disconnected:?}");
    assert!(!core.services().engines.is_connected(&id.as_str().into()));
    assert_eq!(
        carry(&core, "task.save", json!({ "task": task(&id, outputs.path()), "message": "" })).await,
        Ok(Json::Null)
    );
    let result = core.start(run_now("t-1")).await;
    assert!(matches!(result, IntentResult::Done), "{result:?}");
    assert!(core.services().engines.is_connected(&id.as_str().into()), "the run connected its connection");
    let state = core.services().state.get();
    let run = &state.tasks.states.get("t-1").unwrap().runs[0];
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert_eq!(run.error, None);
    let output = run.output.as_deref().unwrap();
    assert!(outputs.path().join(output).is_file() || Path::new(output).is_file(), "{output} is written");
    assert!(state.tasks.running.is_empty());
    assert!(state.tasks.states.get("t-1").unwrap().running.is_none());
    core.services().engines.disconnect_all().await;
}

fn mongo(connection: &str, collection: &str, method: &str, arguments: Vec<Json>) -> ConnectionRequest {
    ConnectionRequest {
        connection: connection.into(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: "files".to_owned(),
            collection: Some(collection.to_owned()),
            method: method.to_owned(),
            arguments,
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_a_gridfs_file_through_a_part_file() {
    let Some(server) = mongod() else {
        eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: the download is not tried.");
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let core = started(folder.path(), Arc::new(NoWindow::default()));
    let id = saved_connection(&core, &server).await;
    let engines = &core.services().engines;
    let file_id = json!({ "$oid": "65a1b2c3d4e5f60718293a4b" });
    let files = json!({
        "_id": file_id, "length": { "$numberLong": "10" }, "chunkSize": { "$numberInt": "4" },
        "uploadDate": { "$date": { "$numberLong": "0" } }, "filename": "digits.txt"
    });
    engines.send(&mongo(&id, "fs.files", "insertOne", vec![files]), &CancellationToken::new()).await.unwrap();
    for (n, data) in [(0, "MDEyMw=="), (1, "NDU2Nw=="), (2, "ODk=")] {
        let chunk = json!({
            "files_id": file_id, "n": { "$numberInt": n.to_string() },
            "data": { "$binary": { "base64": data, "subType": "00" } }
        });
        engines.send(&mongo(&id, "fs.chunks", "insertOne", vec![chunk]), &CancellationToken::new()).await.unwrap();
    }
    let path = target.path().join("digits.txt");
    let step = FileStep {
        text: "download".to_owned(),
        on_failure: None,
        group: None,
        action: FileAction::Write,
        path: path.to_string_lossy().into_owned(),
        content: Some(FileContent {
            writer: "gridfs.download".to_owned(),
            args: json!({ "connection": id, "database": "files", "bucket": "fs", "id": file_id,
                          "title": "Downloading digits.txt", "length": 10 }),
        }),
    };
    let said = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&said);
    let progress: datardo_runner::ports::Progress =
        Arc::new(move |change| heard.lock().unwrap().push(serde_json::to_value(change).unwrap()));
    let files = Files(Arc::downgrade(core.services()));
    files.write(&step, &CancellationToken::new(), progress).await.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "0123456789");
    assert!(!target.path().join("digits.txt.part").exists());
    let said = said.lock().unwrap().clone();
    assert_eq!(said[0], json!({ "title": "Downloading digits.txt" }));
    assert_eq!(said.last().unwrap(), &json!({ "detail": "10 B of 10 B" }));
    // A file that is not there leaves nothing at the path.
    let gone = FileStep {
        content: Some(FileContent {
            writer: "gridfs.download".to_owned(),
            args: json!({ "connection": id, "database": "files", "bucket": "fs",
                          "id": { "$oid": "65a1b2c3d4e5f60718293a4c" }, "title": "", "length": 1 }),
        }),
        path: target.path().join("gone.txt").to_string_lossy().into_owned(),
        ..step
    };
    assert!(files.write(&gone, &CancellationToken::new(), Arc::new(|_| {})).await.is_err());
    assert!(!target.path().join("gone.txt").exists());
    assert!(!target.path().join("gone.txt.part").exists());
    core.services().engines.disconnect_all().await;
}

fn backup_task(id: &str, connection: &str, format: &str, folder: &Path) -> Json {
    json!({
        "id": id, "name": format!("Back up shop {format}"), "engine": "mongodb", "kind": "backup", "enabled": true,
        "connection": connection, "database": "shop", "format": format, "folder": folder.to_string_lossy(),
        "pattern": "{name}", "schedule": { "kind": "daily", "time": "02:00" }, "keep": 3, "runMissed": false,
        "notifySuccess": false, "since": 0
    })
}

fn insert(connection: &str, collection: &str, documents: Vec<Json>) -> ConnectionRequest {
    ConnectionRequest {
        connection: connection.into(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: "shop".to_owned(),
            collection: Some(collection.to_owned()),
            method: "insertMany".to_owned(),
            arguments: vec![Json::Array(documents)],
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
    }
}

fn numbered(count: i32) -> Vec<Json> {
    (0..count)
        .map(|n| json!({ "_id": { "$numberInt": n.to_string() }, "n": { "$numberInt": n.to_string() } }))
        .collect()
}

/// The documents of feeds, all of them, as the runner's feeds port gives them.
async fn fed(core: &RealCore, feeds: Vec<DocumentsFeed>) -> Vec<Json> {
    let batches = FeedBatches { documents: 2, bytes: None };
    let cancel = CancellationToken::new();
    let mut taken = datardo::transfer_feeds::read_feeds(&core.services().engines, feeds, batches, &cancel).unwrap();
    let mut documents = Vec::new();
    while let Some(batch) = taken.recv().await {
        documents.extend(batch.unwrap().documents);
    }
    documents
}

#[tokio::test(flavor = "multi_thread")]
async fn runs_backup_tasks_whose_archive_and_folder_read_back_as_written() {
    let Some(server) = mongod() else {
        eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: the backup is not tried.");
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let outputs = tempfile::tempdir().unwrap();
    let core = started(folder.path(), Arc::new(NoWindow::default()));
    let id = saved_connection(&core, &server).await;
    let engines = &core.services().engines;
    engines.send(&insert(&id, "orders", numbered(5)), &CancellationToken::new()).await.unwrap();
    engines.send(&insert(&id, "items", numbered(1)), &CancellationToken::new()).await.unwrap();
    for (task, format) in [("t-a", "archive"), ("t-g", "gzip")] {
        let saved = carry(&core, "task.save", json!({ "task": backup_task(task, &id, format, outputs.path()) })).await;
        assert_eq!(saved, Ok(Json::Null));
        let result = core.start(run_now(task)).await;
        assert!(matches!(result, IntentResult::Done), "{result:?}");
    }
    let state = core.services().state.get();
    let run_of = |task: &str| state.tasks.states.get(task).unwrap().runs[0].clone();
    let (archive, gzip) = (run_of("t-a"), run_of("t-g"));
    for run in [&archive, &gzip] {
        assert_eq!(run.status, RunStatus::Done, "{run:?}");
        assert_eq!(run.documents, Some(6.0));
        assert_eq!(run.collections, Some(2.0));
    }
    // The archive: its list of collections, then the documents of one collection, in one pass.
    let path = archive.output.clone().unwrap();
    #[allow(clippy::cast_precision_loss)]
    let size = std::fs::metadata(&path).unwrap().len() as f64;
    assert_eq!(archive.size, Some(size));
    assert!(!Path::new(&format!("{path}.part")).exists());
    let listed = carry(&core, "backup.read-archive-list", json!({ "path": path })).await.unwrap();
    let mut names: Vec<_> = listed.as_array().unwrap().iter().map(|each| each["collection"].to_string()).collect();
    names.sort();
    assert_eq!(names, ["\"items\"", "\"orders\""]);
    let feed =
        DocumentsFeed::Archive { path: path.clone(), database: "shop".to_owned(), collection: "orders".to_owned() };
    assert_eq!(fed(&core, vec![feed]).await, numbered(5));
    // The folder: a folder per database, the documents of each collection gzipped.
    let backup = gzip.output.clone().unwrap();
    let listing = carry(&core, "backup.list-folder", json!({ "path": backup })).await.unwrap();
    let shop = listing["folders"].as_array().unwrap().iter().find(|each| each["name"] == json!("shop")).unwrap();
    let mut files: Vec<_> = shop["files"].as_array().unwrap().iter().map(|each| each["name"].to_string()).collect();
    files.sort();
    assert_eq!(
        files,
        ["\"items.bson.gz\"", "\"items.metadata.json.gz\"", "\"orders.bson.gz\"", "\"orders.metadata.json.gz\""]
    );
    let bson = Path::new(&backup).join("shop/orders.bson.gz").to_string_lossy().into_owned();
    assert_eq!(fed(&core, vec![DocumentsFeed::Bson { path: bson }]).await, numbered(5));
    let query = DocumentsFeed::Query {
        connection: id.as_str().into(),
        database: "shop".to_owned(),
        collection: "orders".to_owned(),
        filter: json!({ "n": { "$gte": { "$numberInt": "3" } } }),
    };
    assert_eq!(fed(&core, vec![query]).await, numbered(5)[3..].to_vec());
    // A backup made by hand sends its own notification once written.
    let host = core.services().tasks.get().unwrap();
    let source = datardo::task_backup::BackupSource::of(&json!({ "connection": id, "database": "shop" }));
    let planned = datardo::task_backup::planned_backup(host, &source, &CancellationToken::new()).await.unwrap();
    let by_hand = outputs.path().join("by-hand.archive");
    let step = FileStep {
        text: "backup".to_owned(),
        on_failure: None,
        group: None,
        action: FileAction::Write,
        path: by_hand.to_string_lossy().into_owned(),
        content: Some(FileContent {
            writer: "backup.create".to_owned(),
            args: serde_json::to_value(&planned.args).unwrap(),
        }),
    };
    let files = Files(Arc::downgrade(core.services()));
    files.write(&step, &CancellationToken::new(), Arc::new(|_| {})).await.unwrap();
    assert!(by_hand.exists());
    let state = core.services().state.get();
    let said = state.runner.log.iter().filter(|line| line.source == "backup.create").count();
    assert_eq!(said, 1, "{:?}", state.runner.log);
    core.services().engines.disconnect_all().await;
}
