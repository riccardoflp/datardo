//! The part of the app's state that says which Datardo runs, where, and on what: set once at start by the main
//! process. Ported from `src/shared/state/app.ts`.

use crate::feature::Platform;
use serde::{Deserialize, Serialize};

/// The versions of what Datardo runs on, as About shows them.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Runtime {
    /// The version of Electron.
    pub electron: String,
    /// The version of Chromium.
    pub chromium: String,
    /// The version of Node.js.
    pub node: String,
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
