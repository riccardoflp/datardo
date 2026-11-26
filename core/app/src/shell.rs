//! What the core asks of the window and of the system around it: the window's buttons, the system's file dialogs, its
//! file manager and browser, the clipboard. The application gives [`crate::tauri_shell::TauriShell`]; a core started
//! without a window (the tests) gives [`NoWindow`], which does nothing and chooses no file.

use datardo_features::window::placement::{Placement, Rectangle};
use datardo_runner::ports::PortFuture;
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

    /// Ends Datardo: what had to be written is written.
    fn exit(&self);

    /// Opens a folder in the system's file manager, or a file with its program.
    ///
    /// # Errors
    /// The system's reason.
    fn open_path(&self, path: &str) -> Result<(), String>;

    /// Shows a file selected in its folder, in the system's file manager, which runs nothing (Electron's
    /// `shell.showItemInFolder`). By default its folder is opened.
    ///
    /// # Errors
    /// The system's reason.
    fn reveal(&self, path: &std::path::Path) -> Result<(), String> {
        let folder = path.parent().unwrap_or(path);
        self.open_path(&folder.to_string_lossy())
    }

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
}

/// The shell of a core with no window: the tests. Nothing is shown and no file is chosen; the clipboard is kept here.
#[derive(Debug, Default)]
pub struct NoWindow {
    clipboard: Mutex<String>,
    exited: Mutex<bool>,
}

impl NoWindow {
    /// Whether the core asked to end.
    #[must_use]
    pub fn has_exited(&self) -> bool {
        *crate::stores::lock(&self.exited)
    }
}

impl Shell for NoWindow {
    fn act(&self, _act: WindowAct) {}

    fn placement(&self) -> Option<Placement> {
        None
    }

    fn displays(&self) -> Vec<Rectangle> {
        Vec::new()
    }

    fn exit(&self) {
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
