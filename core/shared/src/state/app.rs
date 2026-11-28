//! The part of the app's state that says which Datardo runs, where, and on what: set once at start by the main
//! process. Ported from `src/shared/state/app.ts`.

use crate::feature::Platform;
use serde::{Deserialize, Serialize};

/// A program Datardo runs on, by its name and version: `Tauri` `2.12.7`, `WebKitGTK` `2.48.3`.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct RuntimePart {
    /// Its name.
    pub name: String,
    /// Its version; empty when the program does not say it.
    pub version: String,
}

/// What Datardo runs on, as About names it: the application's framework (Tauri), and the system's web view that
/// draws the window (WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux).
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Runtime {
    /// The application's framework.
    pub shell: RuntimePart,
    /// The web view that draws the window.
    pub web_view: RuntimePart,
}

/// Which Datardo runs, on which system, and where its data is.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfoState {
    /// The version of Datardo.
    pub version: String,
    /// The system it runs on.
    pub platform: Platform,
    /// The system and its architecture as About shows them: `Windows 11 x64`.
    pub system: String,
    /// What it runs on.
    pub runtime: Runtime,
    /// The data folder in use (data.md).
    pub data_folder: String,
    /// The identifiers of the features the runner can start, in order: the window draws a control only when the
    /// feature it starts is one of them.
    pub features: Vec<String>,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum AppInfoEvent {
    /// Datardo started.
    Started {
        /// Which Datardo runs, and where.
        info: AppInfoState,
    },
}

/// Before the main process has said anything.
#[must_use]
pub fn initial_app_info() -> AppInfoState {
    AppInfoState {
        version: "0.0.0".to_owned(),
        platform: Platform::Windows,
        system: String::new(),
        runtime: Runtime::default(),
        data_folder: String::new(),
        features: Vec::new(),
    }
}

impl Default for AppInfoState {
    fn default() -> Self {
        initial_app_info()
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_app_info(_state: AppInfoState, event: &AppInfoEvent) -> AppInfoState {
    match event {
        AppInfoEvent::Started { info } => info.clone(),
    }
}
