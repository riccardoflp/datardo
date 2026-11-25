//! What the bridge's commands ask of the core: the app's state, the features to start, the answers to what the runner
//! opened in the window. The application knows the core only through [`Core`]; the runner and the state plug in behind
//! it as they are ported, and until then [`StubCore`] answers.
//!
//! The core tells the window what changes through [`Events`]: every event of the app's state, as the JSON of
//! `src/shared/state` (an `AppEvent`), which the application sends on the channel `datardo:event`.

use datardo_shared::bridge::{DialogAnswer, Dismissal, DismissalKind, ExportResult, Intent, IntentResult};
use datardo_shared::feature::Failure;
use datardo_shared::ids::WorkId;
use datardo_shared::json::Json;
use serde_json::json;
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

/// The state at start, as `initialState` of `src/shared/state` writes it (a unit test of the window checks that they
/// are the same).
const INITIAL_STATE: &str = include_str!("initial-state.json");

/// The platform as `Platform` of `src/shared/feature.ts` names it.
#[must_use]
pub fn platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        _ => "linux",
    }
}

/// The core until the runner and the state are ported: it holds the initial state, with the version and the platform
/// of this Datardo, starts no feature, and answers the calls that only change the state with their events.
#[derive(Debug)]
pub struct StubCore {
    state: Json,
    events: Events,
}

impl StubCore {
    /// The stub, as Datardo `version` on this platform, sending its events on `events`.
    #[must_use]
    pub fn new(version: &str, events: Events) -> Self {
        let mut state: Json = serde_json::from_str(INITIAL_STATE).unwrap_or(Json::Null);
        if let Some(app) = state.get_mut("app").and_then(Json::as_object_mut) {
            app.insert("version".to_owned(), Json::from(version));
            app.insert("platform".to_owned(), Json::from(platform()));
        }
        Self { state, events }
    }
}

impl Core for StubCore {
    fn state(&self) -> CoreFuture<'_, Json> {
        Box::pin(async move { self.state.clone() })
    }

    fn start(&self, intent: Intent) -> CoreFuture<'_, IntentResult> {
        Box::pin(async move {
            IntentResult::Failed { message: format!("Not yet ported: {}", intent.feature), details: None }
        })
    }

    fn answer(&self, _answer: DialogAnswer) -> CoreFuture<'_, ()> {
        // The stub opens no question, so there is nothing to answer.
        Box::pin(async {})
    }

    fn cancel(&self, _work: WorkId) -> CoreFuture<'_, ()> {
        // The stub starts no work, so there is nothing to cancel.
        Box::pin(async {})
    }

    fn dismiss(&self, dismissal: Dismissal) -> CoreFuture<'_, ()> {
        Box::pin(async move {
            let event = match dismissal.kind {
                DismissalKind::Notification => {
                    json!({ "slice": "runner", "type": "notification-closed", "id": dismissal.id })
                }
                DismissalKind::Work => json!({ "slice": "runner", "type": "work-ended", "id": dismissal.id }),
            };
            self.events.send(event);
        })
    }

    fn clear_log(&self) -> CoreFuture<'_, ()> {
        Box::pin(async move {
            self.events.send(json!({ "slice": "runner", "type": "log-cleared" }));
        })
    }

    fn export_log(&self, _text: String) -> CoreFuture<'_, Result<ExportResult, Failure>> {
        // The stub asks for no file: the export ends as if the user had chosen none.
        Box::pin(async { Ok(ExportResult::Cancelled) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::target::Target;

    fn stub() -> (StubCore, mpsc::UnboundedReceiver<Json>) {
        let (events, received) = Events::channel();
        (StubCore::new("1.2.3", events), received)
    }

    #[tokio::test]
    async fn the_state_is_the_initial_one_with_this_datardos_version_and_platform() {
        let (core, _received) = stub();
        let state = core.state().await;
        assert_eq!(state["app"]["version"], json!("1.2.3"));
        assert_eq!(state["app"]["platform"], json!(platform()));
        assert_eq!(state["nav"]["page"], json!("home"));
        assert_eq!(state["tabs"]["tabs"], json!([]));
    }

    #[tokio::test]
    async fn a_feature_fails_as_not_yet_ported() {
        let (core, _received) = stub();
        let intent = Intent { feature: "window.about".into(), target: Target::App, place: None, args: None };
        let result = serde_json::to_value(core.start(intent).await).unwrap_or_default();
        assert_eq!(result, json!({ "kind": "failed", "message": "Not yet ported: window.about" }));
    }

    #[tokio::test]
    async fn clearing_the_log_and_closing_a_notification_send_their_events() {
        let (core, mut received) = stub();
        core.clear_log().await;
        core.dismiss(Dismissal { kind: DismissalKind::Notification, id: "n1".to_owned() }).await;
        assert_eq!(received.recv().await, Some(json!({ "slice": "runner", "type": "log-cleared" })));
        assert_eq!(
            received.recv().await,
            Some(json!({ "slice": "runner", "type": "notification-closed", "id": "n1" }))
        );
    }

    #[tokio::test]
    async fn exporting_the_log_is_cancelled() {
        let (core, _received) = stub();
        assert_eq!(core.export_log("line".to_owned()).await, Ok(ExportResult::Cancelled));
    }
}
