//! Ported from `src/features/window/frame.ts`
//! Feature: window.frame — the frame of the window on each platform: Datardo draws the whole window, and the system
//! keeps only its own buttons where it can draw them over the top bar.
//!
//! The options are those of an Electron `BrowserWindow`, ported as they are. Under Tauri the window has no system
//! decorations on any system (`decorations: false` in `tauri.conf.json`), so what this returns for Windows (the
//! system's buttons drawn over the top bar) and macOS does not hold there; the frame changes with the shell, not in
//! this port.

use super::placement::MINIMUM_SIZE;
use datardo_shared::feature::Platform;
use datardo_shared::json::serialize_js_number;
use serde::{Deserialize, Serialize};

/// The two themes the window is drawn in (`window.theme`, once `system` is resolved).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ThemeInUse {
    Dark,
    Light,
}

/// The height of the top bar, in pixels (Datardo's choice).
pub const TOP_BAR_HEIGHT: u32 = 40;

/// The colors of the frame in a theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct FrameColors {
    /// The token `--color-canvas`.
    pub background: &'static str,
    /// The token `--color-text`.
    pub symbols: &'static str,
}

/// The colors of the frame in each theme: those of the tokens `--color-canvas` and `--color-text`.
#[must_use]
pub fn frame_colors(theme: ThemeInUse) -> FrameColors {
    match theme {
        ThemeInUse::Dark => FrameColors { background: "#0b0d11", symbols: "#e7e9ee" },
        ThemeInUse::Light => FrameColors { background: "#e8ebf0", symbols: "#161a21" },
    }
}

/// Who draws the window's buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum WindowButtons {
    System,
    Datardo,
    None,
}

/// Electron's style of title bar: `hidden` with an overlay, `hiddenInset`, or none at all (`frame: false`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum TitleBarStyle {
    Hidden,
    HiddenInset,
    Default,
}

/// The system's buttons drawn over the top bar, on Windows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct TitleBarOverlay {
    pub color: String,
    pub symbol_color: String,
    pub height: u32,
}

/// The pixels the top bar leaves free at each end, for the system's buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct Room {
    pub left: u32,
    pub right: u32,
}

/// The options the application creates the window with, and the room the top bar leaves the system.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    /// The smallest width.
    #[serde(serialize_with = "serialize_js_number")]
    pub min_width: f64,
    /// The smallest height.
    #[serde(serialize_with = "serialize_js_number")]
    pub min_height: f64,
    /// The color the window starts with.
    pub background_color: String,
    /// Electron's style of title bar.
    pub title_bar_style: TitleBarStyle,
    /// Whether the system draws a frame.
    pub frame: bool,
    /// The system's buttons drawn over the top bar, on Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_bar_overlay: Option<TitleBarOverlay>,
    /// The pixels the top bar leaves free at each end.
    pub room: Room,
    /// Who draws minimize, maximize and close at the right of the top bar.
    pub buttons: WindowButtons,
    /// Whether the system shows Datardo's menu bar.
    pub menu_bar: bool,
}

/// The room of the system's three buttons on Windows at 100% scaling.
const WINDOWS_BUTTONS_WIDTH: u32 = 138;

/// The room left for the system's three buttons on macOS (Datardo's choice).
const MAC_BUTTONS_WIDTH: u32 = 78;

/// The size of each of Datardo's own buttons on Linux (Datardo's choice).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[allow(missing_docs)]
pub struct ButtonSize {
    pub width: u32,
    pub height: u32,
}

/// The size of each of Datardo's own buttons on Linux (Datardo's choice).
pub const LINUX_BUTTON_SIZE: ButtonSize = ButtonSize { width: 46, height: TOP_BAR_HEIGHT };

/// Feature: window.frame — the options of the window for a platform and a theme; they depend on nothing else.
#[must_use]
pub fn frame(platform: Platform, theme: ThemeInUse) -> Frame {
    let colors = frame_colors(theme);
    let common = |title_bar_style, frame, title_bar_overlay, room, buttons, menu_bar| Frame {
        min_width: MINIMUM_SIZE.width,
        min_height: MINIMUM_SIZE.height,
        background_color: colors.background.to_owned(),
        title_bar_style,
        frame,
        title_bar_overlay,
        room,
        buttons,
        menu_bar,
    };
    match platform {
        Platform::Windows => common(
            TitleBarStyle::Hidden,
            true,
            Some(TitleBarOverlay {
                color: colors.background.to_owned(),
                symbol_color: colors.symbols.to_owned(),
                height: TOP_BAR_HEIGHT,
            }),
            Room { left: 0, right: WINDOWS_BUTTONS_WIDTH },
            WindowButtons::System,
            false,
        ),
        Platform::Macos => common(
            TitleBarStyle::HiddenInset,
            true,
            None,
            Room { left: MAC_BUTTONS_WIDTH, right: 0 },
            WindowButtons::None,
            true,
        ),
        Platform::Linux => {
            common(TitleBarStyle::Default, false, None, Room { left: 0, right: 0 }, WindowButtons::Datardo, false)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_frame {
        use super::super::*;
        use datardo_shared::json::to_json;
        use serde_json::json;

        #[test]
        fn on_windows_dark_the_system_draws_its_buttons_over_the_top_bar_40_px_high_in_the_dark_colors() {
            let result = frame(Platform::Windows, ThemeInUse::Dark);
            assert_eq!(result.title_bar_style, TitleBarStyle::Hidden);
            assert_eq!(
                result.title_bar_overlay,
                Some(TitleBarOverlay {
                    color: frame_colors(ThemeInUse::Dark).background.to_owned(),
                    symbol_color: frame_colors(ThemeInUse::Dark).symbols.to_owned(),
                    height: 40,
                })
            );
            assert_eq!(result.room, Room { left: 0, right: 138 });
            assert_eq!(result.buttons, WindowButtons::System);
            assert!(!result.menu_bar);
            assert_eq!((result.min_width, result.min_height), (640.0, 400.0));
        }

        #[test]
        fn on_windows_light_the_system_buttons_take_the_light_colors() {
            let result = frame(Platform::Windows, ThemeInUse::Light);
            assert_eq!(result.title_bar_overlay.map(|overlay| overlay.symbol_color).as_deref(), Some("#161a21"));
            assert_eq!(result.background_color, frame_colors(ThemeInUse::Light).background);
        }

        #[test]
        fn on_macos_light_the_inset_buttons_78_px_left_free_the_menu_bar() {
            let result = frame(Platform::Macos, ThemeInUse::Light);
            assert_eq!(result.title_bar_style, TitleBarStyle::HiddenInset);
            assert_eq!(result.room, Room { left: 78, right: 0 });
            assert!(result.menu_bar);
            assert_eq!((result.min_width, result.min_height), (640.0, 400.0));
        }

        #[test]
        fn on_linux_dark_no_frame_datardo_s_own_buttons_no_menu_bar() {
            let result = frame(Platform::Linux, ThemeInUse::Dark);
            assert!(!result.frame);
            assert_eq!(result.buttons, WindowButtons::Datardo);
            assert!(!result.menu_bar);
            assert_eq!((result.min_width, result.min_height), (640.0, 400.0));
        }

        #[test]
        fn starts_with_the_background_of_the_theme_never_white() {
            assert_eq!(frame(Platform::Windows, ThemeInUse::Dark).background_color, "#0b0d11");
        }

        #[test]
        fn keeps_the_colors_of_the_frame_those_of_the_tokens_of_each_theme() {
            let tokens = include_str!("../../../../src/ui/theme/tokens.css");
            let value = |block: &str, token: &str| -> String {
                let at = block.find(token).unwrap() + token.len();
                block[at..].trim_start().chars().take_while(|each| *each == '#' || each.is_ascii_hexdigit()).collect()
            };
            let root = &tokens[tokens.find(":root {").unwrap()..];
            let root = &root[..root.find('}').unwrap()];
            let dark = frame_colors(ThemeInUse::Dark);
            assert_eq!(
                (value(root, "--color-canvas:"), value(root, "--color-text:")),
                (dark.background.to_owned(), dark.symbols.to_owned())
            );
            let light = &tokens[tokens.find("prefers-color-scheme: light)").unwrap()..];
            let light = &light[..light.find('}').unwrap()];
            let colors = frame_colors(ThemeInUse::Light);
            assert_eq!(
                (value(light, "--color-canvas:"), value(light, "--color-text:")),
                (colors.background.to_owned(), colors.symbols.to_owned())
            );
        }

        #[test]
        fn writes_the_frame_as_typescript_does() {
            assert_eq!(
                to_json(&frame(Platform::Windows, ThemeInUse::Dark)),
                json!({
                    "minWidth": 640,
                    "minHeight": 400,
                    "backgroundColor": "#0b0d11",
                    "titleBarStyle": "hidden",
                    "frame": true,
                    "titleBarOverlay": { "color": "#0b0d11", "symbolColor": "#e7e9ee", "height": 40 },
                    "room": { "left": 0, "right": 138 },
                    "buttons": "system",
                    "menuBar": false,
                })
            );
            assert_eq!(to_json(&frame(Platform::Macos, ThemeInUse::Dark))["titleBarStyle"], "hiddenInset");
            assert_eq!(to_json(&frame(Platform::Linux, ThemeInUse::Dark))["titleBarStyle"], "default");
        }
    }
}
