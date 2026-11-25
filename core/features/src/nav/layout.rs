//! Ported from `src/features/nav/layout.ts`
//! Feature: nav.layout. How the islands share the window: the width of each from the width of the window, so that the
//! main island always has room to work in. The remembered widths and the user's choices are inputs only: widening the
//! window gives everything back.

use datardo_shared::json::serialize_js_number;
use serde::{Deserialize, Serialize};

/// The rail's width at the left of the window, in px (`nav.rail`, Datardo's choice).
pub const RAIL_WIDTH: f64 = 48.0;
/// The gap between two islands, in px (`nav.resize`, Datardo's choice).
pub const GAP_WIDTH: f64 = 8.0;
/// What the window keeps free at its right, in px.
pub const RIGHT_MARGIN: f64 = 8.0;
/// The narrowest the main island is ever left, in px (Datardo's choice).
pub const MAIN_MINIMUM: f64 = 480.0;
/// The narrowest the explorer can be, in px (Datardo's choice).
pub const EXPLORER_MINIMUM: f64 = 200.0;
/// The narrowest the inspector island can be, in px (Datardo's choice).
pub const INSPECTOR_MINIMUM: f64 = 240.0;

/// One of the two islands as the layout receives it: whether it is wanted, and its remembered width.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct WantedIsland {
    /// Whether it is wanted.
    pub wanted: bool,
    /// Its remembered width.
    pub width: f64,
}

/// One of the two islands as the layout gives it.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct PlacedIsland {
    /// Whether it is shown.
    pub shown: bool,
    /// Its width.
    #[serde(serialize_with = "serialize_js_number")]
    pub width: f64,
}

/// How the window is shared.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Layout {
    /// The explorer.
    pub explorer: PlacedIsland,
    /// The inspector island.
    pub inspector: PlacedIsland,
    /// The width of the main island.
    #[serde(serialize_with = "serialize_js_number")]
    pub main: f64,
}

/// The widths of one line of the rules: `None` for an island that is not shown.
type Widths = (Option<f64>, Option<f64>);

/// The width of the main island when the explorer and the inspector island take these widths.
fn main_width(window_width: f64, (explorer, inspector): Widths) -> f64 {
    let taken = |width: Option<f64>| width.map_or(0.0, |width| width + GAP_WIDTH);
    window_width - RAIL_WIDTH - RIGHT_MARGIN - taken(explorer) - taken(inspector)
}

/// A width narrowed by what is missing, down to its minimum.
fn narrowed(width: Option<f64>, minimum: f64, missing: f64) -> Option<f64> {
    width.map(|width| width.min(minimum).max(width - missing.max(0.0)))
}

/// The width of each island and of the main island, by the first of the rules of the card that fits.
#[must_use]
pub fn layout(window_width: f64, explorer: WantedIsland, inspector: WantedIsland) -> Layout {
    let wanted_explorer = explorer.wanted.then_some(explorer.width);
    let wanted_inspector = inspector.wanted.then_some(inspector.width);
    let missing = |widths: Widths| MAIN_MINIMUM - main_width(window_width, widths);
    let lines: [&dyn Fn() -> Widths; 4] = [
        &|| (wanted_explorer, wanted_inspector),
        &|| {
            (
                wanted_explorer,
                narrowed(wanted_inspector, INSPECTOR_MINIMUM, missing((wanted_explorer, wanted_inspector))),
            )
        },
        &|| {
            let at_minimum = wanted_inspector.map(|width| width.min(INSPECTOR_MINIMUM));
            (narrowed(wanted_explorer, EXPLORER_MINIMUM, missing((wanted_explorer, at_minimum))), at_minimum)
        },
        &|| (narrowed(wanted_explorer, EXPLORER_MINIMUM, missing((wanted_explorer, None))), None),
    ];
    lines.iter().map(|line| line()).find(|widths| main_width(window_width, *widths) >= MAIN_MINIMUM).map_or_else(
        || placed(window_width, (None, None), explorer, inspector),
        |widths| placed(window_width, widths, explorer, inspector),
    )
}

fn placed(window_width: f64, widths: Widths, explorer: WantedIsland, inspector: WantedIsland) -> Layout {
    let (explorer_width, inspector_width) = widths;
    Layout {
        explorer: PlacedIsland { shown: explorer_width.is_some(), width: explorer_width.unwrap_or(explorer.width) },
        inspector: PlacedIsland { shown: inspector_width.is_some(), width: inspector_width.unwrap_or(inspector.width) },
        main: main_width(window_width, widths),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn both(window_width: f64) -> Layout {
        layout(window_width, WantedIsland { wanted: true, width: 280.0 }, WantedIsland { wanted: true, width: 360.0 })
    }

    fn shown(width: f64) -> PlacedIsland {
        PlacedIsland { shown: true, width }
    }

    mod nav_layout {
        use super::*;

        #[test]
        fn in_a_window_shows_the_explorer_the_inspector_and_the_main_island() {
            for (window, explorer, inspector, main) in
                [(1280.0, 280.0, 360.0, 568.0), (1100.0, 280.0, 268.0, 480.0), (1000.0, 208.0, 240.0, 480.0)]
            {
                assert_eq!(both(window), Layout { explorer: shown(explorer), inspector: shown(inspector), main });
            }
        }

        #[test]
        fn at_900_px_hides_the_inspector_island_and_gives_the_explorer_its_280_px_back() {
            let result = both(900.0);
            assert!(!result.inspector.shown);
            assert_eq!(result.explorer, shown(280.0));
            assert_eq!(result.main, 556.0);
        }

        #[test]
        fn at_700_px_hides_both() {
            let result = both(700.0);
            assert_eq!((result.explorer.shown, result.inspector.shown, result.main), (false, false, 644.0));
        }

        #[test]
        fn at_640_px_the_minimum_shows_only_the_rail_and_the_main_island_584_px_wide() {
            let result = both(640.0);
            assert_eq!((result.explorer.shown, result.inspector.shown, result.main), (false, false, 584.0));
        }

        #[test]
        fn leaves_out_an_island_that_is_not_wanted() {
            let no_inspector = layout(
                900.0,
                WantedIsland { wanted: true, width: 280.0 },
                WantedIsland { wanted: false, width: 360.0 },
            );
            assert_eq!(
                (no_inspector.explorer, no_inspector.inspector.shown, no_inspector.main),
                (shown(280.0), false, 556.0)
            );
            let no_explorer = layout(
                1000.0,
                WantedIsland { wanted: false, width: 280.0 },
                WantedIsland { wanted: true, width: 360.0 },
            );
            assert_eq!(
                (no_explorer.explorer.shown, no_explorer.inspector, no_explorer.main),
                (false, shown(360.0), 576.0)
            );
        }

        #[test]
        fn gives_everything_back_when_the_window_is_wider_again_without_the_user_doing_anything() {
            let _ = both(900.0);
            assert_eq!(both(1280.0), Layout { explorer: shown(280.0), inspector: shown(360.0), main: 568.0 });
        }

        #[test]
        fn never_changes_the_remembered_widths_they_stay_280_and_360_px() {
            for width in [640.0, 700.0, 900.0, 1000.0, 1100.0] {
                let result = both(width);
                if !result.explorer.shown {
                    assert_eq!(result.explorer.width, 280.0);
                }
                if !result.inspector.shown {
                    assert_eq!(result.inspector.width, 360.0);
                }
            }
        }

        #[test]
        fn leaves_the_main_island_at_least_480_px_in_every_window_of_640_px_or_more() {
            for width in (640..=2000).step_by(7) {
                assert!(both(f64::from(width)).main >= 480.0, "{width}");
            }
        }
    }
}
