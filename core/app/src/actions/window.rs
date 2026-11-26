//! The actions of the window area the runner carries out for app steps and app reads: what the plans of the window's
//! cards say, done to the one window, the tray, the system's file manager and browser. Ported from
//! `src/main/actions/window.ts` and the quit of `src/main/window-host.ts`.

use super::{action, at_once, fields};
use crate::services::Services;
use crate::shell::WindowAct;
use datardo_features::window::open_data_folder::folder_not_opened_error;
use datardo_features::window::open_link::is_web_link;
use datardo_features::window::placement::Placement;
use datardo_features::window::quit::is_other_work_in_progress;
use datardo_features::window::remember::placement_of;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::json::Json;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Saves the window's placement at once, so that a process killed a moment later keeps it.
pub fn save_placement(services: &Services, placement: Placement) {
    if services.window_file.change(|file| {
        let mut changed = file.clone();
        changed.placement = Some(placement);
        changed
    }) {
        services.stores.flush();
    }
}

fn on_the_window(services: &Arc<Services>, act: WindowAct) -> AppAction {
    let services = Arc::clone(services);
    at_once(move |_| {
        services.shell.act(act);
        Ok(Json::Null)
    })
}

/// Waits until no work but the close or the quit is in progress, at most `wait`.
async fn work_ended(services: &Services, wait: Duration) {
    let until = Instant::now() + wait;
    while Instant::now() < until && services.state.get().runner.work.iter().any(is_other_work_in_progress) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Ends Datardo: the stores write what waits, the run of a playground stops, the clients close, then the process ends.
pub async fn end(services: &Arc<Services>) {
    services.set_quitting();
    services.playgrounds.stop(services).await;
    services.run_quit_hooks();
    services.stores.flush();
    // The sessions first: a stream's cursor, a console's and a page's clients are closed on purpose.
    let _ = tokio::time::timeout(Duration::from_secs(5), crate::watch::close_all(services)).await;
    crate::consoles::close_all(services).await;
    crate::pubsub::close_all(services).await;
    // A server that does not answer does not keep Datardo running.
    let _ = tokio::time::timeout(Duration::from_secs(5), services.engines.disconnect_all()).await;
    services.stores.flush();
    services.shell.exit();
}

/// Quits once the work in progress cancelled by the plan has stopped, waiting for it up to `wait_ms`: the window's
/// place is saved, and the stores are written.
pub async fn quit(services: &Arc<Services>, wait_ms: u64) {
    // Saved here rather than by a plan of `window.remember`, which would wait for this quit to end.
    if let Some(placement) = services.shell.placement() {
        save_placement(services, placement);
    }
    services.set_quitting();
    work_ended(services, Duration::from_millis(wait_ms)).await;
    end(services).await;
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let saving = Arc::clone(services);
    let quitting = Arc::clone(services);
    let folder = Arc::clone(services);
    let linking = Arc::clone(services);
    let full_screen = Arc::clone(services);
    let tray = Arc::clone(services);
    vec![
        (
            "window.save-placement",
            at_once(move |args| {
                if let Some(placement) = placement_of(args) {
                    save_placement(&saving, placement);
                }
                Ok(Json::Null)
            }),
        ),
        ("window.minimize", on_the_window(services, WindowAct::Minimize)),
        ("window.maximize", on_the_window(services, WindowAct::Maximize)),
        ("window.restore", on_the_window(services, WindowAct::Restore)),
        (
            "window.set-full-screen",
            at_once(move |args| {
                full_screen.shell.act(WindowAct::FullScreen(fields(args).get("on") == Some(&Json::Bool(true))));
                Ok(Json::Null)
            }),
        ),
        ("window.show", on_the_window(services, WindowAct::Show)),
        ("window.focus", on_the_window(services, WindowAct::Focus)),
        ("window.hide", on_the_window(services, WindowAct::Hide)),
        (
            "window.show-tray",
            at_once(move |_| {
                let shown = datardo_features::window::tray::view(&tray.state.get());
                tray.shell.show_tray(shown).map(|()| Json::Null).map_err(Thrown::message)
            }),
        ),
        (
            "window.quit",
            action(move |args, _cancel, _progress| {
                let services = Arc::clone(&quitting);
                async move {
                    let wait = fields(&args).get("waitMs").and_then(Json::as_f64).unwrap_or(0.0).max(0.0);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    quit(&services, wait as u64).await;
                    Ok(Json::Null)
                }
            }),
        ),
        // The data folder in the system's file manager: the core's own, never a path the window gives (T24, R14.10).
        (
            "window.open-folder",
            at_once(move |_| {
                let path = folder.data_folder.to_string_lossy().into_owned();
                let opened = if path.is_empty() { Err("no folder".to_owned()) } else { folder.shell.open_path(&path) };
                opened.map(|()| Json::Null).map_err(|_| {
                    let error = folder_not_opened_error(&path);
                    Thrown::with_code(error.message, error.code)
                })
            }),
        ),
        (
            "window.open-link",
            at_once(move |args| {
                let address = fields(args).get("address").and_then(Json::as_str).filter(|address| is_web_link(address));
                // The plan has refused anything else already; this is the last guard before the system is asked.
                let Some(address) = address else {
                    return Err(Thrown::message("Datardo opens only web links."));
                };
                linking.shell.open_link(address.trim()).map(|()| Json::Null).map_err(Thrown::message)
            }),
        ),
    ]
}
