//! What the core asks of the window and of the system around it, carried out by the core started without a window
//! ([`NoWindow`] keeps what it was asked): the tray icon (`window.tray`), the picture of a chart written
//! (`chart.picture`), and what follows the features the window starts, the system's notifications among them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::actions::app_actions;
use datardo::core::Events;
use datardo::features::AppFeatures;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::shell::{NoWindow, Shell};
use datardo_features::window::tray::TrayEntry;
use datardo_runner::CancellationToken;
use datardo_runner::Thrown;
use datardo_runner::ports::AppActions;
use datardo_shared::json::Json;
use datardo_shared::state::app::Runtime;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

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

/// The core, the shell it was given, and its data folder.
struct Started {
    core: Arc<RealCore>,
    shell: Arc<NoWindow>,
    folder: tempfile::TempDir,
}

fn started() -> Started {
    let folder = tempfile::tempdir().unwrap();
    let shell = Arc::new(NoWindow::default());
    let (events, mut received) = Events::channel();
    tokio::spawn(async move { while received.recv().await.is_some() {} });
    let core = RealCore::start(CoreOptions {
        data_folder: folder.path().to_path_buf(),
        version: "0.0.0-test".to_owned(),
        runtime: Runtime { electron: String::new(), chromium: String::new(), node: String::new() },
        shell: Arc::clone(&shell) as Arc<dyn Shell>,
        cipher: Box::new(FakeCipher),
        electron: Box::new(|| ElectronScheme::Linux { password: None }),
        features: Arc::new(AppFeatures),
        playground_program: PathBuf::from(env!("CARGO_BIN_EXE_datardo")),
        events,
        zone: datardo_shared::zone::LocalZone::UTC,
    })
    .unwrap();
    Started { core, shell, folder }
}

/// Carries out an app action as the runner does for an app step.
async fn run(core: &RealCore, name: &str, args: Json) -> Result<Json, Thrown> {
    let action = app_actions(core.services()).unwrap().get(name).unwrap();
    action(args, CancellationToken::new(), None).await
}

mod window_tray {
    use super::*;

    #[tokio::test]
    async fn shows_the_icon_with_its_menu_and_takes_it_away_when_the_window_is_shown() {
        let started = started();
        run(&started.core, "window.show-tray", json!({})).await.unwrap();
        let tray = started.shell.tray().unwrap();
        assert_eq!(tray.tooltip, "Datardo: scheduled tasks keep running");
        assert!(matches!(&tray.entries[0], TrayEntry::Command { title, .. } if title == "Open Datardo"));
        // Shown again, the icon stays one.
        run(&started.core, "window.show-tray", json!({})).await.unwrap();
        run(&started.core, "window.show", json!({})).await.unwrap();
        assert!(started.shell.tray().is_none());
        drop(started.folder);
    }
}

mod chart_save_picture {
    use super::*;
    use datardo::files::Files;
    use datardo_runner::ports::FileWriter;
    use datardo_shared::feature::{FileAction, FileContent, FileStep};

    #[tokio::test]
    async fn writes_the_png_given_as_base64_and_says_why_it_could_not() {
        let started = started();
        let path = started.folder.path().join("orders-bar.png");
        let step = FileStep {
            text: "write orders-bar.png".to_owned(),
            on_failure: None,
            group: None,
            action: FileAction::Write,
            path: path.to_string_lossy().into_owned(),
            content: Some(FileContent {
                writer: "chart.picture".to_owned(),
                args: json!({ "picture": "iVBORw0KGgoAAAANSUhEUg==" }),
            }),
        };
        let files = Files(Arc::downgrade(started.core.services()));
        files.write(&step, &CancellationToken::new(), Arc::new(|_| {})).await.unwrap();
        let written = std::fs::read(&path).unwrap();
        assert_eq!(written, [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R']);
        // A folder in the way: *Could not save the chart:* and the system's reason.
        let folder = started.folder.path().join("chart.png");
        std::fs::create_dir(&folder).unwrap();
        let missing = FileStep { path: folder.to_string_lossy().into_owned(), ..step };
        let failed = files.write(&missing, &CancellationToken::new(), Arc::new(|_| {})).await.unwrap_err();
        assert!(failed.text().starts_with("Could not save the chart: "), "{}", failed.text());
    }
}

/// What follows the features the window starts, once each has ended (`followIntents`).
mod follow_intents {
    use super::*;
    use datardo::core::Core;
    use datardo::real_core::follow_intent;
    use datardo::services::Services;
    use datardo_runner::ports::StateHolder;
    use datardo_shared::bridge::{Intent, IntentResult};
    use datardo_shared::state::AppEvent;
    use datardo_shared::state::tabs::TabMemory;
    use datardo_shared::state::window::{WindowChange, WindowEvent};
    use datardo_shared::target::Target;
    use std::time::Duration;

    fn form(name: &str) -> Json {
        json!({
            "engine": "mongodb", "name": name, "connectionString": "mongodb://127.0.0.1:1", "password": "",
            "redisMode": "fields", "host": "localhost", "port": "6379", "username": "", "database": "0", "folder": "",
            "color": "", "readOnly": false, "queriesFolder": "",
            "tls": { "on": false, "caFile": "", "certificateKeyFile": "", "keyPassword": "",
                     "allowInvalidCertificates": false, "allowInvalidHostnames": false },
            "ssh": { "on": false, "host": "", "port": "22", "username": "", "authentication": "password",
                     "password": "", "privateKeyFile": "", "passphrase": "" },
            "oplog": { "on": false, "connection": "" }
        })
    }

    /// Opens a collection tab of `shop.orders` on a connection saved, and gives its id.
    async fn collection_tab(started: &Started) -> String {
        let args = json!({ "form": form("Here"), "connection": null });
        let saved = started.core.start(Services::app_intent("connection.save", Some(args))).await;
        assert!(matches!(saved, IntentResult::Done), "{saved:?}");
        let state = started.core.services().state.get();
        let connection =
            state.connections.saved.iter().find(|each| each.saved.name == "Here").unwrap().saved.id.clone();
        let shows =
            json!({ "kind": "collection", "connection": connection, "database": "shop", "collection": "orders" });
        let opened = started.core.start(Services::app_intent("tab.open", Some(json!({ "shows": shows })))).await;
        assert!(matches!(opened, IntentResult::Done), "{opened:?}");
        started.core.services().state.get().tabs.tabs.last().unwrap().id.to_string()
    }

    fn intent(feature: &str, args: Json) -> Intent {
        Intent { feature: feature.into(), target: Target::App, place: None, args: Some(args) }
    }

    fn memory(started: &Started, tab: &str) -> TabMemory {
        let state = started.core.services().state.get();
        state.tabs.tabs.iter().find(|each| each.id == tab).unwrap().memory.clone().unwrap_or_default()
    }

    fn read() -> IntentResult {
        IntentResult::Read { result: json!({}) }
    }

    #[tokio::test]
    async fn keep_the_query_the_pipeline_and_the_chart_of_a_collection_tab_once_read() {
        let started = started();
        let tab = collection_tab(&started).await;
        let services = started.core.services();
        let keep = r#"{"mode":"find","texts":{"filter":"{ status: \"new\" }"}}"#;
        follow_intent(services, &intent("query.run", json!({ "tab": tab, "keep": keep })), &read(), Duration::ZERO);
        let query = memory(&started, &tab).query.unwrap();
        assert!(query.contains(r#"status: \"new\""#), "{query}");
        // A read that failed keeps nothing.
        let other = r#"{"mode":"find","texts":{"filter":"{}"}}"#;
        let failed = IntentResult::Failed { message: "no".to_owned(), details: None };
        follow_intent(services, &intent("query.run", json!({ "tab": tab, "keep": other })), &failed, Duration::ZERO);
        assert_eq!(memory(&started, &tab).query, Some(query.clone()));
        let pipeline = json!({ "stages": [] });
        let run = intent("aggregate.run", json!({ "tab": tab, "pipeline": pipeline }));
        follow_intent(services, &run, &read(), Duration::ZERO);
        let kept = memory(&started, &tab);
        assert!(kept.pipeline.is_some());
        assert_eq!(kept.query, Some(query));
        let input = datardo_shared::json::to_json(&datardo_features::chart::show::input_of_choices(None));
        follow_intent(services, &intent("chart.draw", json!({ "tab": tab, "input": input })), &read(), Duration::ZERO);
        assert!(memory(&started, &tab).choices.is_some_and(|choices| choices.get("chartType").is_some()));
    }

    #[tokio::test]
    async fn tell_the_system_of_long_work_that_ended_while_the_window_was_not_in_front() {
        let started = started();
        let services = started.core.services();
        let failed = IntentResult::Failed { message: "The server went away.".to_owned(), details: None };
        let work = intent("transfer.copy-collection", json!({}));
        follow_intent(services, &work, &IntentResult::Done, Duration::from_secs(31));
        assert!(started.shell.notified().is_empty(), "the window is in front");
        let away = WindowChange { focused: Some(false), ..WindowChange::default() };
        services.state.dispatch(AppEvent::Window(WindowEvent::Changed { window: away }));
        follow_intent(services, &work, &IntentResult::Done, Duration::from_secs(5));
        assert!(started.shell.notified().is_empty(), "the work was short");
        follow_intent(services, &work, &IntentResult::Done, Duration::from_secs(31));
        follow_intent(services, &work, &failed, Duration::from_secs(31));
        let texts: Vec<String> = started.shell.notified().into_iter().map(|(text, _)| text).collect();
        assert_eq!(texts, ["The work you started has ended.", "The server went away."]);
    }
}
