//! Ported from `src/main/window-recover.ts`
//!
//! `window.recover` in the core: when the window's process dies or stops answering, a dialog of the system says so and
//! brings the window back. The connections and the work in progress live in the core and go on.
//!
//! What the application gives it is a [`RecoverHost`]: the web view's own events (gone, not answering, answering
//! again) are told to one [`Recovery`], which lives as long as Datardo, so that the times the window was gone are
//! counted across the windows created again.

use crate::services::spawn;
use crate::stores::lock;
use datardo_features::window::recover::{
    RecoverAction, RecoverView, TIMES_WINDOW_MS, WAIT_MS, WindowTrouble, times_in_last_minute, view,
};
use datardo_runner::ports::{CancellationToken, PortFuture};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the recovery needs from the rest of the core and from the window.
pub trait RecoverHost: Send + Sync {
    /// Whether the window is shown; a window hidden in the tray that is gone shows no dialog.
    fn is_shown(&self) -> bool;
    /// Whether Datardo is quitting, when the window going away is expected.
    fn is_quitting(&self) -> bool;
    /// Writes a line in the Log, as `[window.recover] <text>`.
    fn log(&self, text: &str);
    /// Creates the window again, with the tabs or without them.
    fn reload(&self, with_tabs: bool);
    /// Quits without asking: nothing can ask while the window is gone.
    fn quit_at_once(&self);
    /// The window is gone while hidden in the tray: it is created again when it is next shown.
    fn forget(&self);
    /// The time now, in milliseconds since 1970.
    fn now(&self) -> f64;
    /// Shows the system's message box: a warning titled *Datardo*, its first button the default and its last the
    /// cancel; the index of the button chosen, or none when it was closed by `cancel`.
    fn ask(&self, shown: RecoverView, cancel: CancellationToken) -> PortFuture<'static, Option<usize>>;
}

#[derive(Default)]
struct Watching {
    /// The dialog of a window not answering, closed when it answers again.
    waiting: Option<CancellationToken>,
    /// **Wait**: the dialog comes back after [`WAIT_MS`] when the window still does not answer.
    wait_timer: Option<CancellationToken>,
    /// The times the window's process was gone.
    gone_times: Vec<f64>,
}

/// Watches the window's process.
pub struct Recovery {
    host: Arc<dyn RecoverHost>,
    watching: Mutex<Watching>,
}

impl Recovery {
    /// Watches nothing yet.
    #[must_use]
    pub fn new(host: Arc<dyn RecoverHost>) -> Arc<Self> {
        Arc::new(Self { host, watching: Mutex::new(Watching::default()) })
    }

    /// The window's process is gone, for the system's reason: `crashed`, `killed`, `oom`, or `clean-exit`, which is
    /// no trouble.
    pub fn gone(self: &Arc<Self>, reason: &str) {
        if reason == "clean-exit" || self.host.is_quitting() {
            return;
        }
        let now = self.host.now();
        let times = {
            let mut watching = lock(&self.watching);
            watching.gone_times.push(now);
            watching.gone_times.retain(|time| now - time < TIMES_WINDOW_MS);
            times_in_last_minute(&watching.gone_times, now)
        };
        let trouble = WindowTrouble::Gone {
            reason: reason.to_owned(),
            times_in_minute: u32::try_from(times).unwrap_or(u32::MAX),
        };
        self.host.log(&view(&trouble).log_line);
        if !self.host.is_shown() {
            self.host.forget();
            return;
        }
        self.ask(trouble);
    }

    /// The window does not answer.
    pub fn not_answering(self: &Arc<Self>) {
        {
            let watching = lock(&self.watching);
            if watching.waiting.is_some() || watching.wait_timer.is_some() {
                return;
            }
        }
        self.host.log(&view(&WindowTrouble::NotAnswering).log_line);
        self.ask(WindowTrouble::NotAnswering);
    }

    /// The window answers again: its dialog closes, and **Wait** stops waiting.
    pub fn answering(&self) {
        let mut watching = lock(&self.watching);
        if let Some(waiting) = watching.waiting.take() {
            waiting.cancel();
        }
        if let Some(timer) = watching.wait_timer.take() {
            timer.cancel();
        }
    }

    fn ask(self: &Arc<Self>, trouble: WindowTrouble) {
        let shown = view(&trouble);
        let cancel = CancellationToken::new();
        lock(&self.watching).waiting = (trouble == WindowTrouble::NotAnswering).then(|| cancel.clone());
        let recovery = Arc::clone(self);
        spawn(async move {
            let buttons = shown.buttons.clone();
            let answer = recovery.host.ask(shown, cancel.clone()).await;
            if cancel.is_cancelled() {
                return;
            }
            lock(&recovery.watching).waiting = None;
            let does = answer.and_then(|index| buttons.get(index)).map(|button| button.does);
            recovery.carry_out(does);
        });
    }

    fn carry_out(self: &Arc<Self>, does: Option<RecoverAction>) {
        match does {
            Some(RecoverAction::Reload) => self.host.reload(true),
            Some(RecoverAction::ReloadWithoutTabs) => self.host.reload(false),
            Some(RecoverAction::Quit) => self.host.quit_at_once(),
            Some(RecoverAction::Wait) => {
                let timer = CancellationToken::new();
                lock(&self.watching).wait_timer = Some(timer.clone());
                let recovery = Arc::clone(self);
                spawn(async move {
                    tokio::select! {
                        () = timer.cancelled() => {}
                        () = tokio::time::sleep(Duration::from_millis(WAIT_MS)) => {
                            lock(&recovery.watching).wait_timer = None;
                            recovery.not_answering();
                        }
                    }
                });
            }
            None => {}
        }
    }
}

/// The recovery's host in the application: the window of Tauri, the core's Log and quit, the system's message box
/// (`tauri-plugin-dialog`).
///
/// Tauri 2 tells only of the web view's process gone, and only on macOS (`on_web_content_process_terminate`, with no
/// reason, taken as `crashed`); it tells nothing of a web view that does not answer, nor of its process gone on Windows
/// and Linux, where nothing reaches the recovery.
pub struct TauriRecoverHost {
    /// The core.
    pub core: Arc<crate::real_core::RealCore>,
    /// The window and the system around it.
    pub shell: Arc<crate::tauri_shell::TauriShell>,
    /// The application.
    pub app: tauri::AppHandle,
}

impl TauriRecoverHost {
    fn window(&self) -> Option<tauri::WebviewWindow> {
        use tauri::Manager;
        self.app.get_webview_window(crate::tauri_shell::WINDOW)
    }
}

/// The index of the button a message box of two buttons answered: the first for its OK, the last for its Cancel.
fn button_index(answer: &tauri_plugin_dialog::MessageDialogResult, titles: &[String]) -> Option<usize> {
    use tauri_plugin_dialog::MessageDialogResult;
    match answer {
        MessageDialogResult::Ok | MessageDialogResult::Yes => Some(0),
        MessageDialogResult::Cancel | MessageDialogResult::No => titles.len().checked_sub(1),
        MessageDialogResult::Custom(title) => titles.iter().position(|each| each == title),
    }
}

impl RecoverHost for TauriRecoverHost {
    fn is_shown(&self) -> bool {
        use crate::shell::Shell;
        !self.shell.is_hidden()
    }

    fn is_quitting(&self) -> bool {
        self.core.services().is_quitting()
    }

    fn log(&self, text: &str) {
        self.core.services().log("window.recover", datardo_shared::state::runner::LogKind::Info, text);
    }

    /// The page is loaded again, as Electron's `webContents.reload()`: the tabs come back from the state either way.
    fn reload(&self, _with_tabs: bool) {
        if let Some(window) = self.window() {
            let _ = window.reload();
        }
    }

    fn quit_at_once(&self) {
        let services = Arc::clone(self.core.services());
        tauri::async_runtime::spawn(async move { crate::actions::window::end(&services).await });
    }

    /// Tauri cannot create the window again when it is next shown: its page is loaded again now, hidden.
    fn forget(&self) {
        self.reload(true);
    }

    fn now(&self) -> f64 {
        self.core.services().now()
    }

    fn ask(&self, shown: RecoverView, cancel: CancellationToken) -> PortFuture<'static, Option<usize>> {
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
        let titles: Vec<String> = shown.buttons.iter().map(|button| button.title.clone()).collect();
        let text = match &shown.detail {
            Some(detail) => format!("{}\n\n{detail}", shown.message),
            None => shown.message.clone(),
        };
        let buttons = match titles.as_slice() {
            [only] => MessageDialogButtons::OkCustom(only.clone()),
            [first, .., last] => MessageDialogButtons::OkCancelCustom(first.clone(), last.clone()),
            [] => MessageDialogButtons::Ok,
        };
        let mut dialog =
            self.app.dialog().message(text).title("Datardo").kind(MessageDialogKind::Warning).buttons(buttons);
        if let Some(window) = self.window() {
            dialog = dialog.parent(&window);
        }
        let (sender, answered) = tokio::sync::oneshot::channel();
        dialog.show_with_result(move |answer| {
            let _ = sender.send(button_index(&answer, &titles));
        });
        // The system's box cannot be closed from here: once cancelled, its answer is not waited for.
        Box::pin(async move {
            tokio::select! {
                () = cancel.cancelled() => None,
                answer = answered => answer.ok().flatten(),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn reads_the_button_chosen_in_the_system_s_box() {
        use tauri_plugin_dialog::MessageDialogResult;
        let titles = vec!["Wait".to_owned(), "Reload".to_owned()];
        assert_eq!(button_index(&MessageDialogResult::Ok, &titles), Some(0));
        assert_eq!(button_index(&MessageDialogResult::Cancel, &titles), Some(1));
        assert_eq!(button_index(&MessageDialogResult::Custom("Reload".to_owned()), &titles), Some(1));
        assert_eq!(button_index(&MessageDialogResult::Custom("Other".to_owned()), &titles), None);
    }

    #[derive(Default)]
    struct Host {
        shown: bool,
        answer: Option<usize>,
        said: Mutex<Vec<String>>,
        asked: Mutex<Vec<RecoverView>>,
    }

    impl RecoverHost for Host {
        fn is_shown(&self) -> bool {
            self.shown
        }
        fn is_quitting(&self) -> bool {
            false
        }
        fn log(&self, text: &str) {
            lock(&self.said).push(format!("log {text}"));
        }
        fn reload(&self, with_tabs: bool) {
            lock(&self.said).push(format!("reload {with_tabs}"));
        }
        fn quit_at_once(&self) {
            lock(&self.said).push("quit".to_owned());
        }
        fn forget(&self) {
            lock(&self.said).push("forget".to_owned());
        }
        fn now(&self) -> f64 {
            1000.0
        }
        fn ask(&self, shown: RecoverView, _cancel: CancellationToken) -> PortFuture<'static, Option<usize>> {
            lock(&self.asked).push(shown);
            let answer = self.answer;
            Box::pin(async move { answer })
        }
    }

    async fn settled() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    mod window_recover {
        use super::*;

        #[tokio::test]
        async fn reloads_the_window_when_its_process_is_gone_and_reload_is_chosen() {
            let host = Arc::new(Host { shown: true, answer: Some(0), ..Host::default() });
            let recovery = Recovery::new(Arc::clone(&host) as Arc<dyn RecoverHost>);
            recovery.gone("crashed");
            settled().await;
            let said = lock(&host.said).clone();
            assert!(said[0].starts_with("log "));
            assert_eq!(said[1], "reload true");
        }

        #[tokio::test]
        async fn asks_nothing_of_a_window_hidden_in_the_tray_nor_of_a_clean_exit() {
            let host = Arc::new(Host::default());
            let recovery = Recovery::new(Arc::clone(&host) as Arc<dyn RecoverHost>);
            recovery.gone("clean-exit");
            recovery.gone("killed");
            settled().await;
            assert_eq!(lock(&host.said).last().map(String::as_str), Some("forget"));
            assert!(lock(&host.asked).is_empty());
        }

        #[tokio::test]
        async fn offers_to_reload_without_the_tabs_the_third_time_in_a_minute() {
            let host = Arc::new(Host { shown: true, answer: None, ..Host::default() });
            let recovery = Recovery::new(Arc::clone(&host) as Arc<dyn RecoverHost>);
            for _ in 0..3 {
                recovery.gone("crashed");
            }
            settled().await;
            let asked = lock(&host.asked).clone();
            assert!(asked[2].buttons.iter().any(|button| button.does == RecoverAction::ReloadWithoutTabs));
        }

        #[tokio::test]
        async fn asks_once_while_the_window_does_not_answer() {
            let host = Arc::new(Host { shown: true, answer: None, ..Host::default() });
            let recovery = Recovery::new(Arc::clone(&host) as Arc<dyn RecoverHost>);
            recovery.not_answering();
            recovery.not_answering();
            settled().await;
            assert_eq!(lock(&host.asked).len(), 1);
            recovery.answering();
        }
    }
}
