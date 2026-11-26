//! The core started without a window on a data folder that holds what the Electron application wrote
//! (`test/fixtures/stored`), driven through `start` as the window drives it: a setting changed, a connection saved,
//! and, when `MONGOMS_SYSTEM_BINARY` names a `mongod`, connected.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::core::{Core, Events};
use datardo::features::AppFeatures;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::services::Services;
use datardo::shell::NoWindow;
use datardo_runner::ports::StateHolder;
use datardo_shared::bridge::IntentResult;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::json::Json;
use datardo_shared::state::app::Runtime;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// A cipher whose key is one byte: enough to see that nothing is written in clear text.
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

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/stored")
}

/// A data folder with the files the Electron application wrote.
fn data_folder() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    for file in ["connections/v1/connections.json", "secrets/v1/secrets.json", "formatting/v1/formatting.json"] {
        let name = Path::new(file).file_name().unwrap();
        std::fs::copy(fixtures().join(file), folder.path().join(name)).unwrap();
    }
    folder
}

fn started(folder: &Path) -> Arc<RealCore> {
    let (events, mut received) = Events::channel();
    // The window would reduce them; here they are only drained.
    tokio::spawn(async move { while received.recv().await.is_some() {} });
    RealCore::start(CoreOptions {
        data_folder: folder.to_path_buf(),
        version: "0.0.0-test".to_owned(),
        runtime: Runtime { electron: String::new(), chromium: String::new(), node: String::new() },
        shell: Arc::new(NoWindow::default()),
        cipher: Box::new(FakeCipher),
        electron: Box::new(|| ElectronScheme::Linux { password: None }),
        features: Arc::new(AppFeatures),
        playground_program: PathBuf::from(env!("CARGO_BIN_EXE_datardo")),
        events,
        zone: datardo_shared::zone::LocalZone::UTC,
    })
    .unwrap()
}

async fn start(core: &RealCore, feature: &str, args: Json) -> IntentResult {
    core.start(Services::app_intent(feature, Some(args))).await
}

fn read_json(path: &Path) -> Json {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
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

/// The id of the connection saved with this name.
fn id_named(core: &RealCore, name: &str) -> Option<String> {
    let state = core.services().state.get();
    state.connections.saved.iter().find(|each| each.saved.name == name).map(|each| each.saved.id.to_string())
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_what_the_electron_application_wrote() {
    let folder = data_folder();
    let core = started(folder.path());
    let state = core.services().state.get();
    assert!(state.connections.loaded);
    let names: Vec<&str> = state.connections.saved.iter().map(|each| each.saved.name.as_str()).collect();
    assert_eq!(names, ["Local", "Cache local", "Plain"]);
    assert_eq!(state.app.version, "0.0.0-test");
    assert!(state.tabs.restored);
    // The Electron application's values were read once: secrets.json keeps them encrypted with the keychain's key.
    core.services().stores.flush();
    let secrets = std::fs::read_to_string(folder.path().join("secrets.json")).unwrap();
    assert!(!secrets.contains("mongodb://"), "no secret in clear text");
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_a_setting_through_its_feature_and_writes_it() {
    let folder = data_folder();
    let core = started(folder.path());
    let result = start(&core, "settings.change", json!({ "name": "datardo.window.zoom", "value": 125 })).await;
    assert!(matches!(result, IntentResult::Done), "{result:?}");
    assert_eq!(core.services().state.get().settings.stored.get("datardo.window.zoom"), Some(&json!(125)));
    core.services().stores.flush();
    assert_eq!(read_json(&folder.path().join("settings.json"))["datardo.window.zoom"], json!(125));
}

#[tokio::test(flavor = "multi_thread")]
async fn saves_a_new_connection_with_its_secret_in_the_secret_storage() {
    let folder = data_folder();
    let core = started(folder.path());
    let args = json!({ "form": form("Added", "mongodb://ada:s3cret@db9:27017/app"), "connection": null });
    let result = start(&core, "connection.save", args).await;
    assert!(matches!(result, IntentResult::Done), "{result:?}");
    let id = id_named(&core, "Added").expect("the connection is saved");
    let state = core.services().state.get();
    let view = state.connections.saved.iter().find(|each| each.saved.id.as_str() == id).unwrap();
    assert!(view.secrets.connection_string);
    // The window is never given the password.
    assert!(!core.services().state.json().to_string().contains("s3cret"));
    core.services().stores.flush();
    let written = read_json(&folder.path().join("connections.json"));
    let ids: Vec<&str> =
        written["connections"].as_array().unwrap().iter().filter_map(|each| each["id"].as_str()).collect();
    assert!(ids.contains(&id.as_str()));
    assert!(!std::fs::read_to_string(folder.path().join("secrets.json")).unwrap().contains("s3cret"));
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_an_action_not_ported_yet_with_a_failure_that_says_so() {
    let folder = data_folder();
    let core = started(folder.path());
    let action = datardo_runner::ports::AppActions::get(
        &datardo::actions::app_actions(core.services()).unwrap(),
        "gridfs.upload",
    )
    .unwrap();
    let failed = action(Json::Null, datardo_runner::CancellationToken::new(), None).await.unwrap_err();
    assert_eq!(failed.text(), "Not yet ported: gridfs.upload");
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

#[tokio::test(flavor = "multi_thread")]
async fn connects_a_connection_saved_to_a_mongod() {
    let Some(server) = mongod() else {
        eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: the connect is not tried.");
        return;
    };
    let folder = data_folder();
    let core = started(folder.path());
    let address = format!("mongodb://127.0.0.1:{}/?directConnection=true", server.port);
    let saved = start(&core, "connection.save", json!({ "form": form("Here", &address), "connection": null })).await;
    assert!(matches!(saved, IntentResult::Done), "{saved:?}");
    let id = id_named(&core, "Here").unwrap();
    let mut state = ConnectionStateName::NotConnected;
    for _ in 0..20 {
        let intent = datardo_shared::bridge::Intent {
            feature: "connection.connect".into(),
            target: datardo_shared::target::Target::Connection { connection: id.as_str().into() },
            place: None,
            args: None,
        };
        let _ = core.start(intent).await;
        state = datardo_shared::state::connections::connection_state(
            &core.services().state.get().connections,
            &id.as_str().into(),
        );
        if state == ConnectionStateName::Connected {
            break;
        }
        // The server may still be starting.
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(state, ConnectionStateName::Connected);
    core.services().engines.disconnect_all().await;
}
