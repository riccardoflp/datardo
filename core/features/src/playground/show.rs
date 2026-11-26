//! Ported from `src/features/playground/show.ts`
//! Feature: playground.show
//!
//! The page of a playground: the script in Datardo's editor, the controls that run it, and the results of the last
//! run. Opening a playground, restoring it and making its tab active send nothing to the deployment. Ported from
//! Mongoster's `src/playground/playground.ts` (the lenses and the label of the connection) and
//! `src/playground/resultPanel.ts`.
//!
//! The **Run** buttons stand on the statements of the script, which need a parser of JavaScript the core does not
//! have (D78): the caller gives them in [`ShowInput::statements`], as the app read `playground.statements` answers
//! them (the playground's process parses the text; see [`super::statements`]).

use super::results::{ResultsInput, ResultsView, view as results_view};
use super::statements::{Statement, database_at};
use super::text::show as text_show;
use super::types::{PlaygroundTab, has_unsaved_changes, target_label};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::Json;
use datardo_shared::state::playgrounds::{PlaygroundRun, PlaygroundState};
use serde::{Deserialize, Serialize};

/// The **Run** buttons follow the text 300 ms after the last key (Datardo's choice).
pub const STATEMENTS_DELAY_MS: u64 = 300;

/// The editor and the results each start with half of the page (Datardo's choice).
pub const EDITOR_SHARE: f64 = 0.5;

/// The connection of the playground, as the tab shows it.
#[derive(Clone, Copy, Debug)]
pub struct ShowConnection<'a> {
    /// Its name.
    pub name: &'a str,
    /// Whether it is read-only.
    pub read_only: bool,
}

/// What the tab is drawn from.
#[derive(Clone, Copy, Debug)]
pub struct ShowInput<'a> {
    /// The playground tab.
    pub tab: PlaygroundTab<'a>,
    /// Its playground.
    pub playground: &'a PlaygroundState,
    /// Its connection.
    pub connection: ShowConnection<'a>,
    /// The run in progress, in this tab or another: one runs at a time (D51).
    pub running: Option<&'a PlaygroundRun>,
    /// The statements of the playground's text, as `playground.statements` finds them; none for a script that does
    /// not parse.
    pub statements: &'a [Statement],
}

/// A control of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ToolbarControl {
    /// Its label.
    pub label: String,
    /// Its element.
    pub element: String,
    /// Whether it is disabled.
    pub disabled: bool,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// The **Run** button beside the first line of a statement.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RunButton {
    /// The line, from 1.
    pub line: u64,
    /// **Run**.
    pub label: String,
    /// Its accessible name: **Run the statement at line 4**.
    pub name: String,
    /// `playground.run@editor`.
    pub element: String,
    /// Whether it is disabled.
    pub disabled: bool,
}

/// The toolbar of the playground.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ShowToolbar {
    /// **Run all**, or **Stop** while this playground runs.
    pub run: ToolbarControl,
    /// The connection and database.
    pub target: ToolbarControl,
    /// **Open…**.
    pub open: ToolbarControl,
    /// **Save**.
    pub save: ToolbarControl,
}

/// What the playground tab shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowView {
    /// The file's name, or **Playground 1**.
    pub title: String,
    /// The dot of a tab with unsaved changes.
    pub unsaved: bool,
    /// The path in the scope bar: `Local / Playground 1`.
    pub path: String,
    /// The toolbar.
    pub toolbar: ShowToolbar,
    /// The **Run** buttons.
    pub run_buttons: Vec<RunButton>,
    /// The line marked after a run that failed with a line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_line: Option<u64>,
    /// The results.
    pub results: ResultsView,
}

/// The database the button shows: that of the last `use("…")` of the script, else the default database.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn shown_database(playground: &PlaygroundState) -> String {
    let end = playground.text.encode_utf16().count() as f64;
    database_at(&playground.text, end).unwrap_or_else(|| playground.default_database.clone())
}

fn control(label: &str, element: &str, disabled: bool, tooltip: Option<&str>) -> ToolbarControl {
    ToolbarControl {
        label: label.to_owned(),
        element: element.to_owned(),
        disabled,
        tooltip: tooltip.map(str::to_owned),
    }
}

/// Feature: playground.show — what the playground tab shows.
#[must_use]
pub fn view(input: ShowInput<'_>) -> ShowView {
    let ShowInput { tab, playground, connection, running, statements } = input;
    let runs_here = running.is_some_and(|run| &run.tab == tab.id());
    let busy = running.is_some();
    let run = if runs_here {
        control(text_show::STOP, "playground.stop@toolbar", false, None)
    } else {
        control(text_show::RUN_ALL, "playground.run@toolbar", busy, Some(text_show::RUN_ALL_TOOLTIP))
    };
    ShowView {
        title: tab.title.to_owned(),
        unsaved: has_unsaved_changes(playground),
        path: format!("{} / {}", connection.name, tab.title),
        toolbar: ShowToolbar {
            run,
            target: control(
                &target_label(connection.name, &shown_database(playground), connection.read_only),
                "playground.target@toolbar",
                runs_here,
                Some(text_show::TARGET_TOOLTIP),
            ),
            open: control(text_show::OPEN, "playground.open-file@toolbar", false, None),
            save: control(
                text_show::SAVE,
                "playground.save@toolbar",
                tab.file.is_some() && !has_unsaved_changes(playground),
                None,
            ),
        },
        run_buttons: statements
            .iter()
            .map(|statement| RunButton {
                line: statement.first_line,
                label: text_show::RUN.to_owned(),
                name: text_show::run_statement(statement.first_line),
                element: "playground.run@editor".to_owned(),
                disabled: busy,
            })
            .collect(),
        failed_line: if runs_here { None } else { playground.failed_line },
        results: results_view(ResultsInput {
            result: playground.result.as_ref(),
            run: if runs_here { running } else { None },
            read_only: connection.read_only,
            layout: playground.layout,
        }),
    }
}

/// The read the editor sends its text through as it is typed: `{ tab, text, selection }`, kept by the core.
pub const EDIT_READ_ID: &str = "playground.show:edit";

fn edit_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.edit".to_owned(), args: args.clone() }))
}

fn answers_nothing(_replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::Null)
}

/// `playground.show:edit`: the playground's text and selection, as the editor has them; it answers nothing.
pub const EDIT_READ: ReadFeature =
    ReadFeature { id: EDIT_READ_ID, request: edit_request, parse: answers_nothing, after: None };

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    mod playground_show {
        use super::super::*;
        use crate::playground::testing::{first_tab, local, playground_of, playground_tab_of};
        use crate::playground::types::as_playground_tab;
        use datardo_shared::ids::{ConnectionId, TabId};
        use datardo_shared::json::to_json;
        use datardo_shared::state::playgrounds::PlaygroundState;
        use datardo_shared::state::tabs::{Tab, TabShows};
        use serde_json::json;

        const ON_LOCAL: ShowConnection<'static> = ShowConnection { name: "Local", read_only: false };

        fn tab() -> Tab {
            playground_tab_of("t1", "Playground 1", &local())
        }

        fn running(tab: TabId) -> PlaygroundRun {
            PlaygroundRun {
                tab,
                title: "Playground 1".to_owned(),
                connection: ConnectionId::from("c-local"),
                connection_name: "Local".to_owned(),
                database: "shop".to_owned(),
                started_at: 0.0,
                first_line: 1,
                waiting_for_drop: None,
            }
        }

        /// What the parser of the playground's process finds in `a = 1`: one statement.
        const ONE: [Statement; 1] = [Statement { first_line: 1, last_line: 1, start: 0, end: 5 }];

        fn shown_with(
            playground: &PlaygroundState,
            connection: ShowConnection<'_>,
            running: Option<&PlaygroundRun>,
            statements: &[Statement],
        ) -> ShowView {
            let tab = tab();
            let Some(tab) = as_playground_tab(&tab) else { panic!("Expected a playground tab") };
            view(ShowInput { tab, playground, connection, running, statements })
        }

        fn shown(playground: &PlaygroundState) -> ShowView {
            shown_with(playground, ON_LOCAL, None, &ONE)
        }

        fn with_default(text: &str, database: &str) -> PlaygroundState {
            PlaygroundState { default_database: database.to_owned(), ..playground_of(text) }
        }

        #[test]
        fn shows_the_database_of_the_last_use_on_the_button_else_the_default_database() {
            let used = with_default("use(\"shop\")\ndb.orders.find()", "test");
            assert_eq!(shown(&used).toolbar.target.label, "Local › shop");
            assert_eq!(shown(&with_default("db.orders.find()", "test")).toolbar.target.label, "Local › test");
        }

        #[test]
        fn follows_the_button_with_read_only_on_a_read_only_connection() {
            let production = ShowConnection { name: "Production", read_only: true };
            assert_eq!(
                shown_with(&playground_of("1"), production, None, &ONE).toolbar.target.label,
                "Production › shop (read-only)"
            );
        }

        #[test]
        fn has_a_run_button_on_the_first_line_of_each_statement_each_with_its_name() {
            let statements = [
                Statement { first_line: 1, last_line: 1, start: 0, end: 5 },
                Statement { first_line: 3, last_line: 3, start: 7, end: 12 },
                Statement { first_line: 4, last_line: 5, start: 13, end: 21 },
            ];
            let buttons =
                shown_with(&playground_of("a = 1\n\nb = 2\nc = [\n1]"), ON_LOCAL, None, &statements).run_buttons;
            let lines: Vec<u64> = buttons.iter().map(|each| each.line).collect();
            assert_eq!(lines, [1, 3, 4]);
            assert_eq!(
                to_json(&buttons.get(2)),
                json!({
                    "line": 4,
                    "label": "Run",
                    "name": "Run the statement at line 4",
                    "element": "playground.run@editor",
                    "disabled": false
                })
            );
        }

        #[test]
        fn has_no_run_button_for_a_script_that_does_not_parse_and_keeps_run_all() {
            let page = shown_with(&playground_of("db.orders.find({"), ON_LOCAL, None, &[]);
            assert_eq!(page.run_buttons, Vec::new());
            assert_eq!(
                to_json(&page.toolbar.run),
                json!({
                    "label": "Run all",
                    "element": "playground.run@toolbar",
                    "disabled": false,
                    "tooltip": "Run the script (Ctrl+Enter). Drops are confirmed first; nothing is recorded in the undo history."
                })
            );
        }

        #[test]
        fn shows_stop_in_the_place_of_run_all_while_it_runs_and_disables_the_run_buttons() {
            let run = running(first_tab());
            let page = shown_with(&playground_of("a = 1"), ON_LOCAL, Some(&run), &ONE);
            assert_eq!(
                to_json(&page.toolbar.run),
                json!({ "label": "Stop", "element": "playground.stop@toolbar", "disabled": false })
            );
            assert_eq!(page.run_buttons.first().map(|each| each.disabled), Some(true));
            assert!(page.toolbar.target.disabled);
            assert!(matches!(page.results, ResultsView::Running { .. }));
        }

        #[test]
        fn disables_run_all_while_another_playground_runs() {
            let run = running(TabId::from("t9"));
            let page = shown_with(&playground_of("a = 1"), ON_LOCAL, Some(&run), &ONE);
            assert_eq!(page.toolbar.run.label, "Run all");
            assert!(page.toolbar.run.disabled);
        }

        #[test]
        fn shows_the_dot_while_the_text_differs_from_the_text_it_opened_with() {
            assert!(!shown(&playground_of("a = 1")).unsaved);
            let edited = PlaygroundState { text: "a = 12".to_owned(), ..playground_of("a = 1") };
            assert!(shown(&edited).unsaved);
        }

        #[test]
        fn says_what_a_playground_does_before_the_first_run() {
            let ResultsView::Before { lines } = shown(&playground_of("a = 1")).results else {
                panic!("Expected the results before the first run")
            };
            assert_eq!(lines[0], "Run a playground with Ctrl+Enter.");
            assert!(lines[1].contains("A playground runs what its script says."));
        }

        #[test]
        fn has_the_path_in_the_scope_bar_and_the_names_of_the_toolbar() {
            let page = shown(&playground_of("a = 1"));
            assert_eq!(page.path, "Local / Playground 1");
            assert_eq!(
                page.toolbar.target.tooltip.as_deref(),
                Some("Connection and default database of this playground")
            );
            assert_eq!(
                to_json(&page.toolbar.open),
                json!({ "label": "Open…", "element": "playground.open-file@toolbar", "disabled": false })
            );
            assert_eq!(
                to_json(&page.toolbar.save),
                json!({ "label": "Save", "element": "playground.save@toolbar", "disabled": false })
            );
        }

        #[test]
        fn disables_save_on_a_saved_file_without_changes() {
            let mut saved = playground_tab_of("t1", "report.mongodb.js", &local());
            saved.shows = TabShows::Playground {
                connection: local().saved.id,
                title: "report.mongodb.js".to_owned(),
                file: Some("C:/p/report.mongodb.js".to_owned()),
            };
            let Some(tab) = as_playground_tab(&saved) else { panic!("Expected a playground tab") };
            let page = view(ShowInput {
                tab,
                playground: &playground_of("a"),
                connection: ON_LOCAL,
                running: None,
                statements: &[],
            });
            assert!(page.toolbar.save.disabled);
        }

        #[test]
        fn marks_the_line_of_a_failed_run() {
            let failed = PlaygroundState { failed_line: Some(4), ..playground_of("a = 1") };
            assert_eq!(shown(&failed).failed_line, Some(4));
        }
    }
}
