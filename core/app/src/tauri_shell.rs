//! The window and the system around it as Tauri gives them: the window's buttons, its place, the displays, the file
//! dialogs (`tauri-plugin-dialog`), the file manager and the browser (`tauri-plugin-opener`), and the clipboard
//! (`tauri-plugin-clipboard-manager`). Ported from what `src/main/window-host.ts` and the actions asked of Electron.
//!
//! Places are in logical pixels, as Electron gave them: `window.json` keeps what Electron wrote.

use crate::shell::{Choosing, FileDialog, Shell, WindowAct};
use crate::stores::lock;
use datardo_features::window::placement::{Placement, Rectangle};
use datardo_runner::ports::PortFuture;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// The label of Datardo's one window.
pub const WINDOW: &str = "main";

/// The shell of the application.
pub struct TauriShell {
    app: AppHandle,
    /// The place the window had when it was last neither maximized, full screen nor minimized: what is saved while it
    /// is maximized, as Electron's `getNormalBounds`.
    normal: Mutex<Option<Placement>>,
}

impl TauriShell {
    /// The shell of the application's window.
    #[must_use]
    pub fn new(app: AppHandle) -> Self {
        Self { app, normal: Mutex::new(None) }
    }

    fn window(&self) -> Option<WebviewWindow> {
        self.app.get_webview_window(WINDOW)
    }

    /// The window's bounds now, in logical pixels, when it is neither maximized, full screen nor minimized; kept as
    /// its normal bounds.
    pub fn follow_bounds(&self) {
        let Some(window) = self.window() else { return };
        let special = window.is_maximized().unwrap_or(false)
            || window.is_fullscreen().unwrap_or(false)
            || window.is_minimized().unwrap_or(false);
        if special {
            return;
        }
        if let Some(bounds) = bounds_of(&window) {
            *lock(&self.normal) = Some(bounds);
        }
    }
}

/// The window's bounds, in logical pixels.
fn bounds_of(window: &WebviewWindow) -> Option<Placement> {
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
    Some(Placement {
        left: position.x.round(),
        top: position.y.round(),
        width: size.width.round(),
        height: size.height.round(),
        maximized: false,
    })
}

/// Places the window exactly: its place and size, in logical pixels.
pub fn place_window(window: &WebviewWindow, placement: &Placement) {
    let _ = window.set_size(LogicalSize::new(placement.width, placement.height));
    let _ = window.set_position(LogicalPosition::new(placement.left, placement.top));
}

impl Shell for TauriShell {
    fn act(&self, act: WindowAct) {
        let Some(window) = self.window() else { return };
        // A window that cannot do it now (gone, or the system refuses) stays as it is: nothing to tell the user.
        let _ = match act {
            WindowAct::Minimize => window.minimize(),
            WindowAct::Maximize => window.maximize(),
            WindowAct::Restore => {
                if window.is_minimized().unwrap_or(false) {
                    window.unminimize()
                } else {
                    window.unmaximize()
                }
            }
            WindowAct::FullScreen(on) => window.set_fullscreen(on),
            WindowAct::Show => window.unminimize().and_then(|()| window.show()),
            WindowAct::Focus => window.set_focus(),
            WindowAct::Hide => window.hide(),
        };
    }

    fn placement(&self) -> Option<Placement> {
        let window = self.window()?;
        if window.is_fullscreen().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
            return None;
        }
        if window.is_maximized().unwrap_or(false) {
            let normal = (*lock(&self.normal)).or_else(|| bounds_of(&window))?;
            return Some(Placement { maximized: true, ..normal });
        }
        self.follow_bounds();
        bounds_of(&window)
    }

    fn displays(&self) -> Vec<Rectangle> {
        let primary = self.app.primary_monitor().ok().flatten();
        let mut monitors = self.app.available_monitors().unwrap_or_default();
        if let Some(primary) = &primary {
            monitors.sort_by_key(|monitor| monitor.name() != primary.name());
        }
        monitors
            .iter()
            .map(|monitor| {
                let area = monitor.work_area();
                let scale = monitor.scale_factor();
                let position = area.position.to_logical::<f64>(scale);
                let size = area.size.to_logical::<f64>(scale);
                Rectangle { left: position.x, top: position.y, width: size.width, height: size.height }
            })
            .collect()
    }

    fn exit(&self) {
        self.app.exit(0);
    }

    fn open_path(&self, path: &str) -> Result<(), String> {
        self.app.opener().open_path(path, None::<&str>).map_err(|error| error.to_string())
    }

    fn open_link(&self, address: &str) -> Result<(), String> {
        self.app.opener().open_url(address, None::<&str>).map_err(|error| error.to_string())
    }

    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        self.app.clipboard().write_text(text.to_owned()).map_err(|error| error.to_string())
    }

    fn read_clipboard(&self) -> Result<String, String> {
        // An empty clipboard, or one that holds no text, reads as no text.
        Ok(self.app.clipboard().read_text().unwrap_or_default())
    }

    fn choose(&self, dialog: FileDialog) -> PortFuture<'static, Option<PathBuf>> {
        let mut builder = self.app.dialog().file().set_title(dialog.title);
        for filter in &dialog.filters {
            let extensions: Vec<&str> = filter.extensions.iter().map(String::as_str).collect();
            builder = builder.add_filter(filter.name.clone(), &extensions);
        }
        // A folder that exists is where the dialog starts, as Electron's `defaultPath` takes one.
        if let Some(path) = dialog.default_path.as_ref().filter(|path| path.is_dir()) {
            builder = builder.set_directory(path);
        } else if let Some(path) = &dialog.default_path {
            if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
                builder = builder.set_directory(folder);
            }
            if let Some(name) = path.file_name() {
                builder = builder.set_file_name(name.to_string_lossy());
            }
        }
        if let Some(window) = self.window() {
            builder = builder.set_parent(&window);
        }
        let (sender, chosen) = tokio::sync::oneshot::channel();
        let answer = move |path: Option<tauri_plugin_dialog::FilePath>| {
            let _ = sender.send(path.and_then(|path| path.into_path().ok()));
        };
        match dialog.choosing {
            Choosing::OpenFile => builder.pick_file(answer),
            Choosing::Folder => builder.pick_folder(answer),
            Choosing::SaveFile => builder.save_file(answer),
        }
        Box::pin(async move { chosen.await.ok().flatten() })
    }

    fn home(&self) -> Option<PathBuf> {
        self.app.path().home_dir().ok()
    }

    fn reveal(&self, path: &str) -> Result<(), String> {
        tauri_plugin_opener::reveal_item_in_dir(path).map_err(|error| error.to_string())
    }

    fn choose_many(&self, dialog: FileDialog) -> PortFuture<'static, Option<Vec<PathBuf>>> {
        let mut builder = self.app.dialog().file().set_title(dialog.title);
        for filter in &dialog.filters {
            let extensions: Vec<&str> = filter.extensions.iter().map(String::as_str).collect();
            builder = builder.add_filter(filter.name.clone(), &extensions);
        }
        if let Some(folder) = &dialog.default_path {
            builder = builder.set_directory(folder);
        }
        if let Some(window) = self.window() {
            builder = builder.set_parent(&window);
        }
        let (sender, chosen) = tokio::sync::oneshot::channel();
        builder.pick_files(move |paths: Option<Vec<tauri_plugin_dialog::FilePath>>| {
            let paths = paths.map(|paths| paths.into_iter().filter_map(|path| path.into_path().ok()).collect());
            let _ = sender.send(paths);
        });
        Box::pin(async move { chosen.await.ok().flatten() })
    }

    fn is_hidden(&self) -> bool {
        self.window().is_none_or(|window| !window.is_visible().unwrap_or(false))
    }
}
