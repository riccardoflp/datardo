//! What the bridge's commands ask of the core: the app's state, the features to start, the answers to what the runner
//! opened in the window. The application knows the core only through [`Core`], which [`crate::real_core::RealCore`]
//! carries out.
//!
//! The core tells the window what changes through [`Events`]: every event of the app's state, as the JSON of
//! `src/shared/state` (an `AppEvent`), which the application sends on the channel `datardo:event`.

use datardo_shared::bridge::{DialogAnswer, Dismissal, ExportResult, Intent, IntentResult};
use datardo_shared::feature::{Failure, Platform};
use datardo_shared::ids::WorkId;
use datardo_shared::json::Json;
use std::future::Future;
use std::pin::Pin;
use tokio::sync::mpsc;

/// What an operation of the core returns: a future the bridge's command awaits, on Tauri's runtime (tokio).
pub type CoreFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The core as the bridge sees it: one method for each call of `Bridge` (`src/shared/bridge.ts`) but `ping`, which the
/// application answers itself. Every method is asynchronous, so that no call of the window waits on another (R10.6).
pub trait Core: Send + Sync {
    /// The app's state as the core holds it now: the JSON of `AppState`.
    fn state(&self) -> CoreFuture<'_, Json>;

    /// Starts a feature; resolves when it has ended.
    fn start(&self, intent: Intent) -> CoreFuture<'_, IntentResult>;

    /// Answers, or cancels, what the runner opened in the window.
    fn answer(&self, answer: DialogAnswer) -> CoreFuture<'_, ()>;

    /// Cancels work in progress (`runner.cancel`).
    fn cancel(&self, work: WorkId) -> CoreFuture<'_, ()>;

    /// Closes a notification, or an item of work that failed.
    fn dismiss(&self, dismissal: Dismissal) -> CoreFuture<'_, ()>;

    /// **Clear** of the Log (`runner.log`): empties it, after no confirmation.
    fn clear_log(&self) -> CoreFuture<'_, ()>;

    /// **Export…** of the Log (`runner.log`): asks the system for a file and writes `text` to it.
    ///
    /// # Errors
    /// The file could not be written.
    fn export_log(&self, text: String) -> CoreFuture<'_, Result<ExportResult, Failure>>;
}

/// Where the core sends the events of the app's state; the application forwards them to the window in order.
#[derive(Clone, Debug)]
pub struct Events(mpsc::UnboundedSender<Json>);

impl Events {
    /// A new channel of events: the side the core sends on, and the side the application receives from.
    #[must_use]
    pub fn channel() -> (Self, mpsc::UnboundedReceiver<Json>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (Self(sender), receiver)
    }

    /// Sends an event of the app's state. Once the window is gone nobody hears it, which is no error.
    pub fn send(&self, event: Json) {
        // The receiver is dropped only when the application ends: an event sent then has nobody to reach.
        let _ = self.0.send(event);
    }
}

/// The platform Datardo runs on, as `Platform` of `src/shared/feature.ts` names it.
#[must_use]
pub fn platform() -> Platform {
    match std::env::consts::OS {
        "windows" => Platform::Windows,
        "macos" => Platform::Macos,
        _ => Platform::Linux,
    }
}
