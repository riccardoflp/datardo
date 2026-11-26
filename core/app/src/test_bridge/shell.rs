//! The shell of the test bridge (D82): a [`Shell`] with no window and no system around it, which records what the core
//! asks of them so that a test reads it (`/test/calls`, `/test/window`), and answers the file dialogs as the test said
//! (`/test/dialogs`). The window's place and the displays are fixed: a test of the window's frame is checked by hand
//! on the Tauri application.

use crate::shell::{Choosing, FileDialog, Shell, WindowAct};
use crate::stores::lock;
use datardo_features::window::placement::{Placement, Rectangle};
use datardo_features::window::tray::TrayView;
use datardo_runner::ports::PortFuture;
use datardo_shared::bridge::Intent;
use datardo_shared::json::Json;
use serde_json::json;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::sync::watch;

/// The work area of the one display of a test.
pub const DISPLAY: Rectangle = Rectangle { left: 0.0, top: 0.0, width: 1920.0, height: 1080.0 };

/// The window's size at a start, as the UI tests give it (testing.md, "Determinism").
const START_SIZE: (f64, f64) = (1440.0, 900.0);

/// What a file dialog answers: the paths chosen, or none when it was closed.
pub type Answer = Option<Vec<PathBuf>>;

/// The answers of the file dialogs a test gave.
#[derive(Default, Debug)]
struct Answers {
    /// Answered first, one per dialog, in order.
    queue: VecDeque<Answer>,
    /// Then the answer of every dialog that opens a file, chooses a folder or saves one, until the test changes it.
    open: Option<Answer>,
    folder: Option<Answer>,
    save: Option<Answer>,
}

/// The window as a test sees it.
#[derive(Debug)]
struct Window {
    width: f64,
    height: f64,
    maximized: bool,
    full_screen: bool,
    minimized: bool,
    hidden: bool,
    zoom: f64,
    theme: String,
}

/// The shell of the test bridge.
#[derive(Debug)]
pub struct TestShell {
    home: Option<PathBuf>,
    window: Mutex<Window>,
    answers: Mutex<Answers>,
    clipboard: Mutex<String>,
    /// The paths and the links opened, as `open <path>`, `show <path>` and `link <address>`.
    opened: Mutex<Vec<String>>,
    /// What was done to the window, in order: `minimize`, `full-screen on`.
    acts: Mutex<Vec<String>>,
    /// The file dialogs asked, in order.
    dialogs: Mutex<Vec<Json>>,
    /// The system's notifications shown.
    notified: Mutex<Vec<String>>,
    tray: Mutex<Option<TrayView>>,
    /// Set once the core asked to end: the test bridge then stops.
    exited: watch::Sender<bool>,
}

fn choosing_name(choosing: Choosing) -> &'static str {
    match choosing {
        Choosing::OpenFile => "open",
        Choosing::Folder => "folder",
        Choosing::SaveFile => "save",
    }
}

fn act_name(act: WindowAct) -> &'static str {
    match act {
        WindowAct::Minimize => "minimize",
        WindowAct::Maximize => "maximize",
        WindowAct::Restore => "restore",
        WindowAct::FullScreen(true) => "full-screen on",
        WindowAct::FullScreen(false) => "full-screen off",
        WindowAct::Show => "show",
        WindowAct::Focus => "focus",
        WindowAct::Hide => "hide",
    }
}

impl TestShell {
    /// A shell whose home folder is `home`.
    #[must_use]
    pub fn new(home: Option<PathBuf>) -> Self {
        Self {
            home,
            window: Mutex::new(Window {
                width: START_SIZE.0,
                height: START_SIZE.1,
                maximized: false,
                full_screen: false,
                minimized: false,
                hidden: false,
                zoom: 1.0,
                theme: "system".to_owned(),
            }),
            answers: Mutex::new(Answers::default()),
            clipboard: Mutex::new(String::new()),
            opened: Mutex::new(Vec::new()),
            acts: Mutex::new(Vec::new()),
            dialogs: Mutex::new(Vec::new()),
            notified: Mutex::new(Vec::new()),
            tray: Mutex::new(None),
            exited: watch::channel(false).0,
        }
    }

    /// Whether the core asked to end, as it changes.
    #[must_use]
    pub fn exited(&self) -> watch::Receiver<bool> {
        self.exited.subscribe()
    }

    /// Adds answers to the queue, and sets the standing answers given: `{ "queue": [["/a.json"], null], "open":
    /// ["/a.json"], "save": "/b.json", "folder": null }`. A path alone is one path; `null` closes the dialog.
    pub fn give_answers(&self, given: &Json) {
        fn answer(value: &Json) -> Answer {
            match value {
                Json::String(path) => Some(vec![PathBuf::from(path)]),
                Json::Array(paths) => Some(paths.iter().filter_map(Json::as_str).map(PathBuf::from).collect()),
                _ => None,
            }
        }
        let mut guard = lock(&self.answers);
        if given.get("clear") == Some(&Json::Bool(true)) {
            *guard = Answers::default();
        }
        let answers = &mut *guard;
        if let Some(Json::Array(queue)) = given.get("queue") {
            answers.queue.extend(queue.iter().map(answer));
        }
        for (key, slot) in [("open", &mut answers.open), ("folder", &mut answers.folder), ("save", &mut answers.save)] {
            if let Some(value) = given.get(key) {
                *slot = Some(answer(value));
            }
        }
    }

    /// The text of the clipboard, read by a test.
    #[must_use]
    pub fn clipboard(&self) -> String {
        lock(&self.clipboard).clone()
    }

    /// Sets the text of the clipboard, as another program would.
    pub fn set_clipboard(&self, text: &str) {
        text.clone_into(&mut lock(&self.clipboard));
    }

    /// What the core asked of the system: the paths and links opened, the window's acts, the file dialogs, the
    /// notifications.
    #[must_use]
    pub fn calls(&self) -> Json {
        json!({
            "opened": *lock(&self.opened),
            "acts": *lock(&self.acts),
            "dialogs": *lock(&self.dialogs),
            "notifications": *lock(&self.notified),
        })
    }

    /// The window as the core left it.
    #[must_use]
    pub fn window_state(&self) -> Json {
        let window = lock(&self.window);
        json!({
            "title": "Datardo",
            "width": window.width,
            "height": window.height,
            "maximized": window.maximized,
            "fullScreen": window.full_screen,
            "minimized": window.minimized,
            "hidden": window.hidden,
            "zoom": window.zoom,
            "theme": window.theme,
            "tray": lock(&self.tray).as_ref().map(|tray| tray.tooltip.clone()),
            "exited": *self.exited.borrow(),
        })
    }

    /// Gives the window a size, as the user would by dragging its edge.
    pub fn resize(&self, width: f64, height: f64) {
        let mut window = lock(&self.window);
        window.width = width;
        window.height = height;
    }

    /// Gives the window the zoom and the theme the settings choose (`system`, `dark` or `light`).
    pub fn set_look(&self, zoom: f64, theme: &str) {
        let mut window = lock(&self.window);
        window.zoom = zoom;
        theme.clone_into(&mut window.theme);
    }

    fn record_opened(&self, call: &str, path: &str) {
        lock(&self.opened).push(format!("{call} {path}"));
    }

    fn answer(&self, choosing: Choosing) -> Answer {
        let mut answers = lock(&self.answers);
        if let Some(answer) = answers.queue.pop_front() {
            return answer;
        }
        let standing = match choosing {
            Choosing::OpenFile => &answers.open,
            Choosing::Folder => &answers.folder,
            Choosing::SaveFile => &answers.save,
        };
        standing.clone().flatten()
    }

    fn ask(&self, dialog: &FileDialog, many: bool) -> Answer {
        let filters: Vec<Json> = dialog
            .filters
            .iter()
            .map(|filter| json!({ "name": filter.name, "extensions": filter.extensions }))
            .collect();
        lock(&self.dialogs).push(json!({
            "choosing": choosing_name(dialog.choosing),
            "many": many,
            "title": dialog.title,
            "button": dialog.button,
            "defaultPath": dialog.default_path.as_ref().map(|path| path.to_string_lossy().into_owned()),
            "filters": filters,
        }));
        self.answer(dialog.choosing)
    }
}

impl Shell for TestShell {
    fn act(&self, act: WindowAct) {
        lock(&self.acts).push(act_name(act).to_owned());
        let mut window = lock(&self.window);
        match act {
            WindowAct::Minimize => window.minimized = true,
            WindowAct::Maximize => window.maximized = true,
            WindowAct::Restore => {
                if window.minimized {
                    window.minimized = false;
                } else {
                    window.maximized = false;
                }
            }
            WindowAct::FullScreen(on) => window.full_screen = on,
            WindowAct::Show => {
                window.hidden = false;
                window.minimized = false;
                drop(window);
                self.hide_tray();
            }
            WindowAct::Focus => {}
            WindowAct::Hide => window.hidden = true,
        }
    }

    fn placement(&self) -> Option<Placement> {
        let window = lock(&self.window);
        if window.full_screen || window.minimized || window.hidden {
            return None;
        }
        Some(Placement { left: 0.0, top: 0.0, width: window.width, height: window.height, maximized: window.maximized })
    }

    fn displays(&self) -> Vec<Rectangle> {
        vec![DISPLAY]
    }

    fn exit(&self) {
        self.hide_tray();
        self.exited.send_replace(true);
    }

    fn open_path(&self, path: &str) -> Result<(), String> {
        self.record_opened("open", path);
        Ok(())
    }

    fn open_link(&self, address: &str) -> Result<(), String> {
        self.record_opened("link", address);
        Ok(())
    }

    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        self.set_clipboard(text);
        Ok(())
    }

    fn read_clipboard(&self) -> Result<String, String> {
        Ok(self.clipboard())
    }

    fn choose(&self, dialog: FileDialog) -> PortFuture<'static, Option<PathBuf>> {
        let chosen = self.ask(&dialog, false).and_then(|paths| paths.into_iter().next());
        Box::pin(async move { chosen })
    }

    fn choose_many(&self, dialog: FileDialog) -> PortFuture<'static, Option<Vec<PathBuf>>> {
        let dialog = FileDialog { choosing: Choosing::OpenFile, ..dialog };
        let chosen = self.ask(&dialog, true);
        Box::pin(async move { chosen })
    }

    fn home(&self) -> Option<PathBuf> {
        self.home.clone()
    }

    fn reveal(&self, path: &str) -> Result<(), String> {
        self.record_opened("show", path);
        Ok(())
    }

    fn is_hidden(&self) -> bool {
        lock(&self.window).hidden
    }

    fn notify_system(&self, text: &str, _click: Vec<Intent>) {
        lock(&self.notified).push(text.to_owned());
    }

    fn show_tray(&self, tray: TrayView) -> Result<(), String> {
        lock(&self.tray).get_or_insert(tray);
        Ok(())
    }

    fn hide_tray(&self) {
        *lock(&self.tray) = None;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn dialog(choosing: Choosing) -> FileDialog {
        FileDialog::new(choosing, "Choose")
    }

    #[tokio::test]
    async fn answers_the_queue_first_then_the_standing_answer_of_each_kind() {
        let shell = TestShell::new(None);
        shell.give_answers(&json!({ "queue": ["/q.json", null], "save": "/s.json", "open": ["/a", "/b"] }));
        assert_eq!(shell.choose(dialog(Choosing::SaveFile)).await, Some(PathBuf::from("/q.json")));
        assert_eq!(shell.choose(dialog(Choosing::SaveFile)).await, None);
        assert_eq!(shell.choose(dialog(Choosing::SaveFile)).await, Some(PathBuf::from("/s.json")));
        assert_eq!(shell.choose_many(dialog(Choosing::OpenFile)).await.unwrap().len(), 2);
        assert_eq!(shell.choose(dialog(Choosing::Folder)).await, None);
        assert_eq!(shell.calls()["dialogs"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn records_the_acts_and_keeps_the_window_s_state() {
        let shell = TestShell::new(None);
        shell.act(WindowAct::Maximize);
        shell.act(WindowAct::Minimize);
        assert_eq!(shell.placement(), None);
        shell.act(WindowAct::Restore);
        assert_eq!(shell.placement().map(|placement| placement.maximized), Some(true));
        assert_eq!(shell.calls()["acts"], json!(["maximize", "minimize", "restore"]));
        shell.reveal("/x/y.json").unwrap();
        shell.open_link("https://example.com/").unwrap();
        assert_eq!(shell.calls()["opened"], json!(["show /x/y.json", "link https://example.com/"]));
    }
}
