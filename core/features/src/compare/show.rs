//! Ported from `src/features/compare/show.ts`
//! Feature: compare.show
//!
//! The comparison page of two collections: the left and the right side, the options, the counts of what was found and
//! the list of the differences, with the difference of the selected row in the inspector island. `view` says what the
//! page shows from its state; `plan` is what **Compare with…** and Go to start: the page tab with the collection on the
//! left. The page reads with `compare.read` and then `compare.read-details`, and writes with `compare.copy-document`
//! and `compare.make-like`.

use super::page::choices::{
    CollectionChoice, ConnectionChoice, RightDatabase, collection_choices, connection_choices, database_choices,
    nothing_to_compare,
};
use super::page::inspector::{InspectorRead, InspectorView, inspector_view};
use super::page::keep::keep_plan;
use super::page::rows::{
    ChipView, RowView, ShownResult, Sides, WriteButton, bulk_buttons, chips, empty_text, rows, shown_line,
    summary_text, why_text,
};
use super::text;
use super::types::{ComparisonOptions, DifferenceKind, SideInfo, SideRef, id_key};
use crate::nav::types::{app_plan, start_args};
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};

/// The page's name in a tab.
pub const COMPARE_PAGE: &str = "compare";

/// The right side as it is being chosen: the lists read so far and what each has chosen.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RightChoosing {
    /// The saved connections.
    pub saved: Vec<ConnectionView>,
    /// The connection chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
    /// The databases of the connection chosen, once read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub databases: Option<Vec<String>>,
    /// The database chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// The collections of the database chosen, once read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collections: Option<Vec<CollectionChoice>>,
    /// The collection chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// *Could not connect to Production: …*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The row selected, and the document read for it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SelectedRow {
    /// Its `_id`.
    pub id: Json,
    /// The document read when it was selected, or the server's error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<InspectorRead>,
}

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ComparePageState {
    /// The left side.
    pub left: SideInfo,
    /// The right side, once chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<SideInfo>,
    /// The right side as it is being chosen.
    pub choosing: RightChoosing,
    /// The options.
    pub options: ComparisonOptions,
    /// The text of `runner.progress` while a comparison runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
    /// The result shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ShownResult>,
    /// A filter that is not valid, the bound, or the server's message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// *Comparison cancelled.*, *Swapping the sides…*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The chip pressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chip: Option<DifferenceKind>,
    /// The row selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<SelectedRow>,
}

/// The badge of a side whose documents can't be changed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BadgeView {
    /// *read-only*.
    pub text: String,
    /// Why.
    pub hint: String,
}

/// A side as the head of the page shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SideView {
    /// **Left** or **Right**.
    pub label: String,
    /// `shop.orders`.
    pub namespace: String,
    /// The name of its connection.
    pub connection_name: String,
    /// The badge of a side whose documents can't be changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<BadgeView>,
}

/// A list of the right side.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ListView<T> {
    /// Its label.
    pub label: String,
    /// Its choices.
    pub choices: Vec<T>,
    /// What is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<String>,
}

/// **⇄**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SwapView {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    pub hint: String,
    /// Whether it can be clicked.
    pub enabled: bool,
}

/// The right side of the head of the page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RightView {
    /// The side, once chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<SideView>,
    /// **Connection**.
    pub connection: ListView<ConnectionChoice>,
    /// **Database**, once its databases are read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<ListView<String>>,
    /// **Collection**, once its collections are read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<ListView<CollectionChoice>>,
    /// What **Collection** says when it has nothing to list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
}

/// A text field of the options.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TextOptionView {
    /// Its label.
    pub label: String,
    /// What is typed in it.
    pub value: String,
    /// Its placeholder.
    pub placeholder: String,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// A check box of the options.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CheckOptionView {
    /// Its label.
    pub label: String,
    /// Whether it is ticked.
    pub checked: bool,
    /// Its tooltip.
    pub hint: String,
}

/// The options of the comparison.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsView {
    /// Whether they can be changed.
    pub enabled: bool,
    /// **Filter**.
    pub filter: TextOptionView,
    /// **Ignore**.
    pub ignore: TextOptionView,
    /// **Ignore field order**.
    pub ignore_order: CheckOptionView,
    /// **Compare numbers by value**.
    pub numbers_by_value: CheckOptionView,
}

/// **Compare**, or **Cancel** while a comparison runs.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CompareButton {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Whether it can be clicked.
    pub enabled: bool,
}

/// The chips and the summary of a result.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CountsView {
    /// The four chips.
    pub chips: Vec<ChipView>,
    /// *24 differences · 1.4 s*.
    pub summary: String,
}

/// A button of the toolbar that makes one side like the other, with the identifier of its element.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ToolbarButton {
    /// The button.
    #[serde(flatten)]
    pub button: WriteButton,
    /// `compare.make-like@toolbar`.
    pub element: String,
}

/// What the comparison page shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ComparePageView {
    /// The title of the tab.
    pub title: String,
    /// The left side.
    pub left: SideView,
    /// **⇄**.
    pub swap: SwapView,
    /// The right side.
    pub right: RightView,
    /// The options.
    pub options: OptionsView,
    /// **Compare** or **Cancel**.
    pub compare: CompareButton,
    /// The progress of a comparison.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
    /// *Comparison cancelled.*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The error of a comparison.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The chips and the summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts: Option<CountsView>,
    /// The buttons that make one side like the other.
    pub bulk: Vec<ToolbarButton>,
    /// *Showing the first 300 of 1,204; …*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    /// The rows of the list.
    pub rows: Vec<RowView>,
    /// What the list says when it shows no row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The difference of the selected row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspector: Option<InspectorView>,
}

/// The tab's title: `Compare: orders`, or `Compare: orders ↔ orders2` when the right collection has another name.
#[must_use]
pub fn tab_title(left: &SideRef, right: Option<&SideRef>) -> String {
    text::title(&left.collection, right.map(|right| right.collection.as_str()))
}

fn side_view(label: &str, side: &SideInfo) -> SideView {
    SideView {
        label: label.to_owned(),
        namespace: format!("{}.{}", side.side.database, side.side.collection),
        connection_name: side.connection_name.clone(),
        badge: why_text(side).map(|why| BadgeView { text: text::sides::READ_ONLY.to_owned(), hint: why }),
    }
}

fn right_view(state: &ComparePageState) -> RightView {
    let choosing = &state.choosing;
    let left = &state.left.side;
    let connection = ListView {
        label: text::sides::CONNECTION.to_owned(),
        choices: connection_choices(&choosing.saved, left),
        chosen: choosing.connection.as_ref().map(ToString::to_string),
    };
    let databases = choosing.databases.as_ref().map(|databases| database_choices(databases, left));
    let collections = match (&choosing.collections, &choosing.connection, &choosing.database) {
        (Some(collections), Some(connection), Some(database)) => Some(collection_choices(
            collections,
            left,
            &RightDatabase { connection: connection.clone(), database: database.clone() },
        )),
        _ => None,
    };
    let name = choosing
        .saved
        .iter()
        .find(|each| Some(&each.saved.id) == choosing.connection.as_ref())
        .map_or("", |each| each.saved.name.as_str());
    let empty = match (&collections, &choosing.database) {
        (Some(collections), Some(database)) if collections.is_empty() => Some(nothing_to_compare(name, database)),
        _ => None,
    };
    RightView {
        side: state.right.as_ref().map(|right| side_view(text::sides::RIGHT, right)),
        connection,
        database: databases.map(|choices| ListView {
            label: text::sides::DATABASE.to_owned(),
            choices,
            chosen: choosing.database.clone(),
        }),
        collection: collections.map(|choices| ListView {
            label: text::sides::COLLECTION.to_owned(),
            choices,
            chosen: choosing.collection.clone(),
        }),
        empty,
    }
}

fn options_view(state: &ComparePageState, running: bool) -> OptionsView {
    let options = &state.options;
    OptionsView {
        enabled: state.right.is_some() && !running,
        filter: TextOptionView {
            label: text::options::FILTER.to_owned(),
            value: options.filter.clone(),
            placeholder: text::options::FILTER_PLACEHOLDER.to_owned(),
            hint: None,
        },
        ignore: TextOptionView {
            label: text::options::IGNORE.to_owned(),
            value: options.ignore.clone(),
            placeholder: text::options::IGNORE_PLACEHOLDER.to_owned(),
            hint: Some(text::options::IGNORE_HINT.to_owned()),
        },
        ignore_order: CheckOptionView {
            label: text::options::IGNORE_ORDER.to_owned(),
            checked: options.ignore_order,
            hint: text::options::IGNORE_ORDER_HINT.to_owned(),
        },
        numbers_by_value: CheckOptionView {
            label: text::options::NUMBERS_BY_VALUE.to_owned(),
            checked: options.numbers_by_value,
            hint: text::options::NUMBERS_BY_VALUE_HINT.to_owned(),
        },
    }
}

/// What a result adds to the page.
fn with_result(view: &mut ComparePageView, state: &ComparePageState, right: &SideInfo, running: bool) {
    let Some(result) = &state.result else {
        return;
    };
    let sides = Sides { left: &state.left, right };
    let entry = state.selected.as_ref().and_then(|selected| {
        let selected_key = id_key(&selected.id);
        result.entries.iter().find(|each| id_key(each.id()) == selected_key).map(|entry| (entry, selected))
    });
    view.counts = Some(CountsView { chips: chips(&result.counts, state.chip), summary: summary_text(result) });
    view.bulk = bulk_buttons(&result.counts, sides, running)
        .into_iter()
        .map(|button| ToolbarButton { button, element: "compare.make-like@toolbar".to_owned() })
        .collect();
    view.rows = rows(result, sides, state.chip, running);
    view.shown = shown_line(result);
    view.empty = empty_text(result, state.chip);
    view.inspector = entry.map(|(entry, selected)| inspector_view(entry, selected.read.as_ref()));
}

/// Feature: compare.show — what the page shows, in its states: no right side yet, loading, empty, error, read-only.
#[must_use]
pub fn view(state: &ComparePageState) -> ComparePageView {
    let running = state.progress.is_some();
    let compare = if running {
        CompareButton { label: text::options::CANCEL.to_owned(), hint: None, enabled: true }
    } else {
        CompareButton {
            label: text::options::COMPARE.to_owned(),
            hint: Some(text::options::COMPARE_HINT.to_owned()),
            enabled: state.right.is_some(),
        }
    };
    let mut view = ComparePageView {
        title: tab_title(&state.left.side, state.right.as_ref().map(|right| &right.side)),
        left: side_view(text::sides::LEFT, &state.left),
        swap: SwapView {
            label: text::sides::SWAP.to_owned(),
            hint: text::sides::SWAP_HINT.to_owned(),
            enabled: state.right.is_some() && !running,
        },
        right: right_view(state),
        options: options_view(state, running),
        compare,
        progress: state.progress.clone(),
        message: state.message.clone(),
        error: state.error.clone(),
        counts: None,
        bulk: Vec::new(),
        shown: None,
        rows: Vec::new(),
        empty: None,
        inspector: None,
    };
    if let Some(right) = &state.right {
        with_result(&mut view, state, right, running);
    }
    view
}

/// The tab of the comparison of a collection, before its right side is chosen.
#[must_use]
pub fn page_shows(left: &SideRef) -> TabShows {
    TabShows::Page {
        connection: left.connection.clone(),
        title: tab_title(left, None),
        page: COMPARE_PAGE.to_owned(),
        database: Some(left.database.clone()),
        of: Some(vec![format!("{}.{}", left.database, left.collection)]),
    }
}

fn text_of(value: Option<&Json>) -> Option<&str> {
    value.and_then(Json::as_str).filter(|text| !text.is_empty())
}

/// The collection of the node of the tree **Compare with…** was chosen on: `{ connection, database, collection }`.
fn left_of_args(args: &JsonObject) -> Option<SideRef> {
    Some(SideRef {
        connection: ConnectionId::from(text_of(args.get("connection"))?),
        database: text_of(args.get("database"))?.to_owned(),
        collection: text_of(args.get("collection"))?.to_owned(),
        view: args.get("view") == Some(&Json::Bool(true)),
    })
}

/// The collection the page compares: the node of the tree it was started on, or the collection of the active tab.
fn left_of(context: &Context, answers: &Answers) -> Option<SideRef> {
    if let Target::Collection { connection, database, collection } = &context.target {
        return Some(SideRef {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
            view: false,
        });
    }
    if let Some(from_tree) = left_of_args(&start_args(answers)) {
        return Some(from_tree);
    }
    match &active_tab_of(&context.state.tabs)?.shows {
        TabShows::Collection { connection, database, collection, view } => Some(SideRef {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
            view: *view == Some(true),
        }),
        _ => None,
    }
}

/// Feature: compare.show — **Compare with…**: the page tab with the collection on the left; nothing without one. The
/// page starts it with `{ keep }` to keep its sides and options with its tab (`page/keep.rs`).
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    if args.contains_key("keep") {
        return Ok(keep_plan(context, args.get("keep")));
    }
    let left = left_of(context, answers).filter(|left| {
        context
            .state
            .connections
            .saved
            .iter()
            .find(|each| each.saved.id == left.connection)
            .is_some_and(|saved| saved.saved.engine == EngineName::Mongodb)
    });
    let Some(left) = left else {
        return Ok(run(app_plan(text::OPEN_PLAN, Vec::new(), Vec::new())));
    };
    Ok(plan_of(
        &context.state,
        &OpenRequest { shows: page_shows(&left), background: false, section: None, memory: None, draft: None },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "compare.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::field_diff::field_diff;
    use crate::compare::page::memory::{KeptComparison, choices_of};
    use crate::compare::page::rows::ChipKind;
    use crate::compare::read::parse as parse_read;
    use crate::compare::read_details::DetailEntry;
    use crate::compare::testing::{
        context_with, double, int, left_side, local, production, production_read_only, right_side, started,
    };
    use crate::compare::types::{CompareCounts, EqualityOptions, ReadOnlyWhy, Side, other_side};
    use crate::connection::testing::{assert_match, from_json};
    use crate::document::testing::plan_of;
    use datardo_shared::feature::Reply;
    use datardo_shared::json::to_json;
    use datardo_shared::state::tabs::Tab;
    use serde_json::json;
    use std::sync::Arc;

    fn left_ref() -> SideRef {
        from_json(left_side())
    }

    fn left() -> SideInfo {
        SideInfo { side: left_ref(), connection_name: "Local".to_owned(), read_only_why: None }
    }

    fn right() -> SideInfo {
        SideInfo { side: from_json(right_side()), connection_name: "Production".to_owned(), read_only_why: None }
    }

    fn options() -> ComparisonOptions {
        ComparisonOptions { filter: String::new(), ignore: String::new(), ignore_order: true, numbers_by_value: true }
    }

    fn choosing(saved: Vec<ConnectionView>) -> RightChoosing {
        RightChoosing {
            saved,
            connection: None,
            databases: None,
            database: None,
            collections: None,
            collection: None,
            error: None,
        }
    }

    fn entries(kind: &str, count: i64, from: i64) -> Vec<DetailEntry> {
        (0..count)
            .map(|index| {
                let id = int(from + index);
                if kind == "different" {
                    from_json(json!({
                        "kind": kind,
                        "id": id,
                        "rows": [{ "path": "status", "left": "new", "right": "paid" }],
                        "summary": "status",
                    }))
                } else {
                    from_json(json!({ "kind": kind, "id": id, "preview": format!("{{ _id: {} }}", from + index) }))
                }
            })
            .collect()
    }

    /// The page with both sides chosen and no result yet.
    fn state() -> ComparePageState {
        ComparePageState {
            left: left(),
            right: Some(right()),
            choosing: choosing(vec![local(), production()]),
            options: options(),
            progress: None,
            result: None,
            error: None,
            message: None,
            chip: None,
            selected: None,
        }
    }

    fn counts(identical: u64, different: u64, only_left: u64, only_right: u64) -> CompareCounts {
        CompareCounts { identical, different, only_left, only_right }
    }

    fn result(counts: CompareCounts, shown: Vec<DetailEntry>, filtered: bool) -> ShownResult {
        ShownResult { counts, entries: shown, milliseconds: 1400.0, filtered }
    }

    fn found() -> ShownResult {
        let mut shown = entries("different", 12, 0);
        shown.extend(entries("only-left", 3, 100));
        shown.extend(entries("only-right", 9, 200));
        result(counts(1180, 12, 3, 9), shown, false)
    }

    fn with_result(result: ShownResult) -> ComparePageState {
        ComparePageState { result: Some(result), ..state() }
    }

    fn read_args(numbers_by_value: bool) -> Json {
        json!({
            "left": left_side(),
            "right": right_side(),
            "options": { "filter": "", "ignore": "", "ignoreOrder": true, "numbersByValue": numbers_by_value },
        })
    }

    fn replies(sides: [Json; 2]) -> Vec<Reply> {
        sides.into_iter().map(Reply::Mongo).collect()
    }

    mod compare_show {
        use super::*;

        #[test]
        fn opens_on_shop_orders_of_local_a_tab_titled_compare_orders_with_connection_at_local_same_connection() {
            let planned = plan_of(plan(&context_with("compare.show"), &Answers::new()));
            assert!(planned.to_string().contains(&to_json(&page_shows(&left_ref())).to_string()));
            assert_match(
                &page_shows(&left_ref()),
                &json!({ "kind": "page", "page": "compare", "title": "Compare: orders" }),
            );
            let shown = view(&ComparePageState {
                right: None,
                choosing: RightChoosing { connection: Some("c-local".into()), ..choosing(vec![production(), local()]) },
                ..state()
            });
            assert_eq!(shown.title, "Compare: orders");
            assert_eq!(
                to_json(&shown.left),
                json!({ "label": "Left", "namespace": "shop.orders", "connectionName": "Local" })
            );
            assert_eq!(shown.right.connection.chosen.as_deref(), Some("c-local"));
            assert_eq!(
                to_json(&shown.right.connection.choices[0]),
                json!({ "connection": "c-local", "name": "Local", "notes": ["same connection"] })
            );
            assert!(!shown.options.enabled);
            assert_eq!(shown.counts, None);
        }

        #[test]
        fn marks_a_read_only_connection_in_connection() {
            let shown = view(&ComparePageState {
                right: None,
                choosing: choosing(vec![local(), production_read_only()]),
                ..state()
            });
            let notes: Vec<Vec<String>> = shown.right.connection.choices.into_iter().map(|each| each.notes).collect();
            assert_eq!(notes, [vec!["same connection".to_owned()], vec!["read-only".to_owned()]]);
        }

        #[test]
        fn titles_the_tab_compare_orders_orders_2023_when_the_right_collection_has_another_name() {
            let other = SideRef { collection: "orders_2023".to_owned(), ..right().side };
            assert_eq!(tab_title(&left().side, Some(&other)), "Compare: orders ↔ orders_2023");
            assert_eq!(tab_title(&left().side, Some(&right().side)), "Compare: orders");
        }

        #[test]
        fn lists_neither_orders_itself_nor_system_views_on_the_same_connection_and_database() {
            let shown = view(&ComparePageState {
                right: None,
                choosing: RightChoosing {
                    connection: Some("c-local".into()),
                    databases: Some(["admin", "shop", "local", "config"].map(str::to_owned).to_vec()),
                    database: Some("shop".to_owned()),
                    collections: Some(from_json(json!([
                        { "name": "system.views", "view": false },
                        { "name": "orders", "view": false },
                        { "name": "recent", "view": true },
                        { "name": "customers", "view": false },
                    ]))),
                    ..choosing(vec![local()])
                },
                ..state()
            });
            assert_eq!(
                shown.right.database.map(|list| list.choices),
                Some(vec!["shop".to_owned(), "admin".to_owned()])
            );
            let names: Vec<String> =
                shown.right.collection.into_iter().flat_map(|list| list.choices).map(|each| each.name).collect();
            assert_eq!(names, ["customers", "recent"]);
        }

        #[test]
        fn says_local_shop_has_no_other_collection_to_compare_with() {
            let shown = view(&ComparePageState {
                right: None,
                choosing: RightChoosing {
                    connection: Some("c-local".into()),
                    databases: Some(vec!["shop".to_owned()]),
                    database: Some("shop".to_owned()),
                    collections: Some(vec![CollectionChoice { name: "orders".to_owned(), view: false }]),
                    ..choosing(vec![local()])
                },
                ..state()
            });
            assert_eq!(shown.right.empty.as_deref(), Some("Local › shop has no other collection to compare with."));
        }

        #[test]
        fn shows_the_counts_in_the_chips_and_24_differences_in_the_summary() {
            let shown = view(&with_result(found()));
            let counts = shown.counts.unwrap_or_else(|| panic!("no counts"));
            let labels: Vec<&str> = counts.chips.iter().map(|chip| chip.label.as_str()).collect();
            assert_eq!(labels, ["1,180 identical", "12 different", "3 only left", "9 only right"]);
            assert_eq!(counts.summary, "24 differences · 1.4 s");
            assert_eq!(shown.rows.len(), 24);
        }

        #[test]
        fn says_the_collections_are_the_same_and_no_differences_and_for_the_filter_when_there_is_one() {
            let same = view(&with_result(result(counts(5, 0, 0, 0), Vec::new(), false)));
            assert_eq!(
                same.counts.map(|counts| counts.summary).as_deref(),
                Some("The collections are the same · 1.4 s")
            );
            assert_eq!(same.empty.as_deref(), Some("No differences."));
            assert_eq!(same.bulk, []);
            let filtered = view(&with_result(result(counts(5, 0, 0, 0), Vec::new(), true)));
            assert_eq!(
                filtered.counts.map(|counts| counts.summary).as_deref(),
                Some("The collections are the same for the filter · 1.4 s")
            );
        }

        #[test]
        fn lists_only_the_rows_only_left_while_the_chip_only_left_is_pressed_and_all_of_them_when_it_is_not() {
            let pressed = view(&ComparePageState { chip: Some(DifferenceKind::OnlyLeft), ..with_result(found()) });
            let labels: Vec<&str> = pressed.rows.iter().map(|row| row.kind_label.as_str()).collect();
            assert_eq!(labels, ["Only left", "Only left", "Only left"]);
            let chip =
                pressed.counts.and_then(|counts| counts.chips.into_iter().find(|chip| chip.kind == ChipKind::OnlyLeft));
            assert_eq!(chip.map(|chip| chip.pressed), Some(true));
            assert_eq!(view(&with_result(found())).rows.len(), 24);
        }

        #[test]
        fn says_nothing_of_this_kind_for_a_chip_whose_rows_are_not_shown() {
            let shown = view(&ComparePageState {
                chip: Some(DifferenceKind::OnlyRight),
                ..with_result(result(counts(0, 1, 0, 0), entries("different", 1, 0), false))
            });
            assert_eq!(shown.empty.as_deref(), Some("Nothing of this kind."));
        }

        #[test]
        fn lists_300_rows_of_1_204_different_documents_and_says_the_buttons_apply_to_all_of_them() {
            let many = result(counts(0, 1204, 0, 0), entries("different", 300, 0), false);
            let shown = view(&with_result(many));
            assert_eq!(shown.rows.len(), 300);
            assert_eq!(
                shown.shown.as_deref(),
                Some("Showing the first 300 of 1,204; the buttons above apply to all of them.")
            );
        }

        #[test]
        fn shows_the_error_of_a_comparison_under_the_options() {
            let message = "orders has more than 1,000,000 documents to compare: narrow them with a filter.";
            let shown = view(&ComparePageState { error: Some(message.to_owned()), ..state() });
            assert_eq!(shown.error.as_deref(), Some(message));
        }

        #[test]
        fn keeps_the_previous_result_listed_with_comparison_cancelled() {
            let shown =
                view(&ComparePageState { message: Some("Comparison cancelled.".to_owned()), ..with_result(found()) });
            assert_eq!(shown.message.as_deref(), Some("Comparison cancelled."));
            assert_eq!(shown.rows.len(), 24);
        }

        #[test]
        fn disables_the_options_the_swap_and_the_writes_while_a_comparison_runs_and_offers_cancel() {
            let progress = "Reading the left side… 12,000 documents";
            let shown = view(&ComparePageState { progress: Some(progress.to_owned()), ..with_result(found()) });
            assert_eq!(shown.progress.as_deref(), Some(progress));
            assert!(!shown.options.enabled);
            assert!(!shown.swap.enabled);
            assert_eq!(to_json(&shown.compare), json!({ "label": "Cancel", "enabled": true }));
            assert!(
                shown
                    .bulk
                    .iter()
                    .all(|each| !each.button.enabled && each.button.hint == "Wait for the comparison to finish.")
            );
            assert!(shown.rows[0].buttons.iter().all(|each| !each.button.enabled));
        }

        #[test]
        fn moves_1_against_1_0_from_identical_to_different_when_compare_numbers_by_value_is_unticked() {
            let sides = || [json!([{ "_id": int(1), "n": int(1) }]), json!([{ "_id": int(1), "n": double("1.0") }])];
            let read = |numbers_by_value: bool| -> Json {
                parse_read(&replies(sides()), &read_args(numbers_by_value)).unwrap_or_else(|error| panic!("{error}"))
            };
            assert_match(&read(true)["counts"], &json!({ "identical": 1, "different": 0 }));
            assert_match(&read(false)["counts"], &json!({ "identical": 0, "different": 1 }));
        }

        #[test]
        fn shows_the_fields_of_a_row_different_and_the_document_of_a_row_only_left_in_the_inspector_island() {
            let difference = field_diff(
                &json!({ "_id": int(1), "status": "new" }),
                &json!({ "_id": int(1), "status": "paid" }),
                &EqualityOptions { ignore: Vec::new(), ignore_order: true, numbers_by_value: true },
            );
            let different = DetailEntry::Different { id: int(1), rows: difference.rows, summary: difference.summary };
            let only_left = DetailEntry::OnlyLeft { id: int(4), preview: "{ _id: 4 }".to_owned() };
            let shown = result(counts(0, 1, 1, 0), vec![different, only_left], false);
            let selected = |id: Json, read: Option<InspectorRead>| ComparePageState {
                selected: Some(SelectedRow { id, read }),
                ..with_result(shown.clone())
            };
            assert_match(
                &view(&selected(int(1), None)).inspector,
                &json!({
                    "kind": "different",
                    "rows": [{ "kind": "field", "path": "status", "left": { "text": "\"new\"" }, "right": { "text": "\"paid\"" } }],
                }),
            );
            let document = json!({ "_id": int(4), "only": "left" });
            let one = view(&selected(int(4), Some(InspectorRead::Document { document })));
            assert_match(&one.inspector, &json!({ "kind": "one-side", "missing": "Missing on the right side" }));
            let Some(InspectorView::OneSide { document: Some(written), .. }) = one.inspector else {
                panic!("no document in the inspector");
            };
            assert!(written.contains("only: \"left\""));
        }

        #[test]
        fn disables_right_delete_for_the_right_and_make_right_like_left_on_a_read_only_connection_saying_why() {
            let read_only = SideInfo { read_only_why: Some(ReadOnlyWhy::ReadOnly), ..right() };
            let shown = view(&ComparePageState { right: Some(read_only), ..with_result(found()) });
            let why = "The connection Production is read-only.";
            assert_eq!(
                to_json(&shown.right.side.and_then(|side| side.badge)),
                json!({ "text": "read-only", "hint": why })
            );
            let bulk: Vec<(&str, bool, &str)> = shown
                .bulk
                .iter()
                .map(|each| (each.button.label.as_str(), each.button.enabled, each.button.hint.as_str()))
                .collect();
            assert_eq!(
                bulk,
                [
                    ("Make right like left…", false, why),
                    (
                        "Make left like right…",
                        true,
                        "Insert the documents missing on the left, replace the different ones (and optionally delete those only on the left)",
                    ),
                ]
            );
            let to_right: Vec<&WriteButton> = shown
                .rows
                .iter()
                .flat_map(|row| row.buttons.iter().map(|each| &each.button).filter(|each| each.to == Side::Right))
                .collect();
            assert!(to_right.iter().any(|each| each.label == "Delete"));
            assert!(to_right.iter().all(|each| !each.enabled && each.hint == why));
        }

        #[test]
        fn puts_shop_orders_of_local_on_the_right_after_the_swap_and_the_documents_only_left_become_only_right() {
            let left_reply = json!([{ "_id": int(1) }, { "_id": int(4) }]);
            let right_reply = json!([{ "_id": int(1) }]);
            let before = parse_read(&replies([left_reply.clone(), right_reply.clone()]), &read_args(true))
                .unwrap_or_else(|error| panic!("{error}"));
            let swapped_args =
                json!({ "left": right_side(), "right": left_side(), "options": read_args(true)["options"] });
            let after = parse_read(&replies([right_reply, left_reply]), &swapped_args)
                .unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(before["differences"], json!([{ "id": int(4), "kind": "only-left" }]));
            assert_eq!(after["differences"], json!([{ "id": int(4), "kind": "only-right" }]));
            let swapped = view(&ComparePageState { left: right(), right: Some(left()), ..state() });
            assert_match(&swapped.right.side, &json!({ "namespace": "shop.orders", "connectionName": "Local" }));
            assert_eq!(other_side(Side::Left), Side::Right);
        }

        #[test]
        fn opens_nothing_without_a_collection() {
            let mut context = context_with("compare.show");
            context.target = Target::Connection { connection: "c-local".into() };
            assert_eq!(plan_of(plan(&context, &Answers::new()))["steps"], json!([]));
        }

        // test/unit/compare/memory.test.ts
        #[test]
        fn changes_the_title_of_the_tab_to_compare_orders_orders_2023_and_keeps_its_choices_with_it() {
            let mut context = context_with("compare.show");
            let tab: Tab = from_json(json!({
                "id": "tab-7",
                "shows": to_json(&page_shows(&left_ref())),
                "lastActive": 0,
                "loaded": true,
            }));
            let mut state = (*context.state).clone();
            state.tabs.tabs = vec![tab];
            context.state = Arc::new(state);
            let kept = KeptComparison {
                left: left_ref(),
                right: Some(SideRef {
                    connection: "c-prod".into(),
                    database: "shop".to_owned(),
                    collection: "orders_2023".to_owned(),
                    view: false,
                }),
                options: ComparisonOptions {
                    filter: "{ status: \"new\" }".to_owned(),
                    ignore: "updatedAt".to_owned(),
                    ignore_order: false,
                    numbers_by_value: true,
                },
            };
            let choices = to_json(&choices_of(&kept));
            let keep = |tab: &str| started(json!({ "keep": { "tab": tab, "choices": choices } }), json!({}));
            let planned = plan_of(plan(&context, &keep("tab-7")));
            assert_eq!(
                planned["steps"],
                json!([{
                    "kind": "app",
                    "text": "keep the sides and options of Compare: orders ↔ orders_2023 with its tab",
                    "action": "compare.keep",
                    "args": { "tab": "tab-7", "title": "Compare: orders ↔ orders_2023", "choices": choices },
                }])
            );
            assert_eq!(planned["danger"], json!({ "kind": "none" }));
            assert_eq!(plan_of(plan(&context, &keep("tab-9")))["steps"], json!([]));
        }

        // test/unit/compare/memory.test.ts
        #[test]
        fn opens_on_the_collection_of_the_node_of_the_tree_it_was_chosen_on() {
            let mut context = context_with("compare.show");
            context.target = Target::Connection { connection: "c-local".into() };
            let args = json!({ "connection": "c-local", "database": "shop", "collection": "orders" });
            let outcome = plan(&context, &started(args, json!({})));
            assert!(plan_of(outcome).to_string().contains(&to_json(&page_shows(&left_ref())).to_string()));
        }

        /// The state of `compare.show`'s context with Local connected and current, and a tab showing this active.
        fn with_active(shows: Json) -> datardo_shared::state::AppState {
            let mut state = (*context_with("compare.show").state).clone();
            let tab: Tab = from_json(json!({ "id": "tab-1", "shows": shows, "lastActive": 0, "loaded": true }));
            state.connections.live = from_json(json!({ "c-local": { "state": "connected" } }));
            state.nav.current = Some("c-local".into());
            state.tabs.active = Some(tab.id.clone());
            state.tabs.tabs = vec![tab];
            state
        }

        #[test]
        fn offers_compare_with_in_go_to_on_a_collection_tab_and_compare_structure_with_on_a_tab_of_a_database() {
            use crate::palette::run_command::is_offered;
            let collection = with_active(
                json!({ "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" }),
            );
            assert!(is_offered(&collection, "compare.show"));
            assert!(is_offered(&collection, "structure.show"));
            let page = with_active(json!({
                "kind": "page",
                "connection": "c-local",
                "page": "structure",
                "title": "Structure: shop",
                "database": "shop",
            }));
            assert!(!is_offered(&page, "compare.show"));
            assert!(is_offered(&page, "structure.show"));
            let home =
                with_active(json!({ "kind": "page", "connection": "c-local", "page": "overview", "title": "Local" }));
            assert!(!is_offered(&home, "structure.show"));
        }
    }
}
