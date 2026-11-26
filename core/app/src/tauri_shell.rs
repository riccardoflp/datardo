//! The window and the system around it as Tauri gives them: the window's buttons, its place, the displays, the file
//! dialogs (`tauri-plugin-dialog`), the file manager and the browser (`tauri-plugin-opener`), the clipboard
//! (`tauri-plugin-clipboard-manager`), the tray icon (`tray.rs`), the system's notifications
//! (`tauri-plugin-notification`) and the user's folders. Ported from what `src/main/window-host.ts` and the actions
//! asked of Electron.
//!
//! Places are in logical pixels, as Electron gave them: `window.json` keeps what Electron wrote.

use crate::shell::{Choosing, FileDialog, Shell, WindowAct, folder_in_home};
use crate::stores::lock;
use crate::tray::{Starter, TRAY};
use datardo_features::window::placement::{Placement, Rectangle};
use datardo_features::window::tray::TrayView;
use datardo_runner::ports::PortFuture;
use datardo_shared::bridge::Intent;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock};
use tauri::tray::TrayIcon;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

/// The label of Datardo's one window.
pub const WINDOW: &str = "main";

/// The shell of the application.
pub struct TauriShell {
    app: AppHandle,
    /// The place the window had when it was last neither maximized, full screen nor minimized: what is saved while it
    /// is maximized, as Electron's `getNormalBounds`.
    normal: Mutex<Option<Placement>>,
    /// What starts the intents of the tray's menu and of a click on a notification, once the core runs.
    starter: Arc<OnceLock<Starter>>,
    /// The tray icon, while it is shown.
    tray: Mutex<Option<TrayIcon>>,
    /// What each entry of the tray's menu starts, by its identifier.
    tray_entries: Mutex<HashMap<String, Vec<Intent>>>,
    /// What a click on each notification of the system shown starts, by its identifier.
    clicks: Arc<Mutex<HashMap<i32, Vec<Intent>>>>,
    /// The identifier of the next notification.
    next_notification: AtomicI32,
    /// The clicks on the notifications are listened to from the first one that starts something.
    listening: Once,
}

impl TauriShell {
    /// The shell of the application's window.
    #[must_use]
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            normal: Mutex::new(None),
            starter: Arc::new(OnceLock::new()),
            tray: Mutex::new(None),
            tray_entries: Mutex::new(HashMap::new()),
            clicks: Arc::new(Mutex::new(HashMap::new())),
            next_notification: AtomicI32::new(1),
            listening: Once::new(),
        }
    }

    /// Gives the shell what starts the intents of the tray's menu and of the notifications, once the core runs.
    pub fn set_starter(&self, starter: Starter) {
        let _ = self.starter.set(starter);
    }

    fn start(&self, intents: Vec<Intent>) {
        if let Some(start) = self.starter.get() {
            start(intents);
        }
    }

    /// An entry of the tray's menu was chosen: what it starts is started (the application's menu events).
    pub fn tray_menu(&self, id: &str) {
        let intents = lock(&self.tray_entries).get(id).cloned();
        if let Some(intents) = intents {
            self.start(intents);
        }
    }

    /// Starts what a click on a notification starts, from the first notification that starts something on.
    fn listen_to_clicks(&self) {
        let (clicks, starter) = (Arc::clone(&self.clicks), Arc::clone(&self.starter));
        let app = self.app.clone();
        self.listening.call_once(move || {
            let _ = app.notification().on_action(move |performed| {
                if performed.action_id() != "tap" {
                    return;
                }
                let Some(id) = performed.notification().map(tauri_plugin_notification::ActiveNotification::id) else {
                    return;
                };
                let intents = lock(&clicks).remove(&id);
                if let (Some(intents), Some(start)) = (intents, starter.get()) {
                    start(intents);
                }
            });
        });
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
            WindowAct::Show => {
                // Shown again from the tray, the window takes its icon away.
                self.hide_tray();
                window.unminimize().and_then(|()| window.show())
            }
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
        self.hide_tray();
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

    fn notify_system(&self, text: &str, click: Vec<Intent>) {
        let id = self.next_notification.fetch_add(1, Ordering::SeqCst);
        if !click.is_empty() {
            lock(&self.clicks).insert(id, click);
            self.listen_to_clicks();
        }
        // A system that shows no notification shows none: nothing else says it.
        let _ = self.app.notification().builder().id(id).title("Datardo").body(text).show();
    }

    fn show_tray(&self, shown: TrayView) -> Result<(), String> {
        let mut tray = lock(&self.tray);
        if tray.is_some() {
            return Ok(());
        }
        let starter = Arc::clone(&self.starter);
        let start: Starter = Arc::new(move |intents| {
            if let Some(start) = starter.get() {
                start(intents);
            }
        });
        // On Linux the tray needs the system's AppIndicator library, whose crate panics when the system has none: a
        // desktop without a tray then shows no icon, as Electron showed none there (Q22), and Datardo goes on.
        let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::tray::build(&self.app, &shown, crate::core::platform(), start)
        }));
        let Ok(built) = built else { return Ok(()) };
        let icon = built.map_err(|error| error.to_string())?;
        *lock(&self.tray_entries) = crate::tray::entry_intents(&shown);
        *tray = Some(icon);
        Ok(())
    }

    fn hide_tray(&self) {
        if lock(&self.tray).take().is_some() {
            // The application keeps the icon too: it goes once both let it go.
            let _ = self.app.remove_tray_by_id(TRAY);
            lock(&self.tray_entries).clear();
        }
    }

    fn documents(&self) -> Option<PathBuf> {
        self.app.path().document_dir().ok().or_else(|| folder_in_home(self.home(), "Documents"))
    }

    fn pictures(&self) -> Option<PathBuf> {
        self.app.path().picture_dir().ok().or_else(|| folder_in_home(self.home(), "Pictures"))
    }
}
