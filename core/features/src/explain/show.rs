//! Ported from `src/features/explain/show.ts`
//! Feature: explain.show
//!
//! The Explain section of a collection tab: the summary of the explain of the query in the query bar, or of the
//! pipeline: the verdict, the numbers, the note, the suggested index, the winning plan as a tree, and the stages of the
//! pipeline after the query; or, with **Raw**, the whole output (`explain.raw`). `view` says what the section shows
//! from its state; `plan` is what Go to starts: the active collection tab shows its Explain section.

use super::raw::{RawState, RawView, view as raw_view};
use super::run::ExplainResult;
use super::suggest_index::index_keys_text;
use super::text;
use super::types::{ExplainKind, ExplainSummary, IndexKey, WinningPlanNode};
use crate::aggregate::mongosh::format::{Layout, formatted_value};
use crate::javascript::math_round;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The keys of a suggestion as `index.create` is started with them: a document of canonical Extended JSON.
pub use super::suggest_index::index_keys_document;

/// The section's tab name, as `tab.activate` takes it.
pub const EXPLAIN_SECTION: &str = "explain";

/// What the section is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainSectionState {
    /// What the query bar explains now: the query in **Find**, the pipeline in **Aggregate**.
    pub kind: ExplainKind,
    /// Whether the explain runs now.
    pub running: bool,
    /// The last explain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ExplainResult>,
    /// The message of the error of the last explain, of the query or of the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Whether the last explain was cancelled.
    pub cancelled: bool,
    /// Whether **Raw** is chosen; the choice stays while the section shows other explains.
    pub raw: bool,
    /// The rows of the raw output folded or unfolded by a click (`explain.raw`).
    pub toggled: Vec<String>,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// Whether the tab is of a view, which has no indexes of its own.
    pub view: bool,
}

/// How a mark or a stage is drawn: a warning and a good one differ by an icon as well as by color.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// A warning.
    Warning,
    /// A good one.
    Good,
    /// Neither.
    Plain,
}

/// The icon of a warning or of a good one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Icon {
    /// A warning.
    Warning,
    /// A good one.
    Check,
}

/// A mark of the verdict.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct VerdictMark {
    /// Its text.
    pub text: String,
    /// Its tone.
    pub tone: Tone,
    /// Its icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Icon>,
    /// Its hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// One row of the winning plan.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PlanRow {
    /// Its level, 0 for the stage that produces the result.
    pub depth: usize,
    /// The name of the stage, with `└ ` before it under another.
    pub stage: String,
    /// Its tone.
    pub tone: Tone,
    /// Its icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Icon>,
    /// *120 out · 120 keys · 120 docs*; empty when the explain gives none.
    pub counts: String,
    /// `indexName: "status_1"  keyPattern: { status: 1 }`, cut when drawn and whole on hover.
    pub details: String,
}

/// **Create…** of a suggestion, which starts `index.create` with the keys in their order.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CreateIndexView {
    /// *Create…*
    pub label: String,
    /// Its hint.
    pub hint: String,
    /// Always `index.create`.
    pub feature: String,
    /// The keys.
    pub keys: Vec<IndexKey>,
}

/// The suggested index and its **Create…**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SuggestionView {
    /// *Suggested index:*
    pub label: String,
    /// The keys in mongosh syntax.
    pub keys: String,
    /// Its hint.
    pub hint: String,
    /// Not on a view, nor on a read-only connection. Its card names no place for it, so it carries no element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create: Option<CreateIndexView>,
}

/// One of the numbers of the summary.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct NumberView {
    /// The number as written.
    pub value: String,
    /// What it counts.
    pub name: String,
}

/// The winning plan as the section shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct WinningPlanView {
    /// *Winning plan*
    pub title: String,
    /// Its rows.
    pub rows: Vec<PlanRow>,
}

/// A stage of the pipeline after the query, as the section shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StageAfterQueryRow {
    /// Its name.
    pub name: String,
    /// *4 out · ~2 ms*.
    pub counts: String,
}

/// The stages of the pipeline after the query, as the section shows them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StagesAfterQueryView {
    /// *Pipeline stages after the query*
    pub title: String,
    /// Its rows.
    pub rows: Vec<StageAfterQueryRow>,
}

/// The summary as the section shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryView {
    /// The marks of the verdict.
    pub verdict: Vec<VerdictMark>,
    /// The numbers.
    pub numbers: Vec<NumberView>,
    /// The note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The suggested index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<SuggestionView>,
    /// The winning plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winning_plan: Option<WinningPlanView>,
    /// The stages after the query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stages_after_query: Option<StagesAfterQueryView>,
}

/// **Raw** of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RawToggle {
    /// *Raw*, or *Summary* while the raw output is shown.
    pub label: String,
    /// Whether an explain is shown.
    pub enabled: bool,
    /// Always `explain.raw@toolbar`.
    pub element: String,
}

/// What the section says after a cancel.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelledView {
    /// *Cancelled*
    pub text: String,
    /// *Run again*
    pub run_again: String,
    /// Always `explain.run@query-bar`.
    pub element: String,
}

/// What the Explain section shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ExplainSectionView {
    /// `Explain · find`.
    pub title: String,
    /// **Raw**.
    pub raw: RawToggle,
    /// *Running explain…*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// After a cancel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<CancelledView>,
    /// The summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<SummaryView>,
    /// The raw output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<RawView>,
}

fn warning(text_of: &str, hint: &str) -> VerdictMark {
    VerdictMark {
        text: text_of.to_owned(),
        tone: Tone::Warning,
        icon: Some(Icon::Warning),
        hint: Some(hint.to_owned()),
    }
}

fn plain(text_of: String) -> VerdictMark {
    VerdictMark { text: text_of, tone: Tone::Plain, icon: None, hint: None }
}

/// The marks of the verdict, in order.
#[must_use]
pub fn verdict_of(summary: &ExplainSummary) -> Vec<VerdictMark> {
    let mut marks = Vec::new();
    if summary.collscan {
        marks.push(warning(text::verdict::COLLSCAN, text::verdict::COLLSCAN_HINT));
    }
    marks.extend(summary.indexes.iter().map(|name| VerdictMark {
        text: text::verdict::index(name),
        tone: Tone::Good,
        icon: Some(Icon::Check),
        hint: None,
    }));
    if let Some(tree) = summary.tree.as_ref().filter(|_| !summary.collscan && summary.indexes.is_empty()) {
        marks.push(plain(tree.stage.clone()));
    }
    if summary.in_memory_sort {
        marks.push(warning(text::verdict::IN_MEMORY_SORT, text::verdict::IN_MEMORY_SORT_HINT));
    }
    if summary.rejected_plans > 0.0 {
        marks.push(plain(text::verdict::rejected_plans(summary.rejected_plans)));
    }
    marks
}

fn numbers_of(summary: &ExplainSummary) -> Vec<NumberView> {
    let numbers = &summary.numbers;
    let mut shown = Vec::new();
    let mut add = |value: Option<f64>, name: &str, written: fn(f64) -> String| {
        if let Some(value) = value {
            shown.push(NumberView { value: written(value), name: name.to_owned() });
        }
    };
    add(numbers.returned, text::numbers::RETURNED, group_thousands);
    add(numbers.keys_examined, text::numbers::KEYS_EXAMINED, group_thousands);
    add(numbers.docs_examined, text::numbers::DOCS_EXAMINED, group_thousands);
    add(numbers.milliseconds, text::numbers::TIME, text::numbers::milliseconds);
    shown
}

/// The note, when the documents examined are at least ten times those returned.
#[must_use]
pub fn note_of(summary: &ExplainSummary) -> Option<String> {
    let examined = summary.numbers.docs_examined.unwrap_or(0.0);
    let returned = summary.numbers.returned.unwrap_or(0.0);
    if examined == 0.0 || examined < returned.max(1.0) * 10.0 {
        return None;
    }
    Some(if returned > 0.0 {
        text::note::per_returned(math_round(examined / returned))
    } else {
        text::note::none_returned(examined)
    })
}

fn tone_of(stage: &str) -> (Tone, Option<Icon>) {
    if stage == "COLLSCAN" || stage == "SORT" {
        return (Tone::Warning, Some(Icon::Warning));
    }
    if stage.contains("IXSCAN") || stage.contains("IDHACK") {
        (Tone::Good, Some(Icon::Check))
    } else {
        (Tone::Plain, None)
    }
}

fn joined(parts: [Option<String>; 3]) -> String {
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn counts_of(node: &WinningPlanNode) -> String {
    joined([
        node.returned.map(text::counts::out),
        node.keys_examined.map(text::counts::keys),
        node.docs_examined.map(text::counts::docs),
    ])
}

/// The rows of the winning plan: the stage that produces the result first, each input under its stage.
#[must_use]
pub fn plan_rows(node: &WinningPlanNode, depth: usize) -> Vec<PlanRow> {
    let details: Vec<String> = node
        .details
        .iter()
        .map(|detail| format!("{}: {}", detail.name, formatted_value(&detail.value, Layout::OneLine)))
        .collect();
    let (tone, icon) = tone_of(&node.stage);
    let row = PlanRow {
        depth,
        stage: if depth == 0 { node.stage.clone() } else { format!("└ {}", node.stage) },
        tone,
        icon,
        counts: counts_of(node),
        details: details.join("  "),
    };
    std::iter::once(row).chain(node.children.iter().flat_map(|child| plan_rows(child, depth + 1))).collect()
}

fn suggestion_of(state: &ExplainSectionState, keys: &[IndexKey]) -> SuggestionView {
    let create = (!state.view && !state.read_only).then(|| CreateIndexView {
        label: text::suggestion::CREATE.to_owned(),
        hint: text::suggestion::CREATE_HINT.to_owned(),
        feature: "index.create".to_owned(),
        keys: keys.to_vec(),
    });
    SuggestionView {
        label: text::suggestion::LABEL.to_owned(),
        keys: index_keys_text(keys),
        hint: text::suggestion::HINT.to_owned(),
        create,
    }
}

fn summary_view(state: &ExplainSectionState, result: &ExplainResult) -> SummaryView {
    let summary = &result.summary;
    let after: Vec<StageAfterQueryRow> = summary
        .stages_after_query
        .iter()
        .map(|stage| StageAfterQueryRow {
            name: stage.name.clone(),
            counts: joined([stage.returned.map(text::counts::out), stage.milliseconds.map(text::counts::about), None]),
        })
        .collect();
    SummaryView {
        verdict: verdict_of(summary),
        numbers: numbers_of(summary),
        note: note_of(summary),
        suggestion: result.suggestion.as_ref().map(|keys| suggestion_of(state, keys)),
        winning_plan: summary
            .tree
            .as_ref()
            .map(|tree| WinningPlanView { title: text::WINNING_PLAN.to_owned(), rows: plan_rows(tree, 0) }),
        stages_after_query: (!after.is_empty())
            .then(|| StagesAfterQueryView { title: text::STAGES_AFTER_QUERY.to_owned(), rows: after }),
    }
}

/// The error shown in place of the summary: of the query or of the server, or of the query that the explain ran.
fn error_of(state: &ExplainSectionState) -> Option<&str> {
    state.error.as_deref().or_else(|| state.result.as_ref().and_then(|result| result.failure.as_deref()))
}

/// Feature: explain.show — what the Explain section shows.
#[must_use]
pub fn view(state: &ExplainSectionState) -> ExplainSectionView {
    let shown = !state.running && !state.cancelled && error_of(state).is_none() && state.result.is_some();
    let mut section = ExplainSectionView {
        title: text::title(state.kind),
        raw: RawToggle {
            label: if state.raw { text::SUMMARY } else { text::RAW }.to_owned(),
            enabled: shown,
            element: "explain.raw@toolbar".to_owned(),
        },
        running: None,
        message: None,
        cancelled: None,
        summary: None,
        output: None,
    };
    if state.running {
        section.running = Some(text::RUNNING.to_owned());
    } else if state.cancelled {
        section.cancelled = Some(CancelledView {
            text: text::CANCELLED.to_owned(),
            run_again: text::RUN_AGAIN.to_owned(),
            element: "explain.run@query-bar".to_owned(),
        });
    } else if let Some(error) = error_of(state) {
        section.message = Some(error.to_owned());
    } else if let Some(result) = &state.result {
        if state.raw {
            section.output =
                Some(raw_view(&RawState { output: result.output.clone(), toggled: state.toggled.clone() }));
        } else {
            section.summary = Some(summary_view(state, result));
        }
    }
    section
}

fn shown_plan(title: String, steps: Vec<Step>) -> Outcome {
    run(Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after: vec![],
    })
}

/// Feature: explain.show — Go to's **Explain**: the active collection tab shows its Explain section.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(tab) = active_tab_of(&context.state.tabs) else {
        return Ok(shown_plan(text::SECTION.to_owned(), vec![]));
    };
    let TabShows::Collection { collection, .. } = &tab.shows else {
        return Ok(shown_plan(text::SECTION.to_owned(), vec![]));
    };
    let step = Step::App(AppStep {
        text: text::show::step(collection),
        on_failure: None,
        group: None,
        action: "tab.activate".to_owned(),
        args: json!({ "tab": tab.id.as_str(), "section": EXPLAIN_SECTION }),
    });
    Ok(shown_plan(text::show::plan(collection), vec![step]))
}

/// The feature, as the runner starts it.
pub const SHOW: OperationFeature = OperationFeature { id: "explain.show", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod explain_show {
        use super::super::*;
        use crate::explain::run::explain_result;
        use crate::explain::summary::explain_summary;
        use crate::explain::testing::{explain_reply, find_sorted_in_memory, find_without_index, replies};
        use crate::explain::types::ExplainNumbers;
        use datardo_shared::feature::{Platform, StartedBy};
        use datardo_shared::ids::FeatureId;
        use datardo_shared::json::{Json, to_json};
        use datardo_shared::state::initial_state;
        use datardo_shared::target::Target;
        use serde_json::json;
        use std::sync::Arc;

        fn find_args() -> Json {
            json!({ "mode": "find", "query": { "filter": "{ status: \"paid\" }" } })
        }

        fn sorted_args() -> Json {
            json!({ "mode": "find", "query": { "filter": "{ status: \"paid\" }", "sort": "{ createdAt: -1 }" } })
        }

        fn state_of(result: Option<ExplainResult>) -> ExplainSectionState {
            ExplainSectionState {
                kind: result.as_ref().map_or(ExplainKind::Find, |result| result.kind),
                running: false,
                result,
                error: None,
                cancelled: false,
                raw: false,
                toggled: vec![],
                read_only: false,
                view: false,
            }
        }

        fn parsed(output: Json, args: &Json) -> ExplainResult {
            explain_result(&replies(output), args)
        }

        fn shown_with(output: Json, args: &Json, change: impl FnOnce(&mut ExplainSectionState)) -> ExplainSectionView {
            let mut state = state_of(Some(parsed(output, args)));
            change(&mut state);
            view(&state)
        }

        fn shown_of(output: Json, args: &Json) -> ExplainSectionView {
            shown_with(output, args, |_| {})
        }

        fn summary(shown: &ExplainSectionView) -> &SummaryView {
            shown.summary.as_ref().unwrap()
        }

        fn rows(shown: &ExplainSectionView) -> &[PlanRow] {
            &summary(shown).winning_plan.as_ref().unwrap().rows
        }

        fn context_of(with_tab: bool) -> Context {
            let mut state = initial_state();
            if with_tab {
                state.tabs.tabs = vec![
                    serde_json::from_value(json!({
                        "id": "t1",
                        "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                        "lastActive": 0,
                        "loaded": true,
                    }))
                    .unwrap(),
                ];
                state.tabs.active = Some("t1".into());
            }
            Context {
                feature: FeatureId::from("explain.show"),
                now: 0.0,
                platform: Platform::Windows,
                started_by: StartedBy::User,
                place: None,
                target: Target::App,
                state: Arc::new(state),
            }
        }

        const VIEWS: &str = include_str!("../../tests/fixtures/explain/views.json");

        /// The result and the section of the case `name` are those TypeScript gives (`scripts/fixtures/explain-views.ts`).
        fn assert_as_typescript(name: &str) {
            let cases: Json = serde_json::from_str(VIEWS).unwrap();
            let case = cases.as_array().unwrap().iter().find(|case| case["name"] == name).unwrap();
            let result = parsed(case["output"].clone(), &case["args"]);
            assert_eq!(to_json(&result), case["result"], "{name}");
            let mut state = state_of(Some(result));
            state.read_only = case["overrides"]["readOnly"] == json!(true);
            state.raw = case["overrides"]["raw"] == json!(true);
            assert_eq!(to_json(&view(&state)), case["view"], "{name}");
        }

        fn steps_of(outcome: Outcome) -> Json {
            match outcome {
                Outcome::Run { plan } => to_json(&plan.steps),
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        #[test]
        fn shows_collscan_the_four_numbers_the_note_the_suggested_index_and_a_plan_of_one_row_on_a_find_without_an_index()
         {
            let shown = shown_of(explain_reply("find-collscan"), &find_args());
            assert_eq!(shown.title, "Explain · find");
            assert_eq!(
                to_json(&summary(&shown).verdict),
                json!([{
                    "text": "COLLSCAN",
                    "tone": "warning",
                    "icon": "warning",
                    "hint": "Every document of the collection is read: no index is used for the filter",
                }])
            );
            let names: Vec<&str> = summary(&shown).numbers.iter().map(|number| number.name.as_str()).collect();
            assert_eq!(names, ["returned", "keys examined", "documents examined", "time"]);
            assert_eq!(summary(&shown).note.as_deref(), Some("333 documents examined for each one returned."));
            let suggestion = summary(&shown).suggestion.as_ref().unwrap();
            assert_eq!((suggestion.label.as_str(), suggestion.keys.as_str()), ("Suggested index:", "{ status: 1 }"));
            let stages: Vec<&str> = rows(&shown).iter().map(|row| row.stage.as_str()).collect();
            assert_eq!(stages, ["COLLSCAN"]);
            assert_as_typescript("find-collscan");
        }

        #[test]
        fn shows_index_status_1_no_note_and_no_suggestion_and_fetch_with_ixscan_under_it_once_the_index_exists() {
            let shown = shown_of(explain_reply("find-ixscan"), &find_args());
            assert_eq!(
                to_json(&summary(&shown).verdict),
                json!([{ "text": "index status_1", "tone": "good", "icon": "check" }])
            );
            assert_eq!(summary(&shown).note, None);
            assert_eq!(summary(&shown).suggestion, None);
            let found: Vec<(usize, &str, Tone)> =
                rows(&shown).iter().map(|row| (row.depth, row.stage.as_str(), row.tone)).collect();
            assert_eq!(found, [(0, "FETCH", Tone::Plain), (1, "└ IXSCAN", Tone::Good)]);
            assert_eq!(rows(&shown)[1].counts, "120 out · 120 keys");
            assert!(rows(&shown)[1].details.contains("indexName: \"status_1\"  keyPattern: { status: 1 }"));
            assert_as_typescript("find-ixscan");
        }

        #[test]
        fn shows_the_numbers_3_0_1_000_and_7_ms_and_the_note_of_the_first_worked_example() {
            let shown = shown_of(find_without_index(), &find_args());
            assert_eq!(
                to_json(&summary(&shown).numbers),
                json!([
                    { "value": "3", "name": "returned" },
                    { "value": "0", "name": "keys examined" },
                    { "value": "1,000", "name": "documents examined" },
                    { "value": "7 ms", "name": "time" },
                ])
            );
            assert_eq!(summary(&shown).note.as_deref(), Some("333 documents examined for each one returned."));
            assert_as_typescript("find without index");
        }

        #[test]
        fn shows_the_marks_of_the_second_worked_example_in_order_and_its_three_rows_indented() {
            let shown = shown_of(find_sorted_in_memory(), &sorted_args());
            let marks: Vec<&str> = summary(&shown).verdict.iter().map(|mark| mark.text.as_str()).collect();
            assert_eq!(marks, ["index status_1", "in-memory sort", "1 rejected plan"]);
            let found: Vec<(usize, &str)> = rows(&shown).iter().map(|row| (row.depth, row.stage.as_str())).collect();
            assert_eq!(found, [(0, "SORT"), (1, "└ FETCH"), (2, "└ IXSCAN")]);
            assert_eq!(summary(&shown).suggestion.as_ref().unwrap().keys, "{ status: 1, createdAt: -1 }");
            assert_as_typescript("find sorted in memory");
        }

        #[test]
        fn gives_create_the_suggested_keys_in_their_order_and_directions_to_start_index_create() {
            let shown = shown_of(find_sorted_in_memory(), &sorted_args());
            assert_eq!(
                to_json(&summary(&shown).suggestion.as_ref().unwrap().create),
                json!({
                    "label": "Create…",
                    "hint": "Open the index dialog with this index ready to create",
                    "feature": "index.create",
                    "keys": [{ "field": "status", "direction": 1 }, { "field": "createdAt", "direction": -1 }],
                })
            );
        }

        #[test]
        fn shows_the_suggestion_without_create_on_a_read_only_connection_and_on_a_view() {
            let read_only = shown_with(explain_reply("find-collscan"), &find_args(), |state| state.read_only = true);
            let suggestion = summary(&read_only).suggestion.as_ref().unwrap();
            assert_eq!(suggestion.keys, "{ status: 1 }");
            assert_eq!(suggestion.create, None);
            let on_view = shown_with(explain_reply("find-collscan"), &find_args(), |state| state.view = true);
            assert_eq!(summary(&on_view).suggestion.as_ref().unwrap().create, None);
            assert_as_typescript("find-collscan read-only");
        }

        #[test]
        fn shows_a_pipeline_with_the_plan_of_its_query_and_the_stages_after_it() {
            let shown = shown_of(explain_reply("aggregate-cursor"), &json!({ "mode": "aggregate" }));
            assert_eq!(shown.title, "Explain · pipeline");
            let stages: Vec<&str> = rows(&shown).iter().map(|row| row.stage.as_str()).collect();
            assert_eq!(stages, ["COLLSCAN"]);
            let after = summary(&shown).stages_after_query.as_ref().unwrap();
            assert_eq!(after.title, "Pipeline stages after the query");
            let names: Vec<&str> = after.rows.iter().map(|row| row.name.as_str()).collect();
            assert_eq!(names, ["$addFields", "$sort"]);
            let counts = &after.rows[0].counts;
            let milliseconds = counts.strip_prefix("3 out · ~").and_then(|rest| rest.strip_suffix(" ms")).unwrap();
            assert!(!milliseconds.is_empty() && milliseconds.bytes().all(|byte| byte.is_ascii_digit()), "{counts}");
            assert_as_typescript("aggregate-cursor");
        }

        #[test]
        fn marks_each_warning_and_each_good_one_by_an_icon_as_well_as_by_its_tone() {
            let shown = shown_of(find_sorted_in_memory(), &find_args());
            let icon_of = |tone: Tone| match tone {
                Tone::Warning => Some(Icon::Warning),
                Tone::Good => Some(Icon::Check),
                Tone::Plain => None,
            };
            for mark in &summary(&shown).verdict {
                assert_eq!(mark.icon, icon_of(mark.tone));
            }
            for row in rows(&shown) {
                assert_eq!(row.icon, icon_of(row.tone));
            }
            let sort = rows(&shown).iter().find(|row| row.stage == "SORT").unwrap();
            assert_eq!((sort.tone, sort.icon), (Tone::Warning, Some(Icon::Warning)));
        }

        #[test]
        fn shows_the_first_stage_plainly_when_there_is_neither_a_collscan_nor_an_index() {
            let shown = shown_of(json!({ "queryPlanner": { "winningPlan": { "stage": "EOF" } } }), &find_args());
            assert_eq!(to_json(&summary(&shown).verdict), json!([{ "text": "EOF", "tone": "plain" }]));
        }

        #[test]
        fn writes_the_note_of_an_explain_with_none_returned_and_none_under_ten_times() {
            let base = explain_summary(&find_without_index());
            let with = |returned: Option<f64>, docs_examined: Option<f64>| ExplainSummary {
                numbers: ExplainNumbers { returned, docs_examined, ..ExplainNumbers::default() },
                ..base.clone()
            };
            assert_eq!(
                note_of(&with(Some(0.0), Some(1000.0))).as_deref(),
                Some("1,000 documents examined, none returned.")
            );
            assert_eq!(note_of(&with(Some(10.0), Some(99.0))), None);
            assert_eq!(
                note_of(&with(Some(10.0), Some(100.0))).as_deref(),
                Some("10 documents examined for each one returned.")
            );
            assert_eq!(note_of(&with(None, None)), None);
        }

        #[test]
        fn shows_running_explain_with_raw_disabled_while_the_explain_runs() {
            let shown = view(&ExplainSectionState { running: true, ..state_of(None) });
            assert_eq!(shown.running.as_deref(), Some("Running explain…"));
            assert_eq!((shown.raw.label.as_str(), shown.raw.enabled), ("Raw", false));
            assert_eq!(shown.summary, None);
        }

        #[test]
        fn shows_the_error_in_place_of_the_summary_with_raw_disabled() {
            let result = parsed(explain_reply("find-collscan"), &find_args());
            let shown = view(&ExplainSectionState {
                error: Some("unknown operator: $foo".to_owned()),
                ..state_of(Some(result))
            });
            assert_eq!(shown.message.as_deref(), Some("unknown operator: $foo"));
            assert_eq!(shown.summary, None);
            assert!(!shown.raw.enabled);
        }

        #[test]
        fn shows_cancelled_and_run_again_after_a_cancel() {
            let shown = view(&ExplainSectionState { cancelled: true, ..state_of(None) });
            assert_eq!(
                to_json(&shown.cancelled),
                json!({ "text": "Cancelled", "runAgain": "Run again", "element": "explain.run@query-bar" })
            );
        }

        #[test]
        fn shows_no_verdict_and_no_winning_plan_for_an_explain_where_nothing_is_recognized_and_raw_shows_it() {
            let output = json!({ "something": "else", "ok": 1 });
            let shown = shown_of(output.clone(), &find_args());
            assert!(summary(&shown).verdict.is_empty());
            assert_eq!(summary(&shown).winning_plan, None);
            assert_eq!(
                to_json(&shown.raw),
                json!({ "label": "Raw", "enabled": true, "element": "explain.raw@toolbar" })
            );
            let raw = shown_with(output, &find_args(), |state| state.raw = true);
            assert_eq!(raw.raw.label, "Summary");
            assert_eq!(raw.summary, None);
            assert_eq!(raw.output.unwrap().rows.len(), 4);
            assert_as_typescript("nothing recognized raw");
            assert_as_typescript("find-collscan raw");
        }

        #[test]
        fn shows_the_summary_again_the_same_as_before_after_raw_and_summary() {
            let result = parsed(explain_reply("find-ixscan-sort"), &find_args());
            let before = view(&state_of(Some(result.clone())));
            assert_eq!(view(&ExplainSectionState { raw: true, ..state_of(Some(result.clone())) }).summary, None);
            assert_eq!(view(&ExplainSectionState { raw: false, ..state_of(Some(result)) }), before);
            assert_as_typescript("find-ixscan-sort");
        }

        #[test]
        fn shows_the_explain_section_of_the_active_collection_tab() {
            let outcome = plan(&context_of(true), &Answers::new()).unwrap();
            assert_eq!(
                steps_of(outcome),
                json!([{
                    "kind": "app",
                    "text": "show the Explain section of orders",
                    "action": "tab.activate",
                    "args": { "tab": "t1", "section": "explain" },
                }])
            );
            assert_eq!(steps_of(plan(&context_of(false), &Answers::new()).unwrap()), json!([]));
        }
    }
}
