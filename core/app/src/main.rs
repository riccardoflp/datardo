//! Datardo, the application (D75): one window without the system's frame, which the page draws itself (D5,
//! `window.frame`), and the bridge between the page and the core (`bridge`). It wires the parts together and holds no
//! feature's logic (architecture); what the core does is behind [`core::Core`].

// A window, not a console program, once built for a release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod core;
mod zone;

use crate::bridge::Bridge;
use crate::core::{Events, StubCore};
use std::process::ExitCode;
use std::sync::Arc;
use tauri::Manager;

fn main() -> ExitCode {
    let run = tauri::Builder::default()
        .setup(|app| {
            let (events, received) = Events::channel();
            let version = app.package_info().version.to_string();
            app.manage(Bridge(Arc::new(StubCore::new(&version, events))));
            tauri::async_runtime::spawn(bridge::forward_events(app.handle().clone(), received));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bridge::ping,
            bridge::state,
            bridge::start,
            bridge::answer,
            bridge::cancel,
            bridge::dismiss,
            bridge::clear_log,
            bridge::export_log,
        ])
        .run(tauri::generate_context!());
    match run {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("datardo: {error}");
            ExitCode::FAILURE
        }
    }
}
