//! Ported from `src/features/relation/diagram.ts`
//! Feature: relation.diagram
//!
//! The Relationship diagram page of a database: the collections as boxes with their fields and types, the references
//! as arrows, and the list of the relations, which the window draws. [`plan`] is what the tree island, the inspector
//! island and Go to start: the tab `Diagram: shop`, made active when it is open, with the box of the collection it was
//! started on selected. The zoom's bounds are here too.

use super::model::args::{ArgsRecord, DatabasePlace, database_place_of};
use super::model::page::{SAMPLE_ACTION, diagram_choices, diagram_of};
use super::read::DIAGRAM_SAMPLES;
use super::text;
use crate::nav::types::{app_plan, app_step, start_args};
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, Undo, run};
use datardo_shared::js::{math_max, math_min};
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::{TabMemory, TabShows, active_tab_of};
use datardo_shared::target::Target;
use serde_json::json;

/// The page's name in a tab.
pub const DIAGRAM_PAGE: &str = "diagram";

/// The smallest and largest scale.
pub mod scale_bounds {
    /// The smallest scale.
    pub const LEAST: f64 = 0.15;
    /// The largest scale.
    pub const MOST: f64 = 3.0;
}

/// What **+** and **−** multiply the scale by.
pub mod zoom_steps {
    /// **+**.
    pub const IN: f64 = 1.25;
    /// **−**.
    pub const OUT: f64 = 0.8;
}

/// The margin **Fit** leaves around the drawing, in pixels.
pub const FIT_MARGIN: f64 = 40.0;

/// The app action that selects a box of an open diagram and brings it into view.
pub const SELECT_BOX_ACTION: &str = "relation.select-box";

/// A width and a height, in pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Size {
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// The scale after **+**, **−** or the wheel, kept between 15% and 300%.
#[must_use]
pub fn zoomed(scale: f64, factor: f64) -> f64 {
    math_min(scale_bounds::MOST, math_max(scale_bounds::LEAST, scale * factor))
}

/// The scale of **Fit**: every box with a margin of 40 pixels, never above 100%.
#[must_use]
pub fn fit_scale(drawn: Size, page: Size) -> f64 {
    if drawn.width <= 0.0 || drawn.height <= 0.0 {
        return 1.0;
    }
    let fits = math_min((page.width - 2.0 * FIT_MARGIN) / drawn.width, (page.height - 2.0 * FIT_MARGIN) / drawn.height);
    math_min(1.0, math_max(scale_bounds::LEAST, fits))
}

fn place_of_start(context: &Context, args: &ArgsRecord) -> Option<DatabasePlace> {
    if let Some(named) = database_place_of(context, args) {
        return Some(named);
    }
    match &active_tab_of(&context.state.tabs)?.shows {
        TabShows::Collection { connection, database, .. } => {
            Some(DatabasePlace { connection: connection.clone(), database: database.clone() })
        }
        TabShows::Page { connection, database: Some(database), .. } => {
            Some(DatabasePlace { connection: connection.clone(), database: database.clone() })
        }
        _ => None,
    }
}

/// What the tab of the diagram of a database shows.
#[must_use]
pub fn diagram_shows(place: &DatabasePlace) -> TabShows {
    TabShows::Page {
        connection: place.connection.clone(),
        title: text::diagram::title(&place.database),
        page: DIAGRAM_PAGE.to_owned(),
        database: Some(place.database.clone()),
        of: None,
    }
}

/// What the page itself starts: `{ tab, sample }`, the sample of its collections (when it opens, **Sample**,
/// **Refresh**); `{ choices }`, its options kept with the tab once they settle.
#[allow(clippy::cast_precision_loss)]
fn page_plan(context: &Context, place: &DatabasePlace, args: &ArgsRecord) -> Option<Outcome> {
    let asked = args.get("sample").and_then(Json::as_f64);
    let size = DIAGRAM_SAMPLES.into_iter().find(|each| asked == Some(*each as f64));
    if let (Some(Json::String(tab)), Some(size)) = (args.get("tab"), size) {
        let sample = json!({ "tab": tab, "connection": place.connection, "database": place.database, "size": size });
        let step = app_step(&text::diagram::sample_step(&place.database, size as f64), SAMPLE_ACTION, sample);
        let mut plan = app_plan(text::diagram::PAGE, vec![step], Vec::new());
        plan.undo = Undo::Cannot { cannot: text::diagram::NOTHING_WRITTEN.to_owned() };
        return Some(run(plan));
    }
    if let Some(choices @ (Json::Object(_) | Json::Array(_))) = args.get("choices") {
        let memory = TabMemory { choices: Some(diagram_choices(&diagram_of(choices))), ..TabMemory::default() };
        return Some(plan_of(
            &context.state,
            &OpenRequest {
                shows: diagram_shows(place),
                background: false,
                section: None,
                memory: Some(memory),
                draft: None,
            },
        ));
    }
    None
}

/// Feature: relation.diagram — the tab of the database named by `args` (`{ connection, database, collection? }`), by
/// the target or by the active tab; with a collection, its box is selected and brought into view.
///
/// # Errors
/// None: every start has a plan, empty when there is no MongoDB database to draw.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let place = place_of_start(context, &args);
    let Some(place) = place.filter(|place| {
        saved_connection(&context.state.connections, &place.connection)
            .is_some_and(|connection| connection.saved.engine == EngineName::Mongodb)
    }) else {
        return Ok(run(app_plan(text::diagram::PAGE, Vec::new(), Vec::new())));
    };
    if let Some(page) = page_plan(context, &place, &args) {
        return Ok(page);
    }
    let opened = plan_of(
        &context.state,
        &OpenRequest { shows: diagram_shows(&place), background: false, section: None, memory: None, draft: None },
    );
    let collection = match (args.get("collection"), &context.target) {
        (Some(Json::String(collection)), _) | (_, Target::Collection { collection, .. }) => Some(collection.clone()),
        _ => None,
    };
    let (Outcome::Run { mut plan }, Some(collection)) = (opened.clone(), collection) else {
        return Ok(opened);
    };
    let select = json!({ "connection": place.connection, "database": place.database, "collection": collection });
    plan.steps.push(app_step(&text::diagram::select_step(&collection, &place.database), SELECT_BOX_ACTION, select));
    Ok(Outcome::Run { plan })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "relation.diagram", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::testing::{mongo_connection, redis_connection, state_with};
    use crate::relation::testing::plan_of as plan_of_outcome;
    use datardo_shared::feature::{Platform, StartedBy, Step, first_answers};
    use datardo_shared::ids::{ConnectionId, FeatureId, TabId};
    use datardo_shared::json::to_json;
    use datardo_shared::state::AppState;
    use datardo_shared::state::tabs::Tab;
    use datardo_shared::zone::LocalZone;
    use std::sync::Arc;

    fn local_id() -> ConnectionId {
        ConnectionId::from("c-local")
    }

    fn shop() -> Target {
        Target::Database { connection: local_id(), database: "shop".to_owned() }
    }

    fn context_of(state: AppState, target: Target) -> Context {
        Context {
            feature: FeatureId::from("relation.diagram"),
            now: 1_763_400_000_000.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target,
            state: Arc::new(state),
            zone: LocalZone::UTC,
        }
    }

    /// `contextOn` of `test/unit/relation/context.ts`: the state with Local.
    fn context_on(target: Target) -> Context {
        context_of(state_with(vec![mongo_connection(json!({}))], &[]), target)
    }

    fn with_diagram_tab() -> AppState {
        let mut base = state_with(vec![mongo_connection(json!({}))], &[]);
        let shows = diagram_shows(&DatabasePlace { connection: local_id(), database: "shop".to_owned() });
        let tab = Tab {
            id: TabId::from("t-diagram"),
            shows,
            section: None,
            memory: None,
            last_active: 0.0,
            loaded: true,
            unsaved: None,
            draft: None,
        };
        base.tabs.active = Some(tab.id.clone());
        base.tabs.tabs = vec![tab];
        base
    }

    fn started(args: Json) -> Answers {
        first_answers(args)
    }

    fn app_action(step: &Step) -> Option<&str> {
        match step {
            Step::App(step) => Some(step.action.as_str()),
            _ => None,
        }
    }

    mod relation_diagram {
        use super::*;

        #[test]
        fn opens_one_tab_titled_diagram_shop() {
            let opened = plan_of_outcome(plan(&context_on(shop()), &Answers::new()).unwrap());
            assert_eq!(opened.steps.len(), 1);
            assert_eq!(app_action(&opened.steps[0]), Some("tab.open"));
            assert!(datardo_shared::js::json_text(&to_json(&opened.steps[0])).contains("\"title\":\"Diagram: shop\""));
        }

        #[test]
        fn makes_the_open_tab_active_from_the_collection_orders_with_its_box_selected() {
            let target = Target::Collection {
                connection: local_id(),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            };
            let context = context_of(with_diagram_tab(), target);
            let opened = plan_of_outcome(plan(&context, &Answers::new()).unwrap());
            let actions: Vec<_> = opened.steps.iter().map(app_action).collect();
            assert_eq!(actions, [Some("tab.activate"), Some(SELECT_BOX_ACTION)]);
            let step = to_json(&opened.steps[1]);
            assert_eq!(step["text"], json!("select orders in the diagram of shop"));
            assert_eq!(step["args"], json!({ "connection": "c-local", "database": "shop", "collection": "orders" }));
        }

        #[test]
        fn is_not_offered_without_a_mongodb_database() {
            let redis = redis_connection(json!({}));
            let target = Target::Database { connection: redis.saved.id.clone(), database: "0".to_owned() };
            let context = context_of(state_with(vec![redis], &[]), target);
            assert!(plan_of_outcome(plan(&context, &Answers::new()).unwrap()).steps.is_empty());
        }

        #[test]
        fn keeps_the_scale_between_15_and_300() {
            assert_eq!(zoomed(0.16, 0.8), 0.15);
            assert_eq!(zoomed(2.9, 1.25), 3.0);
            assert_eq!(zoomed(1.0, 1.25), 1.25);
            assert_eq!(fit_scale(Size { width: 400.0, height: 300.0 }, Size { width: 2000.0, height: 2000.0 }), 1.0);
            assert_eq!(fit_scale(Size { width: 100_000.0, height: 300.0 }, Size { width: 800.0, height: 600.0 }), 0.15);
        }

        /// From `test/unit/relation/page.test.ts`.
        #[test]
        fn samples_the_collections_of_the_database_for_the_tab_with_the_size_of_sample() {
            let sampled =
                plan_of_outcome(plan(&context_on(shop()), &started(json!({ "tab": "t1", "sample": 500 }))).unwrap());
            assert_eq!(
                to_json(&sampled.steps),
                json!([{
                    "kind": "app",
                    "text": "sample the collections of shop, 500 documents each",
                    "action": "relation.sample",
                    "args": { "tab": "t1", "connection": "c-local", "database": "shop", "size": 500 },
                }])
            );
        }

        /// From `test/unit/relation/page.test.ts`: the plan's part; what the tab keeps is tested in `model/page.rs`.
        #[test]
        fn keeps_sample_keys_only_the_moved_boxes_and_the_scale_with_the_tab_read_back_made_valid() {
            let kept = json!({ "sample": 2000, "keysOnly": true, "moved": [{ "name": "orders", "left": 200, "top": 40 }], "scale": 0.5 });
            let choices = diagram_choices(&diagram_of(&kept));
            let steps = plan_of_outcome(plan(&context_on(shop()), &started(json!({ "choices": kept }))).unwrap()).steps;
            let last = to_json(steps.last().unwrap());
            assert_eq!(last["args"]["memory"]["choices"], to_json(&choices));
        }
    }
}
