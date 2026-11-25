//! The part of the app's state that Go to and Home share (palette.md, home.md): the recent places, kept across starts
//! (`palette.recent`); how many times the main process asked the window to open Go to (the menu bar on macOS); and
//! what Home remembers across starts: the engine chosen in its filter (`home.filter`) and the folders collapsed
//! (`home.connections`). The text of the filter and of Go to is the window's own state. Ported from
//! `src/shared/state/palette.ts`.

use super::tabs::TabShows;
use crate::json::serialize_js_number;
use serde::{Deserialize, Serialize};

/// A recent place: what a tab of a connection showed when it was last made active, and when. Names only, no text.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RecentPlace {
    /// What the tab showed.
    pub shows: TabShows,
    /// The section it showed, for a page that has several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// When it was last made active, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
}

/// The engines of the filter of Home: **All**, **MongoDB**, **Redis**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum EngineChoice {
    All,
    Mongodb,
    Redis,
}

/// What Home remembers across starts.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct HomeChoices {
    /// The engine of the filter.
    pub engine: EngineChoice,
    /// The folders whose group is collapsed, by name.
    pub collapsed: Vec<String>,
}

/// What a `home-changed` event sets (`Partial<HomeChoices>`).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct HomeChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<EngineChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<Vec<String>>,
}

/// What the main process asked of Go to: open it, with a prefix typed (`>`, `=`), for the menu bar on macOS.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct GoToAsk {
    /// How many times it was asked.
    pub count: u64,
    /// The prefix typed.
    pub prefix: String,
}

/// This part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteState {
    /// Whether the recent places and Home's choices were read from the data folder.
    pub loaded: bool,
    /// Most recent first.
    pub recent: Vec<RecentPlace>,
    /// What Home remembers.
    pub home: HomeChoices,
    /// What the main process asked of Go to.
    pub go_to_asked: GoToAsk,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum PaletteEvent {
    /// The recent places and Home's choices were read.
    Loaded {
        /// The recent places.
        recent: Vec<RecentPlace>,
        /// Home's choices.
        home: HomeChoices,
    },
    /// The recent places changed.
    RecentChanged {
        /// The recent places.
        recent: Vec<RecentPlace>,
    },
    /// Home's choices changed.
    HomeChanged {
        /// What changed.
        home: HomeChange,
    },
    /// Go to was asked to open.
    GoToAsked {
        /// The prefix typed.
        prefix: String,
    },
}

/// Nothing read yet: no recent place, every engine, no folder collapsed.
#[must_use]
pub fn initial_palette_state() -> PaletteState {
    PaletteState {
        loaded: false,
        recent: Vec::new(),
        home: HomeChoices { engine: EngineChoice::All, collapsed: Vec::new() },
        go_to_asked: GoToAsk { count: 0, prefix: String::new() },
    }
}

impl Default for PaletteState {
    fn default() -> Self {
        initial_palette_state()
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_palette(state: PaletteState, event: &PaletteEvent) -> PaletteState {
    match event {
        PaletteEvent::Loaded { recent, home } => {
            PaletteState { loaded: true, recent: recent.clone(), home: home.clone(), ..state }
        }
        PaletteEvent::RecentChanged { recent } => PaletteState { recent: recent.clone(), ..state },
        PaletteEvent::HomeChanged { home } => {
            let home = home.clone();
            PaletteState {
                home: HomeChoices {
                    engine: home.engine.unwrap_or(state.home.engine),
                    collapsed: home.collapsed.unwrap_or(state.home.collapsed),
                },
                ..state
            }
        }
        PaletteEvent::GoToAsked { prefix } => PaletteState {
            go_to_asked: GoToAsk { count: state.go_to_asked.count + 1, prefix: prefix.clone() },
            ..state
        },
    }
}
