//! Ported from `src/features/relation/diagram.ts`
//! Feature: relation.diagram
//!
//! The Relationship diagram page of a database: the collections as boxes with their fields and types, the references
//! as arrows, and the list of the relations. [`view`] says what the page shows from its state; [`plan`] is what the
//! tree island, the inspector island and Go to start: the tab `Diagram: shop`, made active when it is open, with the
//! box of the collection it was started on selected. The zoom's bounds are here too.

use super::detect::relation_text;
use super::model::args::{ArgsRecord, DatabasePlace, database_place_of};
use super::model::drawing::{DiagramSelection, DrawingOptions, DrawingView, MovedBox, drawing};
use super::model::page::{SAMPLE_ACTION, diagram_choices, diagram_of};
use super::read::DIAGRAM_SAMPLES;
use super::text;
use super::types::{ReferenceGraph, RelationKind};
use crate::nav::types::{app_plan, app_step, start_args};
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, Undo, run};
use datardo_shared::js::{math_max, math_min};
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::{TabMemory, TabShows, active_tab_of};
use datardo_shared::target::Target;
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};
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

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagramState {
    /// The database.
    pub database: String,
    /// A size of **Sample**, one of [`DIAGRAM_SAMPLES`].
    pub sample: u64,
    /// **Keys only**.
    pub keys_only: bool,
    /// The references of the last good sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<ReferenceGraph>,
    /// While `relation.read` runs: its progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
    /// The server's message of the last sample that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The boxes the user moved.
    pub moved: Vec<MovedBox>,
    /// What is selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<DiagramSelection>,
    /// The scale.
    #[serde(serialize_with = "serialize_js_number")]
    pub scale: f64,
}

/// A control of the toolbars.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DiagramControl {
    /// Its text.
    pub label: String,
    /// Its tooltip.
    pub hint: String,
    /// Whether it can be used.
    pub enabled: bool,
    /// `relation.export-mermaid@toolbar` or `relation.export-svg@toolbar`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
}

/// A choice of **Sample**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SampleChoice {
    /// The size.
    pub value: u64,
    /// `2,000`.
    pub label: String,
    /// Whether it is the one chosen.
    pub chosen: bool,
}

/// **Sample**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SampleView {
    /// Its text.
    pub label: String,
    /// Its tooltip.
    pub hint: String,
    /// The sizes.
    pub choices: Vec<SampleChoice>,
}

/// **Keys only**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeysOnlyView {
    /// Its text.
    pub label: String,
    /// Its tooltip.
    pub hint: String,
    /// Whether it is on.
    pub on: bool,
}

/// The controls of the toolbars.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagramControls {
    /// **Refresh**.
    pub refresh: DiagramControl,
    /// **−**.
    pub zoom_out: DiagramControl,
    /// **+**.
    pub zoom_in: DiagramControl,
    /// **Fit**.
    pub fit: DiagramControl,
    /// **Reset layout**.
    pub reset_layout: DiagramControl,
    /// **Copy Mermaid**.
    pub copy_mermaid: DiagramControl,
    /// **Save SVG…**.
    pub save_svg: DiagramControl,
}

/// A line of the list of the relations.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ListLine {
    /// The relation as text.
    pub text: String,
    /// Whether it stands out with the selection.
    pub selected: bool,
}

/// The list of the relations.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RelationList {
    /// `Relations (10)`.
    pub title: String,
    /// The lines.
    pub lines: Vec<ListLine>,
    /// What is said when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
}

/// What the page shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagramView {
    /// The count, or the progress while it reads.
    pub count: String,
    /// **Sample**.
    pub sample: SampleView,
    /// **Keys only**.
    pub keys_only: KeysOnlyView,
    /// The controls of the toolbars.
    pub controls: DiagramControls,
    /// The message of the last sample that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What is shown in place of the drawing: loading, or a database without collections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The drawing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing: Option<DrawingView>,
    /// The list of the relations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<RelationList>,
}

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

/// The count: `13 collections · 9 relations · 1 view · 100 documents sampled per collection`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn count_text(graph: &ReferenceGraph) -> String {
    let views = graph.relations.iter().filter(|relation| relation.kind == RelationKind::View).count();
    let mut parts = vec![
        text::diagram::collections(graph.collections.len() as f64),
        text::diagram::relations((graph.relations.len() - views) as f64),
    ];
    if views > 0 {
        parts.push(text::diagram::views(views as f64));
    }
    parts.push(text::diagram::sampled_per(graph.sample as f64));
    parts.join(" · ")
}

fn control(label: &str, hint: &str, enabled: bool) -> DiagramControl {
    DiagramControl { label: label.to_owned(), hint: hint.to_owned(), enabled, element: None }
}

fn controls_of(state: &DiagramState) -> DiagramControls {
    let reading = state.progress.is_some();
    let drawable = state.graph.as_ref().is_some_and(|graph| !graph.collections.is_empty());
    DiagramControls {
        refresh: control(text::diagram::REFRESH, text::diagram::REFRESH_HINT, !reading),
        zoom_out: control(
            text::diagram::ZOOM_OUT,
            text::diagram::ZOOM_OUT_HINT,
            drawable && state.scale > scale_bounds::LEAST,
        ),
        zoom_in: control(
            text::diagram::ZOOM_IN,
            text::diagram::ZOOM_IN_HINT,
            drawable && state.scale < scale_bounds::MOST,
        ),
        fit: control(text::diagram::FIT, text::diagram::FIT_HINT, drawable),
        reset_layout: control(text::diagram::RESET_LAYOUT, text::diagram::RESET_LAYOUT_HINT, drawable),
        copy_mermaid: DiagramControl {
            element: Some("relation.export-mermaid@toolbar".to_owned()),
            ..control(text::diagram::COPY_MERMAID, text::diagram::COPY_MERMAID_HINT, drawable)
        },
        save_svg: DiagramControl {
            element: Some("relation.export-svg@toolbar".to_owned()),
            ..control(text::diagram::SAVE_SVG, text::diagram::SAVE_SVG_HINT, drawable)
        },
    }
}

#[allow(clippy::cast_precision_loss)]
fn list_of(state: &DiagramState, graph: &ReferenceGraph) -> RelationList {
    let lines: Vec<ListLine> = graph
        .relations
        .iter()
        .enumerate()
        .map(|(at, relation)| ListLine {
            text: relation_text(relation),
            selected: match &state.selection {
                Some(DiagramSelection::Relation { at: selected }) => *selected == at,
                Some(DiagramSelection::Box { name }) => &relation.from == name || &relation.to == name,
                None => false,
            },
        })
        .collect();
    let empty = lines.is_empty().then(|| text::diagram::NO_RELATIONS.to_owned());
    RelationList { title: text::diagram::list(graph.relations.len() as f64), lines, empty }
}

/// Feature: relation.diagram — what the page shows.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn view(state: &DiagramState) -> DiagramView {
    let graph = state.graph.as_ref();
    let mut base = DiagramView {
        count: state.progress.clone().unwrap_or_else(|| graph.map(count_text).unwrap_or_default()),
        sample: SampleView {
            label: text::diagram::SAMPLE.to_owned(),
            hint: text::diagram::SAMPLE_HINT.to_owned(),
            choices: DIAGRAM_SAMPLES
                .into_iter()
                .map(|value| SampleChoice {
                    value,
                    label: group_thousands(value as f64),
                    chosen: value == state.sample,
                })
                .collect(),
        },
        keys_only: KeysOnlyView {
            label: text::diagram::KEYS_ONLY.to_owned(),
            hint: text::diagram::KEYS_ONLY_HINT.to_owned(),
            on: state.keys_only,
        },
        controls: controls_of(state),
        error: state.error.clone(),
        state: None,
        drawing: None,
        list: None,
    };
    let Some(graph) = graph else {
        base.state = Some(state.progress.clone().unwrap_or_else(|| text::diagram::LOADING.to_owned()));
        return base;
    };
    if graph.collections.is_empty() {
        base.state = Some(text::diagram::empty(&state.database));
        return base;
    }
    base.drawing = Some(drawing(
        graph,
        DrawingOptions { keys_only: state.keys_only, moved: &state.moved, selection: state.selection.as_ref() },
    ));
    base.list = Some(list_of(state, graph));
    base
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
    use crate::relation::layout::{LayoutGraph, layout};
    use crate::relation::testing::{plan_of as plan_of_outcome, relation, shop_graph, view as view_of, with_fields};
    use crate::relation::types::{Relation, SampledCollection};
    use datardo_shared::feature::{Platform, StartedBy, Step, first_answers};
    use datardo_shared::ids::{ConnectionId, FeatureId, TabId};
    use datardo_shared::json::to_json;
    use datardo_shared::state::AppState;
    use datardo_shared::state::tabs::Tab;
    use datardo_shared::zone::LocalZone;
    use std::sync::Arc;

    fn state(graph: Option<ReferenceGraph>) -> DiagramState {
        DiagramState {
            database: "shop".to_owned(),
            sample: 100,
            keys_only: false,
            graph,
            progress: None,
            error: None,
            moved: Vec::new(),
            selection: None,
            scale: 1.0,
        }
    }

    fn twelve_and_a_view() -> ReferenceGraph {
        let names: Vec<String> = (0..12).map(|at| format!("c{at:02}")).collect();
        let mut collections: Vec<SampledCollection> =
            names.iter().map(|name| with_fields(name, &["_id".to_owned(), "refId".to_owned()], &[])).collect();
        collections.push(view_of("recent", "c00"));
        let mut relations: Vec<Relation> = names[1..10]
            .iter()
            .enumerate()
            .map(|(at, name)| relation(&format!("{name}.refId"), &format!("{}._id", names[at])))
            .collect();
        relations.push(Relation {
            kind: RelationKind::View,
            field: String::new(),
            field_label: String::new(),
            to_field: String::new(),
            ..relation("recent", "c00")
        });
        ReferenceGraph { database: "shop".to_owned(), sample: 100, collections, relations }
    }

    fn twenty_fields() -> ReferenceGraph {
        let mut paths = vec!["_id".to_owned()];
        paths.extend((0..17).map(|at| format!("f{at}")));
        paths.extend(["customerId".to_owned(), "productId".to_owned()]);
        ReferenceGraph {
            database: "shop".to_owned(),
            sample: 100,
            collections: vec![
                with_fields("customers", &["_id".to_owned()], &[]),
                with_fields("orders", &paths, &[]),
                with_fields("products", &["_id".to_owned()], &[]),
            ],
            relations: vec![
                relation("orders.customerId", "customers._id"),
                relation("orders.productId", "products._id"),
            ],
        }
    }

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
        fn counts_13_collections_9_relations_and_1_view_and_lists_relations_10() {
            let graph = twelve_and_a_view();
            assert_eq!(
                count_text(&graph),
                "13 collections · 9 relations · 1 view · 100 documents sampled per collection"
            );
            let shown = view(&state(Some(graph.clone())));
            assert_eq!(shown.count, count_text(&graph));
            let list = shown.list.unwrap();
            assert_eq!(list.title, "Relations (10)");
            assert_eq!(list.lines.len(), 10);
        }

        #[test]
        fn shows_14_rows_in_the_order_of_the_document_the_keys_among_them_and_6_more_fields() {
            let shown = view(&state(Some(twenty_fields())));
            let drawn = shown.drawing.unwrap();
            let orders = drawn.boxes.iter().find(|each| each.head == "orders").unwrap();
            let mut expected = vec!["_id".to_owned()];
            expected.extend((0..11).map(|at| format!("f{at}")));
            expected.extend(["customerId".to_owned(), "productId".to_owned()]);
            assert_eq!(orders.rows.iter().map(|row| row.text.clone()).collect::<Vec<_>>(), expected);
            assert_eq!(orders.last.as_deref(), Some("+6 more fields"));
            assert_eq!(to_json(&orders.rows[12])["right"], json!("FK · string"));
        }

        #[test]
        fn shows_3_rows_and_no_more_fields_line_with_keys_only() {
            let shown = view(&DiagramState { keys_only: true, ..state(Some(twenty_fields())) });
            let drawn = shown.drawing.unwrap();
            let orders = drawn.boxes.iter().find(|each| each.head == "orders").unwrap();
            assert_eq!(
                orders.rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>(),
                ["_id", "customerId", "productId"]
            );
            assert_eq!(orders.last, None);
        }

        #[test]
        fn marks_items_product_id_with_n_and_draws_the_view_recent_dashed() {
            let mut graph = shop_graph();
            graph.collections.push(view_of("recent", "orders"));
            graph.relations = vec![
                Relation {
                    field_label: "items[].productId".to_owned(),
                    several: true,
                    ..relation("orders.items.productId", "products._id")
                },
                Relation {
                    kind: RelationKind::View,
                    field: String::new(),
                    field_label: String::new(),
                    to_field: String::new(),
                    ..relation("recent", "orders")
                },
            ];
            let arrows = view(&state(Some(graph))).drawing.unwrap().arrows;
            let marks: Vec<_> = arrows.iter().map(|arrow| (arrow.mark.as_deref(), arrow.dashed)).collect();
            assert_eq!(marks, [(Some("N"), false), (None, true)]);
        }

        #[test]
        fn keeps_a_box_dragged_200_pixels_to_the_right_where_it_was_dragged() {
            let graph = shop_graph();
            let placed = layout(LayoutGraph { collections: &graph.collections, relations: &graph.relations }, false)
                .boxes
                .into_iter()
                .find(|each| each.name == "orders")
                .unwrap();
            let moved = vec![MovedBox { name: "orders".to_owned(), left: placed.left + 200.0, top: placed.top }];
            let shown = view(&DiagramState { moved, ..state(Some(graph.clone())) });
            let orders = shown.drawing.unwrap().boxes.into_iter().find(|each| each.placed.name == "orders").unwrap();
            assert_eq!(orders.placed.left, placed.left + 200.0);
            let reset = view(&state(Some(graph))).drawing.unwrap().boxes;
            let reset = reset.iter().find(|each| each.placed.name == "orders").unwrap();
            assert_eq!(reset.placed.left, placed.left);
        }

        #[test]
        fn keeps_the_scale_between_15_and_300() {
            assert_eq!(zoomed(0.16, 0.8), 0.15);
            assert_eq!(zoomed(2.9, 1.25), 3.0);
            assert_eq!(zoomed(1.0, 1.25), 1.25);
            assert_eq!(fit_scale(Size { width: 400.0, height: 300.0 }, Size { width: 2000.0, height: 2000.0 }), 1.0);
            assert_eq!(fit_scale(Size { width: 100_000.0, height: 300.0 }, Size { width: 800.0, height: 600.0 }), 0.15);
        }

        #[test]
        fn shows_shop_has_no_collections_and_disables_copy_mermaid_and_save_svg() {
            let shown =
                view(&state(Some(ReferenceGraph { collections: Vec::new(), relations: Vec::new(), ..shop_graph() })));
            assert_eq!(shown.state.as_deref(), Some("shop has no collections."));
            assert_eq!(shown.drawing, None);
            let controls = to_json(&shown.controls);
            assert_eq!(controls["copyMermaid"]["enabled"], json!(false));
            assert_eq!(controls["copyMermaid"]["element"], json!("relation.export-mermaid@toolbar"));
            assert_eq!(controls["saveSvg"]["enabled"], json!(false));
            assert_eq!(controls["saveSvg"]["element"], json!("relation.export-svg@toolbar"));
        }

        #[test]
        fn says_that_no_field_refers_to_another_collection_when_there_are_no_relations() {
            let shown = view(&state(Some(ReferenceGraph { relations: Vec::new(), ..shop_graph() })));
            assert_eq!(
                to_json(&shown.list),
                json!({
                    "title": "Relations (0)",
                    "lines": [],
                    "empty": "No field of the sampled documents refers to another collection.",
                })
            );
        }

        #[test]
        fn shows_the_message_of_a_sample_that_failed_and_keeps_the_previous_drawing() {
            let shown =
                view(&DiagramState { error: Some("not authorized on shop".to_owned()), ..state(Some(shop_graph())) });
            assert_eq!(shown.error.as_deref(), Some("not authorized on shop"));
            assert_eq!(shown.drawing.unwrap().boxes.len(), 3);
        }

        #[test]
        fn says_sampling_the_collections_and_then_the_progress_while_it_reads() {
            assert_eq!(view(&state(None)).state.as_deref(), Some("Sampling the collections…"));
            let reading = view(&DiagramState {
                progress: Some("Sampled 3 of 12 collections…".to_owned()),
                ..state(Some(shop_graph()))
            });
            assert_eq!(reading.count, "Sampled 3 of 12 collections…");
            assert_eq!(reading.drawing.unwrap().boxes.len(), 3);
        }

        #[test]
        fn offers_the_samples_100_500_and_2_000() {
            let shown = view(&DiagramState { sample: 500, ..state(Some(shop_graph())) });
            let choices: Vec<_> =
                shown.sample.choices.iter().map(|choice| (choice.label.as_str(), choice.chosen)).collect();
            assert_eq!(choices, [("100", false), ("500", true), ("2,000", false)]);
        }

        #[test]
        fn makes_a_selected_box_stand_out_and_the_rest_fade() {
            let shown = view(&DiagramState {
                selection: Some(DiagramSelection::Box { name: "customers".to_owned() }),
                ..state(Some(shop_graph()))
            });
            let faded: Vec<_> = shown
                .drawing
                .unwrap()
                .boxes
                .iter()
                .filter(|each| each.faded)
                .map(|each| each.placed.name.clone())
                .collect();
            assert_eq!(faded, ["products"]);
            let selected: Vec<_> = shown.list.unwrap().lines.iter().map(|line| line.selected).collect();
            assert_eq!(selected, [true, false]);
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
