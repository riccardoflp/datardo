//! What the core asks of the window and of the system around it, carried out by the core started without a window
//! ([`NoWindow`] keeps what it was asked): the tray icon (`window.tray`) and the system's notifications.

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
