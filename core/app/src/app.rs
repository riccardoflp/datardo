//! The application: one window without the system's frame (D5, `window.frame`), the bridge between its page and the
//! core, and what the window's own events start. Ported from `src/main/index.ts`, `src/main/window-host.ts` and
//! `src/main/window-look.ts`; the tray is `tray.rs`, and the recovery of a window whose page stopped (`window.recover`)
//! `window_recover.rs`. The menu bar of macOS is not yet ported.

use crate::bridge::{self, Bridge};
use crate::core::Events;
use crate::data_folder::DataFolderLock;
use crate::features::AppFeatures;
use crate::real_core::{CoreOptions, RealCore};
use crate::shell::Shell;
use crate::stores::lock;
use crate::tauri_shell::{TauriShell, WINDOW, place_window};
use crate::window_recover::{Recovery, TauriRecoverHost};
use datardo_features::settings::read::setting;
use datardo_features::settings::types::SettingValue;
use datardo_features::window::frame::{ThemeInUse, frame, frame_colors};
use datardo_features::window::placement::{Placement, placement};
use datardo_features::window::remember::REMEMBER_DELAY_MS;
use datardo_runner::ports::StateHolder;
use datardo_shared::state::app::{Runtime, RuntimePart};
use datardo_shared::state::window::{WindowChange, WindowEvent as WindowSlice};
use datardo_shared::state::{AppEvent, AppState};
use datardo_storage::electron::{ELECTRON_APP_NAME, electron_scheme};
use datardo_storage::keychain::KeychainCipher;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::window::Color;
use tauri::{Manager, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

/// The name of the system's web view, as About shows it beside Tauri's version.
const WEBVIEW: &str = if cfg!(target_os = "windows") {
    "WebView2"
} else if cfg!(target_os = "macos") {
    "WKWebView"
} else {
    "WebKitGTK"
};

/// What runs Datardo, as About names it: Tauri's version, and the system's web view with its version when the system
/// says it.
fn runtime() -> Runtime {
    Runtime {
        shell: RuntimePart { name: "Tauri".to_owned(), version: tauri::VERSION.to_owned() },
        web_view: RuntimePart { name: WEBVIEW.to_owned(), version: tauri::webview_version().unwrap_or_default() },
    }
}

/// Whether an address is one of Datardo's own page: what Tauri serves (`tauri://localhost` on macOS and Linux,
/// `http://tauri.localhost` on Windows), or the development server while Datardo runs from the sources.
fn is_own_page(address: &tauri::Url, development: Option<&tauri::Url>) -> bool {
    address.scheme() == "tauri"
        || (address.scheme() == "http" && address.host_str() == Some("tauri.localhost"))
        || development.is_some_and(|server| address.origin() == server.origin())
}

/// A color of the frame, `#rrggbb`.
fn color_of(hex: &str) -> Option<Color> {
    let digits = hex.strip_prefix('#')?;
    let channel = |at: usize| digits.get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok());
    Some(Color(channel(0)?, channel(2)?, channel(4)?, 255))
}

/// The theme the settings choose: `dark`, `light`, or the system's.
fn theme_choice(state: &AppState) -> Option<Theme> {
    match setting(&state.settings, "datardo.window.theme") {
        Ok(SettingValue::Text(choice)) if choice == "dark" => Some(Theme::Dark),
        Ok(SettingValue::Text(choice)) if choice == "light" => Some(Theme::Light),
        _ => None,
    }
}

/// The zoom of the settings, as a factor.
fn zoom_of(state: &AppState) -> f64 {
    match setting(&state.settings, "datardo.window.zoom") {
        Ok(SettingValue::Number(zoom)) => zoom / 100.0,
        _ => 1.0,
    }
}

/// The theme and the zoom last given to the window. Each is given again only when the settings change it: giving the
/// theme makes the system tell of a change of theme, which would give it again, and again.
#[derive(Default)]
struct Look {
    given: Mutex<Option<(Option<Theme>, f64)>>,
}

impl Look {
    /// Gives the window the theme and the zoom of the settings, then follows the theme in use.
    fn apply(&self, window: &WebviewWindow, core: &RealCore) {
        let state = core.services().state.get();
        let (theme, zoom) = (theme_choice(&state), zoom_of(&state));
        let mut given = lock(&self.given);
        if given.map(|(was, _)| was) != Some(theme) {
            let _ = window.set_theme(theme);
        }
        if given.map(|(_, was)| was) != Some(zoom) {
            let _ = window.set_zoom(zoom);
        }
        *given = Some((theme, zoom));
        drop(given);
        follow_the_theme(window, core);
    }
}

/// Gives the window the background of the theme in use, and says in the state whether it is dark now.
fn follow_the_theme(window: &WebviewWindow, core: &RealCore) {
    let dark = window.theme().map_or(true, |theme| theme == Theme::Dark);
    let colors = frame_colors(if dark { ThemeInUse::Dark } else { ThemeInUse::Light });
    let _ = window.set_background_color(color_of(colors.background));
    if core.services().state.get().window.dark != dark {
        let change = WindowChange { dark: Some(dark), ..WindowChange::default() };
        core.services().state.dispatch(AppEvent::Window(WindowSlice::Changed { window: change }));
    }
}

/// What the window's events need.
struct Host {
    core: Arc<RealCore>,
    shell: Arc<TauriShell>,
    /// The placement opened with or last saved: a move or a resize that leaves it as it is saves nothing.
    known: Mutex<Option<Placement>>,
    /// The number of the last move or resize: the one remembered is the last of 500 ms.
    moves: AtomicU64,
    /// A close or a quit is asking.
    closing: Arc<AtomicBool>,
}

impl Host {
    /// Saves the window's place (`window.remember`).
    fn remember(&self) {
        if let Some(placement) = self.shell.placement() {
            *lock(&self.known) = Some(placement);
            self.core.start_soon("window.remember", Some(serde_json::json!(placement)));
        }
    }

    /// Saves the window's place 500 ms after the last move or resize.
    fn remember_soon(self: &Arc<Self>) {
        self.shell.follow_bounds();
        if self.shell.placement() == *lock(&self.known) {
            return;
        }
        let this = self.moves.fetch_add(1, Ordering::SeqCst) + 1;
        let host = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(REMEMBER_DELAY_MS)).await;
            if host.moves.load(Ordering::SeqCst) == this {
                host.remember();
            }
        });
    }

    /// Tells the state how the window is now.
    fn tell(&self, window: &WebviewWindow) {
        let state = self.core.services().state.get();
        let change = WindowChange {
            maximized: window.is_maximized().ok(),
            full_screen: window.is_fullscreen().ok(),
            focused: window.is_focused().ok(),
            ..WindowChange::default()
        };
        let now = &state.window;
        let same = change.maximized == Some(now.maximized)
            && change.full_screen == Some(now.full_screen)
            && change.focused == Some(now.focused);
        if !same {
            self.core.services().state.dispatch(AppEvent::Window(WindowSlice::Changed { window: change }));
        }
    }

    /// Starts the close, unless one is already asking (`window.close`).
    fn close(self: &Arc<Self>) {
        if self.closing.swap(true, Ordering::SeqCst) {
            return;
        }
        self.remember();
        let core = Arc::clone(&self.core);
        let closing = Arc::clone(&self.closing);
        tauri::async_runtime::spawn(async move {
            let intent = crate::services::Services::app_intent("window.close", None);
            let _ = core.start_intent(intent).await;
            closing.store(false, Ordering::SeqCst);
        });
    }
}

/// Runs Datardo on its data folder, held by `lock` until it ends.
pub fn run(data_folder: PathBuf, held: DataFolderLock) -> ExitCode {
    // `window.recover`: what Tauri tells of the web view's process, once the core runs.
    let recovery: Arc<OnceLock<Arc<Recovery>>> = Arc::new(OnceLock::new());
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init());
    // Only macOS tells that the web view's process is gone, and with no reason.
    #[cfg(target_os = "macos")]
    let builder = {
        let watching = Arc::clone(&recovery);
        builder.on_web_content_process_terminate(move |_| {
            let _entered = tauri::async_runtime::handle().inner().enter();
            if let Some(recovery) = watching.get() {
                recovery.gone("crashed");
            }
        })
    };
    let run = builder
        .setup(move |app| {
            let (events, received) = Events::channel();
            let shell = Arc::new(TauriShell::new(app.handle().clone()));
            let program = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("datardo"));
            let folder = data_folder.clone();
            // The core's timers and listeners run on Tauri's runtime of tokio.
            let _entered = tauri::async_runtime::handle().inner().enter();
            let core = RealCore::start(CoreOptions {
                data_folder: data_folder.clone(),
                version: app.package_info().version.to_string(),
                runtime: runtime(),
                shell: Arc::clone(&shell) as Arc<dyn Shell>,
                cipher: Box::new(KeychainCipher::open()),
                electron: Box::new(move || electron_scheme(&folder, ELECTRON_APP_NAME)),
                features: Arc::new(AppFeatures),
                playground_program: program,
                events,
                zone: crate::zone::system_zone(),
            })?;
            app.manage(Bridge(Arc::clone(&core) as Arc<dyn crate::core::Core>));
            let _ = recovery.set(Recovery::new(Arc::new(TauriRecoverHost {
                core: Arc::clone(&core),
                shell: Arc::clone(&shell),
                app: app.handle().clone(),
            })));
            // The entries of the tray's menu and a click on a notification start their intents in order.
            let starting = Arc::downgrade(&core);
            shell.set_starter(Arc::new(move |intents| {
                if let Some(core) = starting.upgrade() {
                    tauri::async_runtime::spawn(async move { core.start_each(intents).await });
                }
            }));
            let choosing = Arc::clone(&shell);
            app.on_menu_event(move |_, event| {
                let id = event.id().0.as_str();
                if crate::tray::is_entry(id) {
                    choosing.tray_menu(id);
                }
            });
            tauri::async_runtime::spawn(bridge::forward_events(app.handle().clone(), received));
            // The page is loaded once the bridge is managed: its first call is `state`. The frame is `window.frame`'s:
            // Datardo draws its own buttons on Windows and Linux, and macOS keeps its three over the top bar.
            let framed = frame(crate::core::platform(), ThemeInUse::Dark);
            // The page never navigates: a link it follows goes to `window.open-link`, which opens only web links in
            // the system's browser, as Electron's guard of the window did (D27, T19).
            let development = if cfg!(debug_assertions) { app.config().build.dev_url.clone() } else { None };
            let linking = Arc::clone(&core);
            let builder = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::default())
                .title("Datardo")
                .inner_size(1280.0, 800.0)
                .min_inner_size(framed.min_width, framed.min_height)
                .decorations(framed.frame)
                .shadow(true)
                .background_color(color_of(&framed.background_color).unwrap_or(Color(0x0b, 0x0d, 0x11, 255)))
                .disable_drag_drop_handler()
                .on_navigation(move |address| {
                    if is_own_page(address, development.as_ref()) {
                        return true;
                    }
                    let _entered = tauri::async_runtime::handle().inner().enter();
                    linking.start_soon("window.open-link", Some(serde_json::json!({ "address": address.as_str() })));
                    false
                })
                .visible(false);
            // Electron's hidden inset title bar: the system's buttons over the top bar, centered on its 40 px.
            #[cfg(target_os = "macos")]
            let builder = builder
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true)
                .traffic_light_position(tauri::LogicalPosition::new(16.0, 14.0));
            let window = builder.build()?;
            // Where `window.placement` says, from what `window.json` kept and the displays now connected.
            let saved = core.services().window_file.read(|file| file.placement);
            let placed = placement(saved.as_ref(), &shell.displays());
            place_window(&window, &placed);
            if placed.maximized {
                let _ = window.maximize();
            }
            let host = Arc::new(Host {
                core: Arc::clone(&core),
                shell: Arc::clone(&shell),
                known: Mutex::new(None),
                moves: AtomicU64::new(0),
                closing: Arc::new(AtomicBool::new(false)),
            });
            shell.follow_bounds();
            *lock(&host.known) = shell.placement();
            let look = Arc::new(Look::default());
            look.apply(&window, &core);
            let (looking, looked, look) = (window.clone(), Arc::clone(&core), Arc::clone(&look));
            core.services().state.listen(Arc::new(move |event, _| {
                if matches!(event, AppEvent::Settings(_)) {
                    look.apply(&looking, &looked);
                }
            }));
            let (watched, watching) = (window.clone(), Arc::clone(&host));
            window.on_window_event(move |event| match event {
                WindowEvent::CloseRequested { api, .. } => {
                    if !watching.core.services().is_quitting() {
                        api.prevent_close();
                        watching.close();
                    }
                }
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    watching.tell(&watched);
                    watching.remember_soon();
                }
                WindowEvent::Focused(_) => watching.tell(&watched),
                WindowEvent::ThemeChanged(_) => follow_the_theme(&watched, &watching.core),
                WindowEvent::Destroyed => watching.core.services().dialogs.cancel_all(),
                _ => {}
            });
            // A second Datardo on this data folder shows this one's window (`window.single-instance`).
            let woken = Arc::clone(&core);
            if let Err(error) =
                crate::wake::listen(&data_folder, move || woken.start_soon("window.single-instance", None))
            {
                core.services().log(
                    "window.single-instance",
                    datardo_shared::state::runner::LogKind::Error,
                    error.to_string(),
                );
            }
            window.show()?;
            // `window.check-update` by itself, 10 seconds after the window shows, then every 24 hours.
            crate::check_update::start_timer(&core);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bridge::ping,
            bridge::state,
            bridge::start,
            bridge::stop_read,
            bridge::answer,
            bridge::cancel,
            bridge::dismiss,
            bridge::clear_log,
            bridge::export_log,
        ])
        .run(tauri::generate_context!());
    drop(held);
    match run {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("datardo: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    mod window_guard {
        use super::super::is_own_page;
        use tauri::Url;

        fn url(address: &str) -> Url {
            Url::parse(address).unwrap()
        }

        #[test]
        fn keeps_the_pages_tauri_serves_on_every_system() {
            assert!(is_own_page(&url("tauri://localhost/index.html"), None));
            assert!(is_own_page(&url("http://tauri.localhost/"), None));
        }

        #[test]
        fn keeps_the_development_server_only_when_one_is_given() {
            let server = url("http://localhost:5173");
            assert!(is_own_page(&url("http://localhost:5173/src/main.tsx"), Some(&server)));
            assert!(!is_own_page(&url("http://localhost:5173/"), None));
            assert!(!is_own_page(&url("http://localhost:5174/"), Some(&server)));
        }

        #[test]
        fn hands_any_other_address_to_the_system_s_browser() {
            assert!(!is_own_page(&url("https://github.com/"), None));
            assert!(!is_own_page(&url("https://tauri.localhost/"), None));
            assert!(!is_own_page(&url("file:///etc/passwd"), None));
        }
    }
}
