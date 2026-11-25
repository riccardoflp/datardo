//! Ported from `src/features/window/placement.ts`
//! Feature: window.placement — decides the size and place of the window at start, also when the display it was on is
//! gone.

use datardo_shared::json::serialize_js_number;
use serde::{Deserialize, Serialize};

/// A rectangle of the screen, in the system's pixels: a display's work area or a window's bounds.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct Rectangle {
    #[serde(serialize_with = "serialize_js_number")]
    pub left: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub top: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub width: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub height: f64,
}

/// What `window.remember` saves, and what this returns: the bounds when not maximized, and whether it is.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct Placement {
    #[serde(serialize_with = "serialize_js_number")]
    pub left: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub top: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub width: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub height: f64,
    pub maximized: bool,
}

/// A width and a height.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct Size {
    #[serde(serialize_with = "serialize_js_number")]
    pub width: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub height: f64,
}

/// The size the window opens with when nothing usable was saved.
pub const DEFAULT_SIZE: Size = Size { width: 1280.0, height: 800.0 };

/// The smallest window, on every platform (`window.frame`).
pub const MINIMUM_SIZE: Size = Size { width: 640.0, height: 400.0 };

/// A saved size under this is not used (Mongoster's check).
const SMALLEST_SAVED: Size = Size { width: 400.0, height: 300.0 };

/// How much of the window's width must be on a display for it to stay there (Datardo's choice).
const VISIBLE_WIDTH: f64 = 100.0;

/// The height of the top bar, which must be whole on a display (`window.frame`).
const TOP_BAR_HEIGHT: f64 = 40.0;

/// Feature: window.placement — the rules of the card, in order: the saved size or the default, within the minimum
/// and the display; kept where it was when it is on screen, centered on the primary display otherwise; maximized as
/// saved. `displays` are the work areas of the displays now connected, the primary one first.
#[must_use]
pub fn placement(saved: Option<&Placement>, displays: &[Rectangle]) -> Placement {
    let primary = displays.first().copied().unwrap_or(Rectangle {
        left: 0.0,
        top: 0.0,
        width: DEFAULT_SIZE.width,
        height: DEFAULT_SIZE.height,
    });
    let usable = saved.filter(|saved| saved.width >= SMALLEST_SAVED.width && saved.height >= SMALLEST_SAVED.height);
    let wanted = usable.map_or(DEFAULT_SIZE, |usable| at_least_minimum(usable.width, usable.height));
    let home = usable.and_then(|usable| {
        let window = Rectangle { left: usable.left, top: usable.top, width: wanted.width, height: wanted.height };
        display_holding(&window, displays)
    });
    let display = home.unwrap_or(primary);
    let width = js_max(MINIMUM_SIZE.width, js_min(wanted.width, display.width));
    let height = js_max(MINIMUM_SIZE.height, js_min(wanted.height, display.height));
    let maximized = usable.is_some_and(|usable| usable.maximized);
    if let (Some(usable), Some(_)) = (usable, home) {
        return Placement { left: usable.left, top: usable.top, width, height, maximized };
    }
    Placement {
        left: display.left + ((display.width - width) / 2.0).floor(),
        top: display.top + ((display.height - height) / 2.0).floor(),
        width,
        height,
        maximized,
    }
}

fn at_least_minimum(width: f64, height: f64) -> Size {
    Size { width: js_max(MINIMUM_SIZE.width, width), height: js_max(MINIMUM_SIZE.height, height) }
}

/// The display the window is on screen on, holding most of it, or none (rule 3).
fn display_holding(window: &Rectangle, displays: &[Rectangle]) -> Option<Rectangle> {
    let mut best = None;
    let mut best_area = -1.0;
    for display in displays {
        if !is_on_screen(window, display) {
            continue;
        }
        let area = overlap(window.left, window.width, display.left, display.width)
            * overlap(window.top, window.height, display.top, display.height);
        if area > best_area {
            best = Some(*display);
            best_area = area;
        }
    }
    best
}

fn is_on_screen(window: &Rectangle, display: &Rectangle) -> bool {
    let width = overlap(window.left, window.width, display.left, display.width);
    let top_bar_inside = window.top >= display.top && window.top + TOP_BAR_HEIGHT <= display.top + display.height;
    width >= VISIBLE_WIDTH && top_bar_inside
}

/// How long two segments of one axis share.
fn overlap(start: f64, length: f64, other_start: f64, other_length: f64) -> f64 {
    js_max(0.0, js_min(start + length, other_start + other_length) - js_max(start, other_start))
}

/// `Math.max` of two numbers: `NaN` when either is.
fn js_max(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() { f64::NAN } else { one.max(other) }
}

/// `Math.min` of two numbers: `NaN` when either is.
fn js_min(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() { f64::NAN } else { one.min(other) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_placement {
        use super::super::*;

        const DISPLAY: Rectangle = Rectangle { left: 0.0, top: 0.0, width: 1920.0, height: 1040.0 };

        fn saved(left: f64, top: f64, width: f64, height: f64) -> Placement {
            Placement { left, top, width, height, maximized: false }
        }

        #[test]
        fn opens_1_280_800_at_320_120_at_the_first_start_on_a_display_of_1_920_1_040() {
            assert_eq!(placement(None, &[DISPLAY]), saved(320.0, 120.0, 1280.0, 800.0));
        }

        #[test]
        fn opens_1_280_728_at_43_0_on_a_display_of_1_366_728() {
            let small = Rectangle { left: 0.0, top: 0.0, width: 1366.0, height: 728.0 };
            assert_eq!(placement(None, &[small]), saved(43.0, 0.0, 1280.0, 728.0));
        }

        #[test]
        fn keeps_a_saved_place_that_is_on_screen() {
            assert_eq!(
                placement(Some(&saved(100.0, 80.0, 1280.0, 800.0)), &[DISPLAY]),
                saved(100.0, 80.0, 1280.0, 800.0)
            );
        }

        #[test]
        fn centers_a_window_closed_on_a_second_display_that_is_gone_with_the_size_it_had() {
            assert_eq!(
                placement(Some(&saved(2100.0, 120.0, 1400.0, 900.0)), &[DISPLAY]),
                saved(260.0, 70.0, 1400.0, 900.0)
            );
        }

        #[test]
        fn centers_a_window_with_only_80_px_of_its_width_on_screen() {
            assert_eq!(
                placement(Some(&saved(-1200.0, 50.0, 1280.0, 800.0)), &[DISPLAY]),
                saved(320.0, 120.0, 1280.0, 800.0)
            );
        }

        #[test]
        fn keeps_a_window_with_100_px_of_its_width_on_screen_where_it_was() {
            assert_eq!(
                placement(Some(&saved(-1180.0, 50.0, 1280.0, 800.0)), &[DISPLAY]),
                saved(-1180.0, 50.0, 1280.0, 800.0)
            );
        }

        #[test]
        fn opens_a_saved_size_larger_than_the_display_as_large_as_its_work_area_maximized_as_saved() {
            let large = Placement { maximized: true, ..saved(2100.0, 120.0, 2400.0, 1300.0) };
            assert_eq!(
                placement(Some(&large), &[DISPLAY]),
                Placement { maximized: true, ..saved(0.0, 0.0, 1920.0, 1040.0) }
            );
        }

        #[test]
        fn gives_the_default_for_a_saved_size_under_400_300() {
            assert_eq!(
                placement(Some(&saved(50.0, 50.0, 300.0, 200.0)), &[DISPLAY]),
                saved(320.0, 120.0, 1280.0, 800.0)
            );
        }

        #[test]
        fn keeps_the_window_on_the_display_that_holds_most_of_it() {
            let second = Rectangle { left: 1920.0, top: 0.0, width: 1920.0, height: 1040.0 };
            assert_eq!(
                placement(Some(&saved(1800.0, 100.0, 1000.0, 700.0)), &[DISPLAY, second]),
                saved(1800.0, 100.0, 1000.0, 700.0)
            );
        }

        #[test]
        fn centers_a_window_whose_top_bar_is_above_the_work_area() {
            assert_eq!(
                placement(Some(&saved(100.0, -20.0, 1280.0, 800.0)), &[DISPLAY]),
                saved(320.0, 120.0, 1280.0, 800.0)
            );
        }

        #[test]
        fn never_makes_the_window_smaller_than_640_400() {
            assert_eq!(placement(Some(&saved(10.0, 10.0, 500.0, 350.0)), &[DISPLAY]), saved(10.0, 10.0, 640.0, 400.0));
        }

        #[test]
        fn gives_the_same_result_for_the_same_inputs() {
            let one = placement(Some(&saved(5.0, 5.0, 900.0, 600.0)), &[DISPLAY]);
            assert_eq!(one, placement(Some(&saved(5.0, 5.0, 900.0, 600.0)), &[DISPLAY]));
        }
    }
}
