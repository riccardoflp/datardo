//! Ported from `src/features/structure/show.ts`
//! Feature: structure.show
//!
//! The structure comparison page of two databases: the left database (the model) and the right one with its two
//! lists, the counts of what differs, the notes on what was not compared, the toolbar, and the differences grouped by
//! collection; the inspector island shows the selected difference. [`view`] says what the page shows from its state;
//! [`plan`] is what the tree's **Compare structure with…** and Go to start: the page tab on the database.

use super::model::memory::keep_plan;
use super::model::page::{CollectionGroup, DifferenceDetail, ListInput, detail_of, groups_of, is_applicable};
use super::text::{refusals, show};
use super::types::{DIFFERENCE_KINDS, DifferenceKind, StructureComparison, StructureSide};
use crate::nav::types::{app_plan, start_args};
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{locale_compare, to_fixed};
use datardo_shared::json::{JsonObject, serialize_js_number};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};

/// The page's name in its tab.
pub const STRUCTURE_PAGE: &str = "structure";

/// The databases a structure comparison never offers on the right.
const INTERNAL_DATABASES: [&str; 3] = ["admin", "local", "config"];

/// A MongoDB connection, as **Connection** lists it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionChoice {
    /// Its identifier.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Whether it is read-only.
    pub read_only: bool,
}

/// How far one side has read its collections.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SideProgress {
    /// The collections read.
    pub done: u64,
    /// All of them.
    pub total: u64,
}

/// The right side as the page has chosen it so far.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct RightChoice {
    /// The connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// The database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
}

/// How far each side has read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Progress {
    /// The left side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<SideProgress>,
    /// The right side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<SideProgress>,
}

/// The comparison found, and how long it took.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ComparisonResult {
    /// The comparison.
    pub comparison: StructureComparison,
    /// How long it took.
    #[serde(serialize_with = "serialize_js_number")]
    pub milliseconds: f64,
}

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StructurePageState {
    /// The left side.
    pub left: StructureSide,
    /// The right side.
    pub right: RightChoice,
    /// The MongoDB connections, for **Connection**.
    pub connections: Vec<ConnectionChoice>,
    /// The databases of the right connection, once listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub databases: Option<Vec<String>>,
    /// Whether a comparison runs.
    pub comparing: bool,
    /// How far each side has read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    /// The detail of the work in progress, when the page has it: *Reading the structures… left 3 of 12…*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_text: Option<String>,
    /// The comparison found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ComparisonResult>,
    /// Why the comparison failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// **All** is on: what is the same is listed too.
    pub show_all: bool,
    /// The chip pressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chip: Option<DifferenceKind>,
    /// The collections folded.
    pub folded: Vec<String>,
    /// **Include drops in the script**.
    pub drops: bool,
    /// The difference selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
    /// Whether the sides are being swapped.
    pub swapping: bool,
}

/// A control of the page: its label, its tooltip, whether it can be pressed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PageControl {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    pub hint: String,
    /// Whether it can be pressed.
    pub enabled: bool,
    /// Its element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
}

/// A switch of the toolbar: a control that is on or off.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Switch {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    pub hint: String,
    /// Whether it can be pressed.
    pub enabled: bool,
    /// Whether it is on.
    pub on: bool,
}

/// A chip of a kind of difference.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Chip {
    /// The kind.
    pub kind: DifferenceKind,
    /// Its label: `3 same`.
    pub label: String,
    /// Its tooltip.
    pub hint: String,
    /// Whether it can be pressed.
    pub enabled: bool,
    /// Whether it is pressed.
    pub pressed: bool,
}

/// The left side as the page shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct LeftPart {
    /// Its label.
    pub label: String,
    /// The database.
    pub database: String,
    /// The connection's name.
    pub connection: String,
}

/// **Connection** of the right side.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ConnectionField {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    pub hint: String,
    /// The connection chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// A connection **Connection** lists.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ConnectionEntry {
    /// The connection.
    pub id: String,
    /// Its name.
    pub label: String,
    /// *same connection*, *read-only*.
    pub notes: Vec<String>,
}

/// **Database** of the right side.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DatabaseField {
    /// Its label.
    pub label: String,
    /// The database chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// The badge of a read-only right connection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ReadOnlyBadge {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    pub hint: String,
}

/// The right side as the page shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RightPart {
    /// Its label.
    pub label: String,
    /// **Connection**.
    pub connection: ConnectionField,
    /// The connections it lists.
    pub connections: Vec<ConnectionEntry>,
    /// **Database**.
    pub database: DatabaseField,
    /// The databases it lists.
    pub databases: Vec<String>,
    /// The badge of a read-only connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<ReadOnlyBadge>,
    /// Why there is nothing to choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The toolbar of the page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Toolbar {
    /// **Only differences**.
    pub only_differences: Switch,
    /// **All**.
    pub all: Switch,
    /// **Include drops in the script**.
    pub include_drops: Switch,
    /// **Copy script**.
    pub copy_script: PageControl,
    /// **Open in playground**.
    pub open_in_playground: PageControl,
    /// **Apply all…**.
    pub apply_all: PageControl,
}

/// What the page shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StructurePageView {
    /// The tab's title.
    pub title: String,
    /// The left side.
    pub left: LeftPart,
    /// ⇄.
    pub swap: PageControl,
    /// The right side.
    pub right: RightPart,
    /// What the script does.
    pub explanation: String,
    /// **Compare**.
    pub compare: PageControl,
    /// The chips, once compared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chips: Option<Vec<Chip>>,
    /// `3 differences · 0.4 s`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// What was not compared.
    pub notes: Vec<String>,
    /// The toolbar.
    pub toolbar: Toolbar,
    /// How far the comparison is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
    /// Why the comparison failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The groups of the list.
    pub groups: Vec<CollectionGroup>,
    /// The text shown in place of the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The selected difference, in the inspector island.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<DifferenceDetail>,
}

/// The tab's title: `Structure: shop`, or `Structure: shop ↔ shop2` when the right database has another name.
#[must_use]
pub fn structure_title(left: &str, right: Option<&str>) -> String {
    show::title(left, right)
}

/// The databases **Database** lists: without `admin`, `local`, `config` and the left one on its own connection.
#[must_use]
pub fn database_choices(left: &StructureSide, connection: &str, databases: &[String]) -> Vec<String> {
    let offered: Vec<&String> = databases
        .iter()
        .filter(|name| {
            !INTERNAL_DATABASES.contains(&name.as_str()) && !(connection == left.connection && **name == left.database)
        })
        .collect();
    let mut others: Vec<&String> = offered.iter().copied().filter(|name| **name != left.database).collect();
    others.sort_by(|a, b| locale_compare(a, b));
    offered.iter().copied().filter(|name| **name == left.database).chain(others).cloned().collect()
}

/// The connections **Connection** lists: the left's first, with *same connection* and *read-only*.
fn connection_choices(state: &StructurePageState) -> Vec<ConnectionEntry> {
    let first = state.connections.iter().filter(|each| each.id == state.left.connection);
    let others = state.connections.iter().filter(|each| each.id != state.left.connection);
    first
        .chain(others)
        .map(|each| {
            let mut notes = Vec::new();
            if each.id == state.left.connection {
                notes.push(show::SAME_CONNECTION.to_owned());
            }
            if each.read_only {
                notes.push(show::READ_ONLY.to_owned());
            }
            ConnectionEntry { id: each.id.clone(), label: each.name.clone(), notes }
        })
        .collect()
}

fn name_of(state: &StructurePageState, connection: Option<&str>) -> String {
    state
        .connections
        .iter()
        .find(|each| Some(each.id.as_str()) == connection)
        .map(|each| each.name.clone())
        .or_else(|| connection.map(str::to_owned))
        .unwrap_or_default()
}

fn read_only_right(state: &StructurePageState) -> Option<String> {
    let right = state.connections.iter().find(|each| Some(&each.id) == state.right.connection.as_ref())?;
    right.read_only.then(|| show::read_only_hint(&right.name))
}

fn right_part(state: &StructurePageState) -> RightPart {
    let connection = state.right.connection.as_deref();
    let databases = match (connection, &state.databases) {
        (Some(connection), Some(databases)) => database_choices(&state.left, connection, databases),
        _ => Vec::new(),
    };
    let read_only = read_only_right(state);
    let nothing = connection.is_some() && state.databases.is_some() && databases.is_empty();
    RightPart {
        label: show::RIGHT.to_owned(),
        connection: ConnectionField {
            label: show::CONNECTION.to_owned(),
            hint: show::CONNECTION_HINT.to_owned(),
            value: connection.map(str::to_owned),
        },
        connections: connection_choices(state),
        database: DatabaseField { label: show::DATABASE.to_owned(), value: state.right.database.clone() },
        databases,
        read_only: read_only.map(|hint| ReadOnlyBadge { label: show::READ_ONLY.to_owned(), hint }),
        message: nothing.then(|| show::no_other_database(&name_of(state, connection))),
    }
}

fn seconds_text(milliseconds: f64) -> String {
    format!("{} s", to_fixed(milliseconds / 1000.0, 1))
}

/// The chips, the summary and the notes, once compared.
struct Counts {
    chips: Option<Vec<Chip>>,
    summary: Option<String>,
    notes: Vec<String>,
}

fn counts_part(state: &StructurePageState) -> Counts {
    let Some(result) = &state.result else {
        return Counts { chips: None, summary: None, notes: Vec::new() };
    };
    let counts = result.comparison.counts;
    let count_of = |kind: DifferenceKind| match kind {
        DifferenceKind::Same => counts.same,
        DifferenceKind::Different => counts.different,
        DifferenceKind::OnlyLeft => counts.only_left,
        DifferenceKind::OnlyRight => counts.only_right,
    };
    let chips = DIFFERENCE_KINDS
        .iter()
        .map(|&kind| Chip {
            kind,
            label: show::chip(kind, count_of(kind)),
            hint: show::chip_hint(kind).to_owned(),
            enabled: count_of(kind) > 0,
            pressed: state.chip == Some(kind),
        })
        .collect();
    let differences = counts.different + counts.only_left + counts.only_right;
    let seconds = seconds_text(result.milliseconds);
    Counts {
        chips: Some(chips),
        summary: Some(if differences == 0 {
            show::same_structures(&seconds)
        } else {
            show::differences(differences, &seconds)
        }),
        notes: result.comparison.notes.clone(),
    }
}

fn control(label: &str, hint: &str, enabled: bool, element: Option<&str>) -> PageControl {
    PageControl { label: label.to_owned(), hint: hint.to_owned(), enabled, element: element.map(str::to_owned) }
}

fn switch(label: &str, hint: &str, on: bool) -> Switch {
    Switch { label: label.to_owned(), hint: hint.to_owned(), enabled: true, on }
}

fn toolbar_part(state: &StructurePageState) -> Toolbar {
    let show_all = state.show_all || state.chip == Some(DifferenceKind::Same);
    let has_result = state.result.is_some() && !state.comparing;
    let blocked = read_only_right(state);
    let applicable =
        state.result.as_ref().is_some_and(|result| result.comparison.differences.iter().any(is_applicable));
    let apply_enabled = has_result && blocked.is_none() && applicable;
    Toolbar {
        only_differences: switch(show::ONLY_DIFFERENCES, show::ONLY_DIFFERENCES_HINT, !show_all),
        all: switch(show::ALL, show::ALL_HINT, show_all),
        include_drops: switch(show::INCLUDE_DROPS, show::INCLUDE_DROPS_HINT, state.drops),
        copy_script: control(
            show::COPY_SCRIPT,
            show::COPY_SCRIPT_HINT,
            has_result,
            Some("structure.copy-script@toolbar"),
        ),
        open_in_playground: control(
            show::OPEN_IN_PLAYGROUND,
            show::OPEN_IN_PLAYGROUND_HINT,
            has_result,
            Some("structure.open-in-playground@toolbar"),
        ),
        apply_all: control(
            show::APPLY_ALL,
            blocked.as_deref().unwrap_or(show::APPLY_ALL_HINT),
            apply_enabled,
            Some("structure.apply@toolbar"),
        ),
    }
}

fn side_progress(progress: Option<SideProgress>) -> String {
    progress.map_or_else(|| show::UNKNOWN_PROGRESS.to_owned(), |progress| show::progress(progress.done, progress.total))
}

/// The groups of the list, the text in place of an empty one, and the detail of the selected difference.
struct ListPart {
    groups: Vec<CollectionGroup>,
    empty: Option<String>,
    detail: Option<DifferenceDetail>,
}

fn list_part(state: &StructurePageState) -> ListPart {
    let Some(result) = &state.result else {
        return ListPart { groups: Vec::new(), empty: None, detail: None };
    };
    let blocked = read_only_right(state).or_else(|| state.comparing.then(|| refusals::COMPARING.to_owned()));
    let differences = &result.comparison.differences;
    let groups = groups_of(&ListInput {
        differences,
        show_all: state.show_all || state.chip == Some(DifferenceKind::Same),
        chip: state.chip,
        folded: &state.folded,
        selected: state.selected.as_deref(),
        apply_blocked: blocked.as_deref(),
    });
    let empty = if !groups.is_empty() {
        None
    } else if state.chip.is_none() {
        Some(show::EMPTY.to_owned())
    } else {
        Some(show::NOTHING_OF_KIND.to_owned())
    };
    let selected = differences.iter().find(|difference| Some(&difference.id) == state.selected.as_ref());
    let database = state.right.database.as_deref().unwrap_or_default();
    let detail = selected.map(|selected| detail_of(selected, database, state.drops, blocked.as_deref()));
    ListPart { groups, empty, detail }
}

/// Feature: structure.show — what the page shows from its state.
#[must_use]
pub fn view(state: &StructurePageState) -> StructurePageView {
    let progress = state.comparing.then(|| {
        if state.swapping {
            show::SWAPPING.to_owned()
        } else {
            state.progress_text.clone().unwrap_or_else(|| {
                let progress = state.progress.unwrap_or_default();
                show::reading(&side_progress(progress.left), &side_progress(progress.right))
            })
        }
    });
    let chosen = state.right.connection.is_some() && state.right.database.is_some();
    let counts = counts_part(state);
    let list = list_part(state);
    StructurePageView {
        title: structure_title(&state.left.database, state.right.database.as_deref()),
        left: LeftPart {
            label: show::LEFT.to_owned(),
            database: state.left.database.clone(),
            connection: name_of(state, Some(&state.left.connection)),
        },
        swap: control(show::SWAP, show::SWAP_HINT, chosen && !state.comparing, None),
        right: right_part(state),
        explanation: show::EXPLANATION.to_owned(),
        compare: control(show::COMPARE, show::COMPARE_HINT, chosen && !state.comparing, None),
        chips: counts.chips,
        summary: counts.summary,
        notes: counts.notes,
        toolbar: toolbar_part(state),
        progress,
        error: state.error.clone(),
        groups: list.groups,
        empty: list.empty,
        detail: list.detail,
    }
}

/// The database the page is opened on: the target's, the tree node's (`{ connection, database }`), or the active tab's.
fn database_of(context: &Context, args: &JsonObject) -> Option<(ConnectionId, String)> {
    if let Target::Database { connection, database } | Target::Collection { connection, database, .. } = &context.target
    {
        return Some((connection.clone(), database.clone()));
    }
    let given = (
        args.get("connection").and_then(|value| value.as_str()),
        args.get("database").and_then(|value| value.as_str()),
    );
    if let (Some(connection), Some(database)) = given
        && !database.is_empty()
    {
        return Some((ConnectionId::from(connection), database.to_owned()));
    }
    match &active_tab_of(&context.state.tabs)?.shows {
        TabShows::Collection { connection, database, .. } => Some((connection.clone(), database.clone())),
        TabShows::Page { connection, database: Some(database), .. } => Some((connection.clone(), database.clone())),
        _ => None,
    }
}

/// Feature: structure.show — **Compare structure with…**: the page tab of the database, on the left. The page starts
/// it with `{ keep }` to keep its sides and choices with its tab (`model/memory.rs`).
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    if let Some(keep) = args.get("keep") {
        return Ok(keep_plan(context, keep));
    }
    let place = database_of(context, &args);
    let saved = place
        .as_ref()
        .and_then(|(connection, _)| context.state.connections.saved.iter().find(|each| &each.saved.id == connection));
    let Some((connection, database)) =
        place.filter(|_| saved.is_some_and(|saved| saved.saved.engine == EngineName::Mongodb))
    else {
        return Ok(run(app_plan(show::OPEN_PLAN, Vec::new(), Vec::new())));
    };
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: TabShows::Page {
                connection,
                title: structure_title(&database, None),
                page: STRUCTURE_PAGE.to_owned(),
                database: Some(database),
                of: None,
            },
            background: false,
            section: None,
            memory: None,
            draft: None,
        },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "structure.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::testing::{assert_json, context_with, difference_of, plan_of as planned};
    use crate::structure::types::StructureDifference;
    use datardo_shared::json::{Json, to_json};
    use serde_json::json;
    use std::sync::OnceLock;

    fn fixture() -> &'static Json {
        static FIXTURE: OnceLock<Json> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            serde_json::from_str(include_str!("../../tests/fixtures/structure/show.json"))
                .unwrap_or_else(|error| panic!("the fixture is JSON: {error}"))
        })
    }

    /// The view of a state of the fixture, checked against what the TypeScript drew.
    fn view_of(name: &str) -> StructurePageView {
        let recorded = &fixture()["states"][name];
        let state: StructurePageState = serde_json::from_value(recorded["state"].clone())
            .unwrap_or_else(|error| panic!("the state {name}: {error}"));
        let page = view(&state);
        assert_json(&page, &recorded["view"], name);
        page
    }

    /// The outcome of a call of the fixture, checked against what the TypeScript returned.
    fn call(name: &str) -> Outcome {
        let recorded = &fixture()["calls"][name];
        let mut context = context_with("structure.show", None);
        context.target = serde_json::from_value(recorded["target"].clone()).unwrap();
        let answers = recorded["answers"].as_object().cloned().unwrap_or_default();
        let outcome = plan(&context, &answers).unwrap();
        assert_eq!(to_json(&outcome), recorded["outcome"], "{name}");
        outcome
    }

    fn differences(name: &str) -> Vec<StructureDifference> {
        serde_json::from_value(fixture()["swap"][name].clone()).unwrap()
    }

    mod structure_show {
        use super::*;

        #[test]
        fn opens_a_tab_titled_structure_shop_on_shop_of_dev_with_connection_at_dev_marked_same_connection() {
            let outcome = call("database");
            let steps = to_json(&planned(&outcome).steps);
            assert_eq!(steps[0]["action"], "tab.open");
            assert_eq!(
                steps[0]["args"]["shows"],
                json!({ "kind": "page", "connection": "c-dev", "page": "structure", "title": "Structure: shop", "database": "shop" })
            );
            let page = view_of("chosenNothing");
            assert_eq!(page.title, "Structure: shop");
            assert_json(
                &page.left,
                &json!({ "label": "Left · model", "database": "shop", "connection": "Dev" }),
                "left",
            );
            assert_eq!(page.right.connection.value.as_deref(), Some("c-dev"));
            assert_json(
                &page.right.connections[0],
                &json!({ "id": "c-dev", "label": "Dev", "notes": ["same connection"] }),
                "first",
            );
            assert!(page.chips.is_none());
        }

        #[test]
        fn lists_the_database_with_the_left_name_first_then_by_name() {
            let left = StructureSide { connection: "c-dev".to_owned(), database: "shop".to_owned() };
            let databases = ["zeta", "admin", "alpha", "shop"].map(str::to_owned);
            assert_eq!(database_choices(&left, "c-prod", &databases), ["shop", "alpha", "zeta"]);
        }

        #[test]
        fn does_not_list_shop_itself_admin_local_and_config_on_the_same_connection() {
            let left = StructureSide { connection: "c-dev".to_owned(), database: "shop".to_owned() };
            let databases = ["admin", "config", "local", "shop", "shop_staging"].map(str::to_owned);
            assert_eq!(database_choices(&left, "c-dev", &databases), ["shop_staging"]);
            let page = view_of("noOtherDatabase");
            assert!(page.right.databases.is_empty());
            assert_eq!(page.right.message.as_deref(), Some("Dev has no other database to compare with."));
        }

        #[test]
        fn titles_the_tab_structure_shop_shop_staging_when_the_right_database_has_another_name() {
            assert_eq!(view_of("otherName").title, "Structure: shop ↔ shop_staging");
        }

        #[test]
        fn counts_the_differences_in_the_chips_and_the_summary() {
            let page = view_of("counts");
            let labels: Vec<String> = page.chips.unwrap_or_default().into_iter().map(|chip| chip.label).collect();
            assert_eq!(labels, ["31 same", "4 different", "5 only left", "3 only right"]);
            assert_eq!(page.summary.as_deref(), Some("12 differences · 0.8 s"));
        }

        #[test]
        fn says_the_structures_are_the_same_and_that_nothing_differs() {
            let page = view_of("same");
            assert_eq!(page.summary.as_deref(), Some("The structures are the same · 0.8 s"));
            assert_eq!(
                page.empty.as_deref(),
                Some("No differences: the collections, options and indexes are the same on both sides.")
            );
            let chips = page.chips.unwrap_or_default();
            assert_eq!(
                chips.iter().find(|chip| chip.kind == DifferenceKind::Different).map(|chip| chip.enabled),
                Some(false)
            );
        }

        #[test]
        fn hides_a_collection_whose_objects_are_all_the_same_with_only_differences_and_shows_it_with_all() {
            let names: Vec<String> = view_of("hidden").groups.into_iter().map(|group| group.collection).collect();
            assert_eq!(names, ["b"]);
            let all: Vec<(String, String)> =
                view_of("hiddenAll").groups.into_iter().map(|group| (group.collection, group.count)).collect();
            assert_eq!(all, [("a".to_owned(), "· same".to_owned()), ("b".to_owned(), "· 1 difference".to_owned())]);
        }

        #[test]
        fn keeps_only_the_rows_of_the_chip_pressed_and_says_when_it_has_none() {
            let page = view_of("chipOnlyRight");
            let kinds: Vec<&str> =
                page.groups.iter().flat_map(|group| group.rows.iter().map(|row| row.kind.as_str())).collect();
            assert_eq!(kinds, ["Only right", "Only right"]);
            assert!(!page.toolbar.all.on);
            assert!(view_of("chipSame").toolbar.all.on);
            assert_eq!(view_of("onlyLeftChipSame").empty.as_deref(), Some("Nothing of this kind."));
        }

        #[test]
        fn puts_apply_on_the_head_of_a_collection_with_several_differences_a_command_can_apply_else_on_the_row() {
            let groups = view_of("applied").groups;
            let orders = groups.iter().find(|group| group.collection == "orders").unwrap();
            let apply = orders.apply.as_ref().unwrap();
            assert_eq!(apply.label, "Apply…");
            assert_eq!(apply.hint, "Apply the 3 differences of orders to the right database");
            assert!(apply.enabled);
            assert_eq!(to_json(&apply.element), "structure.apply@table");
            assert_eq!(apply.chosen.len(), 3);
            let users = groups.iter().find(|group| group.collection == "users").unwrap();
            assert!(users.apply.is_none());
            assert_eq!(
                users.rows[0].apply.as_ref().map(|apply| apply.hint.as_str()),
                Some("Change the right database (after a confirmation)")
            );
            let dropped = orders.rows.iter().find(|row| row.object == "index z_1").and_then(|row| row.apply.as_ref());
            assert_eq!(
                dropped.map(|apply| apply.hint.as_str()),
                Some("Change the right database, dropping something (after a confirmation)")
            );
        }

        #[test]
        fn gives_a_difference_no_command_can_apply_no_apply_and_says_so_in_the_inspector_island() {
            let page = view_of("noCommand");
            assert!(page.groups[0].rows[0].apply.is_none());
            let detail = page.detail.unwrap();
            assert!(detail.apply.is_none());
            assert_eq!(detail.message.as_deref(), Some("No command can do this: the script says what to do"));
            assert_json(
                &detail.fields,
                &json!([{ "field": "collation", "left": "{ locale: \"fr\" }", "right": "—", "rightHint": "Missing on this side" }]),
                "fields",
            );
        }

        #[test]
        fn shows_the_definitions_of_index_status_1_and_its_steps_on_the_right() {
            let detail = view_of("status").detail.unwrap();
            assert!(detail.left.is_some());
            assert!(detail.right.is_none());
            let detail = to_json(&detail);
            assert_eq!(detail["stepsTitle"], "Steps on the right");
            assert_eq!(detail["steps"], "db.getCollection(\"orders\").createIndex({ status: 1 });\n");
            assert_eq!(
                detail["copyScript"],
                json!({ "label": "Copy script", "hint": "Copy the steps of this difference", "element": "structure.copy-script@inspector" })
            );
            assert_eq!(detail["apply"]["element"], "structure.apply@inspector");
        }

        #[test]
        fn compares_a_read_only_right_connection_copies_its_script_and_disables_every_apply() {
            let page = view_of("readOnly");
            assert_json(
                &page.right.read_only,
                &json!({ "label": "read-only", "hint": "The connection Production is read-only." }),
                "badge",
            );
            assert!(page.toolbar.copy_script.enabled);
            assert!(page.toolbar.open_in_playground.enabled);
            assert!(!page.toolbar.apply_all.enabled);
            assert_eq!(page.toolbar.apply_all.hint, "The connection Production is read-only.");
            assert_eq!(page.toolbar.apply_all.element.as_deref(), Some("structure.apply@toolbar"));
            let rows = page.groups.iter().flat_map(|group| group.rows.iter());
            assert!(rows.clone().all(|row| row.apply.as_ref().is_none_or(|apply| !apply.enabled)));
        }

        // `structure.steps` is not ported yet: the differences before and after ⇄ are those the TypeScript found.
        #[test]
        fn makes_production_the_model_after_what_was_only_left_is_only_right() {
            let before = differences("before");
            let after = differences("after");
            assert_eq!(difference_of(&before, "recent", "view", None).kind, DifferenceKind::OnlyLeft);
            assert_eq!(difference_of(&after, "recent", "view", None).kind, DifferenceKind::OnlyRight);
            assert_eq!(difference_of(&after, "legacy", "collection", None).kind, DifferenceKind::OnlyLeft);
        }

        #[test]
        fn says_how_far_each_side_has_read_while_comparing_and_disables_compare_and() {
            let page = view_of("comparing");
            assert_eq!(page.progress.as_deref(), Some("Reading the structures… left 3 of 12 collections, right …"));
            assert!(!page.compare.enabled);
            assert!(!page.swap.enabled);
            assert!(!page.toolbar.apply_all.enabled);
            assert_eq!(view_of("swapping").progress.as_deref(), Some("Swapping the sides…"));
        }

        #[test]
        fn opens_nothing_on_a_connection_that_is_not_mongodb_or_with_no_database() {
            assert!(planned(&call("app")).steps.is_empty());
        }

        // From test/unit/structure/memory.test.ts.
        #[test]
        fn opens_on_the_database_of_the_node_of_the_tree_it_was_chosen_on() {
            let steps = serde_json::to_string(&planned(&call("node")).steps).unwrap();
            assert!(steps.contains("\"page\":\"structure\""));
            assert!(steps.contains("Structure: shop"));
        }

        // From test/unit/structure/memory.test.ts.
        #[test]
        fn says_how_far_the_read_is_with_the_detail_of_its_work_in_progress() {
            assert_eq!(
                view_of("progressText").progress.as_deref(),
                Some("Reading the structures… left 3 of 12 collections, right …")
            );
        }
    }
}
