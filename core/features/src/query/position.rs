//! Ported from `src/features/query/position.ts`
//! Feature: query.position
//!
//! Whether the query of a collection tab (the filter with its buttons, the builder, the sort, the projection, skip and
//! limit, or the stages of a pipeline) sits above the table or in the query pane at its right, and how wide that pane
//! is. One place and one width for every collection tab: the place is the setting `datardo.query.position`, the width
//! is kept in `window.json` with the widths of the islands. The pane takes its room from the table only, never from
//! another island (D71): when the table would be left less than 360 px, the query is above for the moment.

use super::text;
use crate::javascript::math_round;
use crate::settings::change::WRITE_SETTING_ACTION;
use crate::settings::read::setting;
use crate::settings::types::SettingValue;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, args_of, run,
};
use datardo_shared::json::{Json, js_number, serialize_js_number};
use datardo_shared::state::AppState;
use datardo_shared::state::nav::DEFAULT_QUERY_PANE_WIDTH;
use datardo_shared::state::settings::SettingsState;
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Where the query is put: above the table, or at its right.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryPosition {
    /// Above the table.
    Top,
    /// At its right.
    Right,
}

impl QueryPosition {
    /// The place as it is written: `top`, `right`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Right => "right",
        }
    }

    /// The place a text names, if it names one.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        match text {
            "top" => Some(Self::Top),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}

/// The narrowest the query pane is, in px (Mongoster's).
pub const QUERY_PANE_MINIMUM: f64 = 260.0;
/// The widest the query pane is, in px (Mongoster's).
pub const QUERY_PANE_MAXIMUM: f64 = 900.0;
/// The width of the query pane before the user changes it, in px (Mongoster's).
pub const QUERY_PANE_DEFAULT: f64 = DEFAULT_QUERY_PANE_WIDTH;
/// The splitter between the table and the query pane, in px (Datardo's choice, as the gaps between islands).
pub const SPLITTER_WIDTH: f64 = 8.0;
/// What the table keeps at least beside the query pane, in px (Mongoster's).
pub const RESULTS_MINIMUM: f64 = 360.0;
/// How far `Left` and `Right` move the splitter, in px (Mongoster's).
pub const KEY_STEP_PLAIN: f64 = 20.0;
/// How far `Shift+Left` and `Shift+Right` move the splitter, in px (Mongoster's).
pub const KEY_STEP_SHIFT: f64 = 60.0;

/// The setting that keeps the place.
pub const POSITION_SETTING: &str = "datardo.query.position";

/// The sections of a collection tab that have the query bar, so the toggle (`None` is Documents).
const SECTIONS_WITH_QUERY: [&str; 3] = ["documents", "schema", "chart"];

/// The place chosen: the setting, read as `top` when it is neither `top` nor `right` (`settings.read`).
#[must_use]
pub fn query_position(settings: &SettingsState) -> QueryPosition {
    match setting(settings, POSITION_SETTING) {
        Ok(SettingValue::Text(text)) => QueryPosition::of(&text).unwrap_or(QueryPosition::Top),
        _ => QueryPosition::Top,
    }
}

/// A width within 260 and 900 px; one that is not a finite number counts as 380 px.
#[must_use]
pub fn pane_width(width: f64) -> f64 {
    if width.is_finite() {
        math_round(QUERY_PANE_MAXIMUM.min(QUERY_PANE_MINIMUM.max(width)))
    } else {
        QUERY_PANE_DEFAULT
    }
}

/// The widest the pane can be in a main island `main_width` px wide: what leaves the table 360 px, within the limits.
#[must_use]
pub fn widest_pane(main_width: f64) -> f64 {
    QUERY_PANE_MINIMUM.max(QUERY_PANE_MAXIMUM.min(main_width - SPLITTER_WIDTH - RESULTS_MINIMUM))
}

/// Where the query is drawn, how wide its pane is, and what the toggle says.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct QueryPlace {
    /// The query is in the pane at the right of the table; otherwise above it.
    pub side: bool,
    /// The width of the pane, in px, when it is shown.
    #[serde(serialize_with = "serialize_js_number")]
    pub width: f64,
    /// The toggle is pressed: the place chosen is the right, shown or not.
    pub pressed: bool,
    /// The toggle's tooltip, which is also its name for a screen reader.
    pub tip: String,
}

/// Where the query is drawn, from the place chosen, the width of the main island and the width remembered: with
/// `right` the pane is as wide as remembered but leaves the table 360 px; under 260 px the query is above for the
/// moment, with the toggle pressed and a tooltip that says why. The remembered width is not changed by this.
#[must_use]
pub fn query_place(position: QueryPosition, main_width: f64, remembered: f64) -> QueryPlace {
    let wanted = pane_width(remembered);
    if position == QueryPosition::Top {
        return QueryPlace { side: false, width: wanted, pressed: false, tip: text::position::TO_RIGHT.to_owned() };
    }
    let width = wanted.min(main_width - SPLITTER_WIDTH - RESULTS_MINIMUM);
    if width >= QUERY_PANE_MINIMUM {
        QueryPlace { side: true, width, pressed: true, tip: text::position::TO_TOP.to_owned() }
    } else {
        QueryPlace { side: false, width: wanted, pressed: true, tip: text::position::TOO_NARROW.to_owned() }
    }
}

/// The width a drag of the splitter gives: stopped at 260 px, at 900 px and at the width that leaves the table 360 px.
#[must_use]
pub fn dragged_width(width: f64, main_width: f64) -> f64 {
    math_round(widest_pane(main_width).min(QUERY_PANE_MINIMUM.max(width)))
}

/// The width a key gives the splitter that has the focus, or `None` for a key that does not move it: `Left` widens the
/// pane by 20 px and `Right` narrows it, by 60 px with `Shift`; `Home` gives the minimum, `End` the widest the main
/// island allows, `Enter` the default.
#[must_use]
pub fn keyed_width(key: &str, shift: bool, width: f64, main_width: f64) -> Option<f64> {
    let step = if shift { KEY_STEP_SHIFT } else { KEY_STEP_PLAIN };
    match key {
        "ArrowLeft" => Some(dragged_width(width + step, main_width)),
        "ArrowRight" => Some(dragged_width(width - step, main_width)),
        "Home" => Some(QUERY_PANE_MINIMUM),
        "End" => Some(widest_pane(main_width)),
        "Enter" => Some(dragged_width(QUERY_PANE_DEFAULT, main_width)),
        _ => None,
    }
}

/// Whether the active tab is a collection tab showing a section with the query bar.
fn shows_query_bar(state: &AppState) -> bool {
    active_tab_of(&state.tabs).is_some_and(|active| {
        matches!(active.shows, TabShows::Collection { .. })
            && SECTIONS_WITH_QUERY.contains(&active.section.as_deref().unwrap_or("documents"))
    })
}

/// Whether Go to offers `query.position:right` (while the query is above) or `query.position:top` (while it is at the
/// right): on a collection tab that shows a section with the query bar.
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> bool {
    let position = query_position(&state.settings);
    let wanted = if id == "query.position:right" { QueryPosition::Right } else { QueryPosition::Top };
    shows_query_bar(state) && position != wanted
}

fn step(step_text: String, action: &str, args: Json) -> Step {
    Step::App(AppStep { text: step_text, on_failure: None, group: None, action: action.to_owned(), args })
}

fn position_plan(title: &str, steps: Vec<Step>) -> Plan {
    Plan {
        title: title.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::position::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after: Vec::new(),
    }
}

/// What the feature was started with: a place (the variant of its command, or `{ position }`), or `{ width }`.
struct StartedWith {
    position: Option<QueryPosition>,
    width: Option<f64>,
}

fn started_with(answers: &Answers) -> StartedWith {
    match args_of(answers) {
        Json::String(text) => StartedWith { position: QueryPosition::of(text), width: None },
        Json::Object(record) => StartedWith {
            position: record.get("position").and_then(Json::as_str).and_then(QueryPosition::of),
            width: record.get("width").and_then(Json::as_f64).filter(|width| width.is_finite()),
        },
        _ => StartedWith { position: None, width: None },
    }
}

/// Feature: query.position
///
/// One app step: for the toggle and Go to, `set datardo.query.position to right` (or `top`, which removes the setting
/// from `settings.json`, since it is the default), the step `settings.change` writes; for the splitter,
/// `set the width of the query pane to 420 px`. Nothing is written to a deployment, nothing runs.
///
/// # Errors
/// None: it always plans.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let asked = started_with(answers);
    if let Some(position) = asked.position {
        let title = if position == QueryPosition::Right { text::position::TO_RIGHT } else { text::position::TO_TOP };
        let value = if position == QueryPosition::Top { Json::Null } else { json!(position.as_str()) };
        let write = step(
            text::position::set_position(position.as_str()),
            WRITE_SETTING_ACTION,
            json!({ "name": POSITION_SETTING, "value": value }),
        );
        return Ok(run(position_plan(title, vec![write])));
    }
    if let Some(width) = asked.width {
        let width = pane_width(width);
        let resize = step(text::position::set_width(width), "nav.set-widths", json!({ "queryPane": js_number(width) }));
        return Ok(run(position_plan(text::position::RESIZE, vec![resize])));
    }
    Ok(run(position_plan(text::position::RESIZE, Vec::new())))
}

/// Feature: query.position.
pub const POSITION: OperationFeature = OperationFeature { id: "query.position", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod query_position {
        use super::super::*;
        use crate::nav::layout::{WantedIsland, layout};
        use crate::query::commands::commands;
        use crate::query::testing::context_of;
        use datardo_shared::feature::{Danger, first_answers};
        use datardo_shared::ids::{ConnectionId, TabId};
        use datardo_shared::json::to_json;
        use datardo_shared::state::Record;
        use datardo_shared::state::initial_state;
        use datardo_shared::state::tabs::Tab;
        use std::sync::Arc;

        fn state_with_settings(stored: &[(&str, &str)]) -> AppState {
            let mut state = initial_state();
            state.settings.stored =
                stored.iter().fold(Record::new(), |record, (name, value)| record.with(*name, json!(value)));
            state
        }

        fn planned(args: Json) -> Outcome {
            plan(&context_of("query.position"), &first_answers(args)).unwrap()
        }

        fn steps_of(outcome: &Outcome) -> Vec<Json> {
            match outcome {
                Outcome::Run { plan } => plan.steps.iter().map(to_json).collect(),
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        /// The app's state with the place stored and a collection tab of `shop.orders` active, showing `section`.
        fn on_collection_tab(stored: &[(&str, &str)], section: Option<&str>) -> AppState {
            let mut state = state_with_settings(stored);
            let tab = Tab {
                id: TabId::from("t1"),
                shows: TabShows::Collection {
                    connection: ConnectionId::from("c-local"),
                    database: "shop".to_owned(),
                    collection: "orders".to_owned(),
                    view: None,
                },
                section: section.map(str::to_owned),
                memory: None,
                last_active: 0.0,
                loaded: true,
                unsaved: None,
                draft: None,
            };
            state.tabs.active = Some(tab.id.clone());
            state.tabs.tabs = vec![tab];
            state
        }

        fn shown_place(main: f64, chosen: QueryPosition, remembered: f64) -> Json {
            let shown = query_place(chosen, main, remembered);
            if shown.side { json!([shown.width, main - 8.0 - shown.width]) } else { json!("above") }
        }

        #[test]
        fn shows_the_query_above_with_nothing_stored_the_toggle_not_pressed_with_the_tooltip_to_put_it_at_the_right() {
            assert_eq!(query_position(&state_with_settings(&[]).settings), QueryPosition::Top);
            assert_eq!(
                to_json(&query_place(QueryPosition::Top, 1_000.0, 380.0)),
                json!({ "side": false, "width": 380, "pressed": false, "tip": "Query at the right of the results" })
            );
        }

        #[test]
        fn puts_the_query_at_the_right_in_one_step_that_writes_datardo_query_position_pressed_with_the_tooltip_to_put_it_above()
         {
            assert_eq!(
                steps_of(&planned(json!({ "position": "right" }))),
                [json!({
                    "kind": "app",
                    "text": "set datardo.query.position to right",
                    "action": "settings.write",
                    "args": { "name": "datardo.query.position", "value": "right" },
                })]
            );
            let shown = query_place(QueryPosition::Right, 1_920.0 - 48.0 - 8.0 - 288.0 - 368.0, 380.0);
            assert_eq!(
                (shown.side, shown.width, shown.pressed, shown.tip.as_str()),
                (true, 380.0, true, "Query above the results")
            );
        }

        #[test]
        fn puts_the_query_above_again_which_removes_the_setting_from_settings_json() {
            let steps = steps_of(&planned(json!({ "position": "top" })));
            assert_eq!(steps[0]["text"], json!("set datardo.query.position to top"));
            assert_eq!(steps[0]["args"], json!({ "name": "datardo.query.position", "value": null }));
        }

        #[test]
        fn is_started_the_same_from_go_to_whose_commands_are_offered_on_a_collection_tab_with_the_query_bar() {
            assert_eq!(steps_of(&planned(json!("right")))[0]["text"], json!("set datardo.query.position to right"));
            let titles: Vec<String> = commands()
                .into_iter()
                .filter(|each| each.id.starts_with("query.position"))
                .map(|each| each.title)
                .collect();
            assert_eq!(titles, ["Query at the right of the results", "Query above the results"]);
            let above = on_collection_tab(&[], None);
            assert_eq!(
                [is_offered(&above, "query.position:right"), is_offered(&above, "query.position:top")],
                [true, false]
            );
            let right = on_collection_tab(&[("datardo.query.position", "right")], Some("schema"));
            assert_eq!(
                [is_offered(&right, "query.position:right"), is_offered(&right, "query.position:top")],
                [false, true]
            );
            assert!(!is_offered(&on_collection_tab(&[], Some("indexes")), "query.position:right"));
            assert!(!is_offered(&state_with_settings(&[]), "query.position:right"));
        }

        #[test]
        fn gives_each_worked_example_its_place_and_widths() {
            assert_eq!(shown_place(1_000.0, QueryPosition::Right, 380.0), json!([380.0, 612.0]));
            assert_eq!(shown_place(700.0, QueryPosition::Right, 380.0), json!([332.0, 360.0]));
            assert_eq!(shown_place(628.0, QueryPosition::Right, 380.0), json!([260.0, 360.0]));
            assert_eq!(shown_place(627.0, QueryPosition::Right, 380.0), json!("above"));
            assert_eq!(shown_place(1_000.0, QueryPosition::Right, 900.0), json!([632.0, 360.0]));
            assert_eq!(shown_place(1_000.0, QueryPosition::Top, 500.0), json!("above"));
            let shown = layout(
                1_280.0,
                WantedIsland { wanted: true, width: 280.0 },
                WantedIsland { wanted: true, width: 360.0 },
            );
            assert_eq!(shown.main, 568.0);
            assert_eq!(shown_place(shown.main, QueryPosition::Right, 380.0), json!("above"));
            let hidden = layout(
                1_280.0,
                WantedIsland { wanted: false, width: 280.0 },
                WantedIsland { wanted: true, width: 360.0 },
            );
            assert_eq!(hidden.main, 856.0);
            assert_eq!(shown_place(hidden.main, QueryPosition::Right, 380.0), json!([380.0, 468.0]));
        }

        #[test]
        fn keeps_the_toggle_pressed_and_says_why_while_the_tab_is_too_narrow_and_remembers_the_width() {
            assert_eq!(
                to_json(&query_place(QueryPosition::Right, 568.0, 380.0)),
                json!({
                    "side": false,
                    "width": 380,
                    "pressed": true,
                    "tip": "Query at the right of the results: the tab is too narrow, so it is above them for now",
                })
            );
        }

        #[test]
        fn resizes_the_pane_with_the_splitter_a_drag_the_keys_a_double_click_within_the_limits() {
            let main = 1_000.0;
            let dragged = dragged_width(380.0 + 40.0, main);
            assert_eq!(dragged, 420.0);
            assert_eq!(
                steps_of(&planned(json!({ "width": dragged }))),
                [json!({
                    "kind": "app",
                    "text": "set the width of the query pane to 420 px",
                    "action": "nav.set-widths",
                    "args": { "queryPane": 420 },
                })]
            );
            assert_eq!(keyed_width("ArrowLeft", false, 420.0, main), Some(440.0));
            assert_eq!(keyed_width("ArrowRight", true, 440.0, main), Some(380.0));
            assert_eq!(keyed_width("Home", false, 380.0, main), Some(260.0));
            assert_eq!(keyed_width("Enter", false, 260.0, main), Some(380.0));
            assert_eq!(QUERY_PANE_DEFAULT, 380.0);
            assert_eq!(keyed_width("End", false, 380.0, main), Some(632.0));
            assert_eq!(keyed_width("a", false, 380.0, main), None);
            assert_eq!([dragged_width(100.0, main), dragged_width(2_000.0, 2_000.0)], [260.0, 900.0]);
        }

        // `keeps the width in window.json, read back after a restart` tests `src/main/nav`, ported with the app.

        #[test]
        fn reads_a_stored_place_other_than_top_or_right_as_top_and_a_stored_width_that_is_not_one_as_380_px() {
            let left = state_with_settings(&[("datardo.query.position", "left")]);
            assert_eq!(query_position(&left.settings), QueryPosition::Top);
            // `queryPaneWidthOf` of `src/main/nav` reads the stored width with `paneWidth`.
            assert_eq!(
                [pane_width(f64::NAN), pane_width(100.0), pane_width(2_000.0), pane_width(420.4)],
                [380.0, 260.0, 900.0, 420.0]
            );
        }

        #[test]
        fn writes_nothing_to_a_deployment_and_records_nothing_through_a_read_only_connection_too() {
            let context = Context { state: Arc::new(state_with_settings(&[])), ..context_of("query.position") };
            let Outcome::Run { plan } = plan(&context, &first_answers(json!({ "position": "right" }))).unwrap() else {
                panic!("Expected a plan.");
            };
            assert_eq!(plan.danger, Danger::None);
            assert!(!plan.publishes);
            let kinds: Vec<Json> = plan.steps.iter().map(|step| to_json(step)["kind"].clone()).collect();
            assert_eq!(kinds, [json!("app")]);
        }
    }
}
