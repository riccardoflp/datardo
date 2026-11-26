//! Ported from `src/main/tray.ts`
//!
//! `window.tray` in the core: the icon in the system's tray while Datardo runs without its window, and its menu. It is
//! there only while the window is hidden because closing it kept Datardo running. What the entries start is given to
//! the [`Starter`] the application sets, in order.

use datardo_features::window::tray::{TrayEntry, TrayView};
use datardo_shared::bridge::Intent;
use datardo_shared::feature::Platform;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Runtime};

/// The identifier of Datardo's tray icon.
pub const TRAY: &str = "datardo-tray";

/// The prefix of the identifiers of the tray menu's entries: `tray-0`, `tray-1`.
const ENTRY: &str = "tray-";

/// Starts intents of the app, one after the other.
pub type Starter = Arc<dyn Fn(Vec<Intent>) + Send + Sync>;

/// The color of Datardo's icon: the accent of the dark theme (`--color-accent`), red, green and blue.
const ICON_COLOR: [u8; 3] = [0x6e, 0xa8, 0xfe];

/// How much larger than asked the icon is drawn, for screens that scale by two.
const SCALE: u32 = 2;

/// Datardo's icon, drawn as a ring, in RGBA: twice the size asked, for screens that scale by two, with its side. Drawn
/// here, so that nothing is read from a file that a packaged build might not ship.
#[must_use]
pub fn datardo_icon(size: u32) -> (Vec<u8>, u32) {
    let side = size * SCALE;
    let mut pixels = Vec::with_capacity(usize::try_from(side * side * 4).unwrap_or(0));
    let center = (f64::from(side) - 1.0) / 2.0;
    let outer = f64::from(side) / 2.0 - 0.5;
    let inner = outer * 0.5;
    for y in 0..side {
        for x in 0..side {
            let distance = (f64::from(x) - center).hypot(f64::from(y) - center);
            let alpha = (outer - distance + 0.5).clamp(0.0, 1.0) * (distance - inner + 0.5).clamp(0.0, 1.0);
            pixels.extend_from_slice(&ICON_COLOR);
            // `Math.round(alpha * 255)`: alpha is between 0 and 1.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            pixels.push((alpha * 255.0 + 0.5).floor() as u8);
        }
    }
    (pixels, side)
}

/// The identifier of the menu entry at `index`.
fn entry_id(index: usize) -> String {
    format!("{ENTRY}{index}")
}

/// What each entry of the menu starts, by its identifier.
#[must_use]
pub fn entry_intents(shown: &TrayView) -> HashMap<String, Vec<Intent>> {
    shown
        .entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| match entry {
            TrayEntry::Command { intents, .. } => Some((entry_id(index), intents.clone())),
            TrayEntry::Separator => None,
        })
        .collect()
}

/// Builds the tray icon with its menu. A click on it starts what `shown.click` says, except on macOS, where it opens
/// the menu; the entries of the menu go to the application's menu events, by [`entry_intents`].
///
/// # Errors
/// The system's reason.
pub fn build<R: Runtime>(
    app: &AppHandle<R>,
    shown: &TrayView,
    platform: Platform,
    start: Starter,
) -> tauri::Result<TrayIcon<R>> {
    let menu = Menu::new(app)?;
    for (index, entry) in shown.entries.iter().enumerate() {
        match entry {
            TrayEntry::Command { title, .. } => {
                menu.append(&MenuItem::with_id(app, entry_id(index), title, true, None::<&str>)?)?;
            }
            TrayEntry::Separator => menu.append(&PredefinedMenuItem::separator(app)?)?,
        }
    }
    let (pixels, side) = datardo_icon(shown.icon_size);
    let mut builder = TrayIconBuilder::with_id(TRAY)
        .icon(Image::new_owned(pixels, side, side))
        .tooltip(&shown.tooltip)
        .menu(&menu)
        .show_menu_on_left_click(platform == Platform::Macos);
    if platform != Platform::Macos {
        let click = shown.click.clone();
        builder = builder.on_tray_icon_event(move |_, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                start(click.clone());
            }
        });
    }
    builder.build(app)
}

/// Whether a menu event is one of the tray's entries.
#[must_use]
pub fn is_entry(id: &str) -> bool {
    id.starts_with(ENTRY)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod window_tray {
        use super::*;
        use datardo_shared::state::initial_state;

        #[test]
        fn draws_a_ring_of_the_accent_twice_the_size_asked() {
            let (pixels, side) = datardo_icon(16);
            assert_eq!(side, 32);
            assert_eq!(pixels.len(), 32 * 32 * 4);
            let at = |x: usize, y: usize| &pixels[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4];
            // The center and the corners are clear; the ring is opaque.
            assert_eq!(at(16, 16)[3], 0);
            assert_eq!(at(0, 0)[3], 0);
            assert_eq!(at(16, 2), &[0x6e, 0xa8, 0xfe, 255]);
        }

        #[test]
        fn gives_each_command_of_the_menu_its_intents_and_none_to_the_separator() {
            let shown = datardo_features::window::tray::view(&initial_state());
            let intents = entry_intents(&shown);
            assert_eq!(intents.len(), 3);
            assert_eq!(
                intents["tray-1"].iter().map(|intent| intent.feature.0.as_str()).collect::<Vec<_>>(),
                ["window.single-instance", "task.show"]
            );
            assert!(!intents.contains_key("tray-2"));
            assert!(is_entry("tray-3") && !is_entry("quit"));
        }
    }
}
