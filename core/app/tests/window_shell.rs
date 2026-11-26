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
