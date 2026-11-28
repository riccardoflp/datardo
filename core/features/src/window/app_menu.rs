//! Ported from `src/features/window/app-menu.ts`
//! Feature: window.app-menu
//!
//! On macOS the system's menu bar stays, with the commands a Mac user looks for there. The window draws its menus;
//! the core keeps whether a command of the window area is offered, which Go to asks too.

use super::size::{SizeVariant, is_size_offered};
use super::zoom::{ZoomVariant, is_zoom_offered, zoom_in_use};
use datardo_shared::state::AppState;

/// Whether a command of the window area is offered now; the commands of other areas say so on their own cards.
#[must_use]
pub fn is_window_command_offered(state: &AppState, id: &str) -> bool {
    let mut parts = id.split(':');
    let feature = parts.next().unwrap_or(id);
    let variant = parts.next().unwrap_or("");
    match feature {
        // A variant that is none of the three is offered, as `nextZoom` gives `undefined` for it.
        "window.zoom" => {
            ZoomVariant::from_name(variant).is_none_or(|variant| is_zoom_offered(zoom_in_use(&state.settings), variant))
        }
        "window.size" => {
            let variant = match variant {
                "minimize" => Some(SizeVariant::Minimize),
                "maximize" => Some(SizeVariant::Maximize),
                "restore" => Some(SizeVariant::Restore),
                _ => None,
            };
            variant.is_some_and(|variant| is_size_offered(&state.window, variant))
        }
        _ => true,
    }
}
