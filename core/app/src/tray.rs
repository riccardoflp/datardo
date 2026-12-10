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

/// The colors of the bands of Datardo's D, from the top: tones of the accent of the dark theme (`--color-accent` in the
/// middle), red, green and blue, as in `core/app/icons/icon.svg`.
const BAND_COLORS: [[u8; 3]; 3] = [[0xa8, 0xeb, 0xdc], [0x4f, 0xd1, 0xb5], [0x2f, 0xa8, 0x8e]];

/// How much larger than asked the icon is drawn, for screens that scale by two.
const SCALE: u32 = 2;

/// How many samples a pixel is measured with along each side, so that the edges of the D are smooth.
const SAMPLES: u32 = 4;

/// The band of the D at a point of its drawing, in the units of `icon.svg` (the D from 5 to 20 across and from 3 to
/// 21 down, a half circle of radius 9 around 11, 12 on its right), or none outside it and in the gaps between bands.
fn band_at(x: f64, y: f64) -> Option<usize> {
    let inside = x >= 5.0 && (3.0..=21.0).contains(&y) && (x <= 11.0 || (x - 11.0).hypot(y - 12.0) <= 9.0);
    if !inside {
        return None;
    }
    if y < 8.45 {
        Some(0)
    } else if (9.55..=14.45).contains(&y) {
        Some(1)
    } else if y >= 15.55 {
        Some(2)
    } else {
        None
    }
}

/// Datardo's icon, the D of its application icon without the square around it, in RGBA: twice the size asked, for
/// screens that scale by two, with its side. Drawn here, so that nothing is read from a file that a packaged build
/// might not ship.
#[must_use]
pub fn datardo_icon(size: u32) -> (Vec<u8>, u32) {
    let side = size * SCALE;
    let mut pixels = Vec::with_capacity(usize::try_from(side * side * 4).unwrap_or(0));
    // The D is 18 units high in a square of 20, and 15 wide, in the middle.
    let unit = f64::from(side) / 20.0;
    let left = (f64::from(side) - 15.0 * unit) / 2.0;
    let samples = f64::from(SAMPLES * SAMPLES);
    for y in 0..side {
        for x in 0..side {
            let mut sums = [0.0_f64; 3];
            let mut covered = 0.0_f64;
            for sample in 0..SAMPLES * SAMPLES {
                let px = f64::from(x) + (f64::from(sample % SAMPLES) + 0.5) / f64::from(SAMPLES);
                let py = f64::from(y) + (f64::from(sample / SAMPLES) + 0.5) / f64::from(SAMPLES);
                if let Some(band) = band_at(5.0 + (px - left) / unit, 2.0 + py / unit) {
                    for (sum, channel) in sums.iter_mut().zip(BAND_COLORS[band]) {
                        *sum += f64::from(channel);
                    }
                    covered += 1.0;
                }
            }
            // Every value is between 0 and 255: an average of channels, and the share of samples covered.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let round = |value: f64| (value + 0.5).floor() as u8;
            for sum in sums {
                pixels.push(if covered > 0.0 { round(sum / covered) } else { 0 });
            }
            pixels.push(round(covered / samples * 255.0));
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
        fn draws_the_d_in_three_bands_of_the_accent_twice_the_size_asked() {
            let (pixels, side) = datardo_icon(16);
            assert_eq!(side, 32);
            assert_eq!(pixels.len(), 32 * 32 * 4);
            let at = |x: usize, y: usize| &pixels[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4];
            // The corners are clear; down the middle, the three bands are opaque, from the lightest.
            assert_eq!(at(0, 0)[3], 0);
            assert_eq!(at(31, 31)[3], 0);
            assert_eq!(at(14, 6), &[0xa8, 0xeb, 0xdc, 255]);
            assert_eq!(at(14, 16), &[0x4f, 0xd1, 0xb5, 255]);
            assert_eq!(at(14, 26), &[0x2f, 0xa8, 0x8e, 255]);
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
