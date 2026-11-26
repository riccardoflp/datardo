//! The bridge, on the core's side: one Tauri command for each call of `Bridge` (`src/shared/bridge.ts`), with the JSON
//! of `datardo_shared::bridge`, and the channel on which the app's events reach the window. The window's side is
//! `src/ui/bridge/tauri.ts`; the names of the commands are written there whole, as here.

use crate::core::Core;
use datardo_shared::bridge::{DialogAnswer, Dismissal, ExportResult, Intent, IntentResult, PingReply};
use datardo_shared::ids::WorkId;
use datardo_shared::json::Json;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Runtime, State};
use tokio::sync::mpsc;

/// The channel of the app's events, as `bridgeChannel.event` names it.
pub const EVENT_CHANNEL: &str = "datardo:event";

/// The core the commands reach, held by Tauri.
pub struct Bridge(pub Arc<dyn Core>);

/// `ping`: that the core runs, and which Datardo it is.
#[tauri::command]
pub fn ping<R: Runtime>(app: AppHandle<R>) -> PingReply {
    PingReply { name: "Datardo".to_owned(), version: app.package_info().version.to_string() }
}

/// `state`: the app's state as the core holds it now.
///
/// # Errors
/// None; Tauri's asynchronous commands that borrow their state return a `Result`.
#[tauri::command]
pub async fn state(bridge: State<'_, Bridge>) -> Result<Json, String> {
    Ok(bridge.0.state().await)
}

/// `start`: starts a feature and resolves when it has ended. An intent the core cannot read (a target or a place not
/// yet ported) ends as **failed**, as a feature that threw, rather than as an error of the bridge.
///
/// # Errors
/// None, as for [`state`].
#[tauri::command]
pub async fn start(bridge: State<'_, Bridge>, intent: Json) -> Result<IntentResult, String> {
    Ok(start_from_json(bridge.0.as_ref(), intent).await)
}

/// What `start` does with the intent the window sent, whichever bridge carried it: Tauri's, or the test bridge's.
pub async fn start_from_json(core: &dyn Core, intent: Json) -> IntentResult {
    match serde_json::from_value::<Intent>(intent) {
        Ok(intent) => core.start(intent).await,
        Err(error) => IntentResult::Failed {
            message: "Datardo could not read what was started.".to_owned(),
            details: Some(error.to_string()),
        },
    }
}

/// `answer`: answers, or cancels, what the runner opened in the window.
///
/// # Errors
/// None, as for [`state`].
#[tauri::command]
pub async fn answer(bridge: State<'_, Bridge>, answer: DialogAnswer) -> Result<(), String> {
    bridge.0.answer(answer).await;
    Ok(())
}

/// `cancel`: cancels work in progress.
///
/// # Errors
/// None, as for [`state`].
#[tauri::command]
pub async fn cancel(bridge: State<'_, Bridge>, work: WorkId) -> Result<(), String> {
    bridge.0.cancel(work).await;
    Ok(())
}

/// `dismiss`: closes a notification, or an item of work that failed.
///
/// # Errors
/// None, as for [`state`].
#[tauri::command]
pub async fn dismiss(bridge: State<'_, Bridge>, dismissal: Dismissal) -> Result<(), String> {
    bridge.0.dismiss(dismissal).await;
    Ok(())
}

/// `clear_log`: **Clear** of the Log.
///
/// # Errors
/// None, as for [`state`].
#[tauri::command]
pub async fn clear_log(bridge: State<'_, Bridge>) -> Result<(), String> {
    bridge.0.clear_log().await;
    Ok(())
}

/// `export_log`: **Export…** of the Log, with the lines shown.
///
/// # Errors
/// The message of the failure: the window's promise is rejected with it, as Electron's was.
#[tauri::command]
pub async fn export_log(bridge: State<'_, Bridge>, text: String) -> Result<ExportResult, String> {
    bridge.0.export_log(text).await.map_err(|failure| failure.message)
}

/// Sends every event the core makes to the window, in order, until the core stops making them.
pub async fn forward_events<R: Runtime>(app: AppHandle<R>, mut events: mpsc::UnboundedReceiver<Json>) {
    while let Some(event) = events.recv().await {
        if let Err(error) = app.emit(EVENT_CHANNEL, event) {
            eprintln!("datardo: an event could not reach the window: {error}");
        }
    }
}
