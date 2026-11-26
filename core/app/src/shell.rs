//! What the core asks of the window and of the system around it: the window's buttons, the system's file dialogs, its
//! file manager and browser, the clipboard. The application gives [`crate::tauri_shell::TauriShell`]; a core started
//! without a window (the tests) gives [`NoWindow`], which does nothing and chooses no file.

use datardo_features::window::placement::{Placement, Rectangle};
use datardo_features::window::tray::TrayView;
use datardo_runner::ports::PortFuture;
use datardo_shared::bridge::Intent;
use std::path::PathBuf;
use std::sync::Mutex;

/// What is done to the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowAct {
    /// Minimizes it.
    Minimize,
    /// Maximizes it.
    Maximize,
    /// Restores it from maximized, or from minimized.
    Restore,
    /// Full screen on or off.
    FullScreen(bool),
    /// Shows it, restored when minimized.
    Show,
    /// Brings it to the front with the focus.
    Focus,
    /// Hides it.
    Hide,
}

/// A filter of the system's file dialogs: `Certificates (*.pem, *.crt)`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Filter {
    /// Its name.
    pub name: String,
    /// The extensions, without the dot.
    pub extensions: Vec<String>,
}

/// What the system's file dialog chooses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choosing {
    /// A file to read.
    OpenFile,
    /// A folder.
    Folder,
    /// A file to write.
    SaveFile,
}

/// A file dialog of the system.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FileDialog {
    /// What it chooses.
    pub choosing: Choosing,
    /// Its title.
    pub title: String,
    /// The label of its button, where the system lets it be set.
    pub button: Option<String>,
    /// Its filters.
    pub filters: Vec<Filter>,
    /// The path it proposes: the name of a file to write, in its folder.
    pub default_path: Option<PathBuf>,
}

impl FileDialog {
    /// A dialog with a title and nothing else.
    #[must_use]
    pub fn new(choosing: Choosing, title: impl Into<String>) -> Self {
        Self { choosing, title: title.into(), button: None, filters: Vec::new(), default_path: None }
    }
}

/// The window and the system, as the core uses them.
pub trait Shell: Send + Sync {
    /// Does something to the window, when it is open.
    fn act(&self, act: WindowAct);

    /// The window's place as `window.remember` saves it; none when it is full screen, minimized or not open.
    fn placement(&self) -> Option<Placement>;

    /// The work areas of the displays now connected, the primary one first.
    fn displays(&self) -> Vec<Rectangle>;

    /// Ends Datardo: what had to be written is written; the tray icon is taken away.
    fn exit(&self);

    /// Opens a folder in the system's file manager, or a file with its program.
    ///
    /// # Errors
    /// The system's reason.
    fn open_path(&self, path: &str) -> Result<(), String>;

    /// Opens a web link in the system's browser.
    ///
    /// # Errors
    /// The system's reason.
    fn open_link(&self, address: &str) -> Result<(), String>;

    /// Writes a text to the clipboard.
    ///
    /// # Errors
    /// The system's reason.
    fn write_clipboard(&self, text: &str) -> Result<(), String>;

    /// The text of the clipboard.
    ///
    /// # Errors
    /// The system's reason.
    fn read_clipboard(&self) -> Result<String, String>;

    /// Asks the system for a file or a folder; none when the dialog was closed.
    fn choose(&self, dialog: FileDialog) -> PortFuture<'static, Option<PathBuf>>;

    /// The user's home folder.
    fn home(&self) -> Option<PathBuf>;

    /// Shows a file or a folder in the system's file manager, selected where the system can (Electron's
    /// `showItemInFolder`); its folder opened, by default.
    ///
    /// # Errors
    /// The system's reason.
    fn reveal(&self, path: &str) -> Result<(), String> {
        let folder = std::path::Path::new(path).parent().map(|folder| folder.to_string_lossy().into_owned());
        self.open_path(&folder.unwrap_or_default())
    }

    /// Asks the system for one file or more to read; none when the dialog was closed. One file, by default.
    fn choose_many(&self, dialog: FileDialog) -> PortFuture<'static, Option<Vec<PathBuf>>> {
        let chosen = self.choose(FileDialog { choosing: Choosing::OpenFile, ..dialog });
        Box::pin(async move { chosen.await.map(|path| vec![path]) })
    }

    /// Whether the window is hidden, in the tray, or not open (`window.tray`).
    fn is_hidden(&self) -> bool {
        false
    }

    /// A notification of the system titled *Datardo* (`task.notify`, `runner.notify`): none where the system shows
    /// none. A click on it starts `click`, in order, where the system tells of clicks.
    fn notify_system(&self, _text: &str, _click: Vec<Intent>) {}

    /// Shows the icon in the system's tray with its menu (`window.tray`); nothing when it is there already.
    ///
    /// # Errors
    /// The system's reason.
    fn show_tray(&self, _tray: TrayView) -> Result<(), String> {
        Ok(())
    }

    /// Takes the tray icon away: the window is shown again, or Datardo quits.
    fn hide_tray(&self) {}

    /// The user's documents folder, as Electron's `app.getPath('documents')`: `Documents` in the home folder, or the
    /// home folder itself when it has none, by default.
    fn documents(&self) -> Option<PathBuf> {
        folder_in_home(self.home(), "Documents")
    }

    /// The user's pictures folder, as Electron's `app.getPath('pictures')`: `Pictures` in the home folder, or the home
    /// folder itself when it has none, by default.
    fn pictures(&self) -> Option<PathBuf> {
        folder_in_home(self.home(), "Pictures")
    }
}

/// A folder of the home folder when it exists, else the home folder.
#[must_use]
pub fn folder_in_home(home: Option<PathBuf>, name: &str) -> Option<PathBuf> {
    let home = home?;
    let folder = home.join(name);
    Some(if folder.is_dir() { folder } else { home })
}

/// The shell of a core with no window: the tests. Nothing is shown and no file is chosen; the clipboard, the tray icon
/// and the system's notifications are kept here.
#[derive(Debug, Default)]
pub struct NoWindow {
    clipboard: Mutex<String>,
    exited: Mutex<bool>,
    tray: Mutex<Option<TrayView>>,
    notified: Mutex<Vec<(String, Vec<Intent>)>>,
}

impl NoWindow {
    /// Whether the core asked to end.
    #[must_use]
    pub fn has_exited(&self) -> bool {
        *crate::stores::lock(&self.exited)
    }

    /// The tray icon, while it is shown.
    #[must_use]
    pub fn tray(&self) -> Option<TrayView> {
        crate::stores::lock(&self.tray).clone()
    }

    /// The notifications of the system shown, with what a click on each starts.
    #[must_use]
    pub fn notified(&self) -> Vec<(String, Vec<Intent>)> {
        crate::stores::lock(&self.notified).clone()
    }
}

impl Shell for NoWindow {
    fn act(&self, act: WindowAct) {
        // Showing the window takes the tray icon away, as the application's does.
        if act == WindowAct::Show {
            self.hide_tray();
        }
    }

    fn notify_system(&self, text: &str, click: Vec<Intent>) {
        crate::stores::lock(&self.notified).push((text.to_owned(), click));
    }

    fn show_tray(&self, tray: TrayView) -> Result<(), String> {
        crate::stores::lock(&self.tray).get_or_insert(tray);
        Ok(())
    }

    fn hide_tray(&self) {
        *crate::stores::lock(&self.tray) = None;
    }

    fn placement(&self) -> Option<Placement> {
        None
    }

    fn displays(&self) -> Vec<Rectangle> {
        Vec::new()
    }

    fn exit(&self) {
        self.hide_tray();
        *crate::stores::lock(&self.exited) = true;
    }

    fn open_path(&self, _path: &str) -> Result<(), String> {
        Ok(())
    }

    fn open_link(&self, _address: &str) -> Result<(), String> {
        Ok(())
    }

    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        text.clone_into(&mut crate::stores::lock(&self.clipboard));
        Ok(())
    }

    fn read_clipboard(&self) -> Result<String, String> {
        Ok(crate::stores::lock(&self.clipboard).clone())
    }

    fn choose(&self, _dialog: FileDialog) -> PortFuture<'static, Option<PathBuf>> {
        Box::pin(async { None })
    }

    fn home(&self) -> Option<PathBuf> {
        std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
    }
}
