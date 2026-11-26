//! Ported from `src/features/playground/results.ts`
//! Feature: playground.results
//!
//! What a run returned, under the editor: the documents as a table or as text, a single value, the lines the script
//! printed, or the error with its line. The results of a run stay in the tab until the next run, and are not kept
//! when the tab closes or Datardo restarts. Ported from Mongoster's `src/webview/playground.ts`,
//! `src/playground/resultPanel.ts` and `src/playground/shell.ts` (`result`, `serialize`, `toPlaygroundError`).
//!
//! The TypeScript re-exports the table of [`table`], the relaxed Extended JSON of [`relaxed`] and the value of
//! [`value`]; they are used from there.

pub mod ending;
pub mod relaxed;
pub mod table;
pub mod value;

use self::relaxed::relaxed_text;
use self::table::{ResultTable, result_table};
use super::text::results as text_results;
use crate::aggregate::mongosh::format::{Layout, PRETTY_WIDTH, formatted_value};
use crate::monitor::parts::ejson::json_text;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::Json;
use datardo_shared::state::playgrounds::{PlaygroundRun, ResultLayout, RunResult, RunValue};
use serde::{Deserialize, Serialize};

/// What the results are drawn from: the last result of the tab, the run in progress of it, and the connection.
#[derive(Clone, Copy, Debug)]
pub struct ResultsInput<'a> {
    /// The last result of the tab.
    pub result: Option<&'a RunResult>,
    /// The run in progress of the tab.
    pub run: Option<&'a PlaygroundRun>,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// **Table** or **JSON**, as last chosen.
    pub layout: ResultLayout,
}

/// The element of the buttons of the toolbar of the results.
pub const TOOLBAR_ELEMENT: &str = "playground.results@toolbar";

/// The element of the link to the line of an error.
pub const LIST_ELEMENT: &str = "playground.results@list";

/// A button of the toolbar of the results.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ResultsButton {
    /// Its label.
    pub label: String,
    /// Whether it is disabled.
    pub disabled: bool,
    /// Whether it is pressed, for **Table** and **JSON**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<bool>,
    /// `playground.results@toolbar`.
    pub element: String,
}

/// What the value of the last expression shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ShownValue {
    /// The documents as a table.
    Table {
        /// The table.
        table: ResultTable,
    },
    /// A text.
    Text {
        /// The text.
        text: String,
    },
    /// A message instead of a value.
    Message {
        /// The message.
        text: String,
    },
    /// Nothing.
    None,
}

/// The link of an error to its line in the script.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ErrorLine {
    /// `line 4`.
    pub label: String,
    /// Its accessible name.
    pub name: String,
    /// The line, from 1.
    pub line: u64,
    /// `playground.results@list`.
    pub element: String,
}

/// The error of a failed or stopped run, with the link to its line in the script.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ShownError {
    /// The message.
    pub message: String,
    /// The link to its line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<ErrorLine>,
}

/// The lines the script printed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ShownOutput {
    /// **Output**.
    pub title: String,
    /// The lines.
    pub lines: Vec<String>,
}

/// The toolbar of the results.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultsToolbar {
    /// **Table**.
    pub table: ResultsButton,
    /// **JSON**.
    pub json: ResultsButton,
    /// **Copy**.
    pub copy: ResultsButton,
    /// **Copy as JSON**.
    pub copy_json: ResultsButton,
}

/// The results of one run.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownResult {
    /// `Playground 1 · Local › shop · 38 ms · 2 documents`.
    pub summary: String,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ShownError>,
    /// The lines printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<ShownOutput>,
    /// The value.
    pub value: ShownValue,
    /// The toolbar.
    pub toolbar: ResultsToolbar,
    /// What **Copy** copies: the value in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_text: Option<String>,
    /// What **Copy as JSON** copies: the value as relaxed Extended JSON, indented by two spaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_json_text: Option<String>,
}

/// What the results show.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum ResultsView {
    /// Before the first run.
    Before {
        /// What a playground does, and how to run it.
        lines: [String; 2],
    },
    /// While it runs.
    Running {
        /// `Running Playground 1 on Local › shop…`.
        running: String,
        /// The results of the run before, dimmed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<Box<ShownResult>>,
    },
    /// Once it has run.
    Done(Box<ShownResult>),
}

#[allow(clippy::cast_precision_loss)]
fn document_count(value: &RunValue) -> String {
    let RunValue::Documents { documents, more } = value else {
        return String::new();
    };
    let count = documents.len() as f64;
    format!(" · {}", if *more { text_results::first_documents(count) } else { text_results::documents(count) })
}

/// The summary: `Playground 1 · Local › shop · 38 ms · 2 documents`.
#[must_use]
pub fn summary_of(result: &RunResult) -> String {
    text_results::summary(&result.title, &result.connection_name, &result.database, result.duration_ms)
        + &document_count(&result.value)
}

fn value_json(value: &RunValue) -> Option<Json> {
    match value {
        RunValue::Documents { documents, .. } => Some(Json::Array(documents.clone())),
        RunValue::Value { value } => Some(value.clone()),
        RunValue::Text { .. } | RunValue::None => None,
    }
}

fn pretty(value: &Json) -> String {
    formatted_value(value, Layout::Pretty { width: PRETTY_WIDTH, level: None })
}

fn shown_value(result: &RunResult, layout: ResultLayout) -> ShownValue {
    if result.error.is_some() {
        return ShownValue::None;
    }
    match &result.value {
        RunValue::Documents { documents, .. } => {
            if documents.is_empty() {
                return ShownValue::Message { text: text_results::NO_DOCUMENTS.to_owned() };
            }
            match layout {
                ResultLayout::Table => ShownValue::Table { table: result_table(documents) },
                ResultLayout::Json => ShownValue::Text { text: pretty(&Json::Array(documents.clone())) },
            }
        }
        RunValue::Value { value } => ShownValue::Text { text: pretty(value) },
        RunValue::Text { text } => ShownValue::Text { text: text.clone() },
        RunValue::None => {
            if result.output.is_empty() {
                ShownValue::Message { text: text_results::NO_VALUE.to_owned() }
            } else {
                ShownValue::None
            }
        }
    }
}

fn shown_error(result: &RunResult) -> Option<ShownError> {
    let error = result.error.as_ref()?;
    Some(ShownError {
        message: error.message.clone(),
        line: error.line.map(|line| ErrorLine {
            label: text_results::line(line),
            name: text_results::SHOW_LINE.to_owned(),
            line,
            element: LIST_ELEMENT.to_owned(),
        }),
    })
}

fn button(label: &str, disabled: bool, pressed: Option<bool>) -> ResultsButton {
    ResultsButton { label: label.to_owned(), disabled, pressed, element: TOOLBAR_ELEMENT.to_owned() }
}

/// What **Copy** and **Copy as JSON** copy, when there is a value.
fn copies(result: &RunResult) -> (Option<String>, Option<String>) {
    if result.error.is_some() {
        return (None, None);
    }
    if let RunValue::Text { text } = &result.value {
        return (Some(text.clone()), Some(json_text(&Json::String(text.clone()))));
    }
    match value_json(&result.value) {
        None => (None, None),
        Some(json) => (Some(pretty(&json)), Some(relaxed_text(&json))),
    }
}

fn shown_result(result: &RunResult, layout: ResultLayout) -> ShownResult {
    let error = shown_error(result);
    let (copy_text, copy_json_text) = copies(result);
    let documents = result.error.is_none() && matches!(result.value, RunValue::Documents { .. });
    let no_value = copy_text.is_none();
    ShownResult {
        summary: summary_of(result),
        error,
        output: (!result.output.is_empty())
            .then(|| ShownOutput { title: text_results::OUTPUT.to_owned(), lines: result.output.clone() }),
        value: shown_value(result, layout),
        toolbar: ResultsToolbar {
            table: button(text_results::TABLE, !documents, Some(documents && layout == ResultLayout::Table)),
            json: button(text_results::JSON, !documents, Some(!documents || layout == ResultLayout::Json)),
            copy: button(text_results::COPY, no_value, None),
            copy_json: button(text_results::COPY_JSON, no_value, None),
        },
        copy_text,
        copy_json_text,
    }
}

/// Feature: playground.results — what the results of a playground tab show, in its state.
#[must_use]
pub fn view(input: ResultsInput<'_>) -> ResultsView {
    if let Some(run) = input.run {
        return ResultsView::Running {
            running: text_results::running(&run.title, &run.connection_name, &run.database),
            before: input.result.map(|result| Box::new(shown_result(result, input.layout))),
        };
    }
    match input.result {
        None => ResultsView::Before {
            lines: [
                text_results::BEFORE_FIRST_RUN.to_owned(),
                if input.read_only { text_results::READ_ONLY } else { text_results::WHAT_IT_DOES }.to_owned(),
            ],
        },
        Some(result) => ResultsView::Done(Box::new(shown_result(result, input.layout))),
    }
}

/// The read **Table** and **JSON** send: `{ tab, layout }`, kept for the next runs of every playground.
pub const LAYOUT_READ_ID: &str = "playground.results:layout";

fn layout_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.layout".to_owned(), args: args.clone() }))
}

fn answers_nothing(_replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::Null)
}

/// `playground.results:layout`: the layout chosen; it answers nothing.
pub const LAYOUT_READ: ReadFeature =
    ReadFeature { id: LAYOUT_READ_ID, request: layout_request, parse: answers_nothing, after: None };

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    mod playground_results {
        use super::super::relaxed::relaxed_text;
        use super::super::table::{ResultCell, result_cell, result_table};
        use super::super::value::{LastValue, result_value};
        use super::super::*;
        use crate::playground::results::ending::script_line;
        use crate::playground::runtime::printing::{PrintLayout, Printed, printed_line};
        use datardo_shared::ids::{ConnectionId, TabId};
        use datardo_shared::json::to_json;
        use datardo_shared::state::playgrounds::RunError;
        use serde_json::json;

        fn run() -> PlaygroundRun {
            PlaygroundRun {
                tab: TabId::from("t1"),
                title: "Playground 1".to_owned(),
                connection: ConnectionId::from("c-local"),
                connection_name: "Local".to_owned(),
                database: "shop".to_owned(),
                started_at: 1000.0,
                first_line: 1,
                waiting_for_drop: None,
            }
        }

        fn result() -> RunResult {
            RunResult {
                title: "Playground 1".to_owned(),
                connection_name: "Local".to_owned(),
                database: "shop".to_owned(),
                duration_ms: 38.0,
                value: RunValue::None,
                output: Vec::new(),
                error: None,
                stopped: None,
            }
        }

        fn with_value(value: RunValue) -> RunResult {
            RunResult { value, ..result() }
        }

        fn input(result: &RunResult, layout: ResultLayout) -> ResultsInput<'_> {
            ResultsInput { result: Some(result), run: None, read_only: false, layout }
        }

        fn done(shown: ResultsView) -> ShownResult {
            match shown {
                ResultsView::Done(shown) => *shown,
                other => panic!("Expected a result, got {other:?}"),
            }
        }

        fn order(n: usize) -> Json {
            json!({ "_id": { "$numberInt": n.to_string() }, "item": "pen" })
        }

        #[test]
        fn shows_the_first_200_documents_of_a_cursor_of_201_and_says_there_are_others() {
            let value = result_value(LastValue::Cursor { documents: (0..201).map(order).collect() });
            let RunValue::Documents { documents, more } = &value else { panic!("Expected documents") };
            assert!(*more);
            assert_eq!(documents.len(), 200);
            assert_eq!(
                summary_of(&with_value(value)),
                "Playground 1 · Local › shop · 38 ms · 200 documents (first 200; add .limit() or .toArray() for others)"
            );
        }

        #[test]
        fn summarizes_a_run_of_38_ms_that_returned_2_documents_and_1_document_for_one() {
            let two = result_value(LastValue::Value { value: json!([order(1), order(2)]) });
            assert_eq!(summary_of(&with_value(two)), "Playground 1 · Local › shop · 38 ms · 2 documents");
            let one = result_value(LastValue::Cursor { documents: vec![order(1)] });
            assert_eq!(summary_of(&with_value(one)), "Playground 1 · Local › shop · 38 ms · 1 document");
        }

        #[test]
        fn puts_hash_then_id_then_the_fields_as_first_met_and_leaves_a_missing_field_empty() {
            let table = result_table(&[json!({ "item": "pen", "_id": 1 }), json!({ "_id": 2, "total": 5 })]);
            assert_eq!(table.columns, ["#", "_id", "item", "total"]);
            assert_eq!(table.rows.first().and_then(|row| row.cells.get(2)), Some(&ResultCell::Empty));
            assert_eq!(table.rows.get(1).map(|row| row.number), Some(2));
        }

        #[test]
        fn shows_1_000_documents_of_a_longer_array_and_says_so() {
            let documents: Vec<Json> = (0..1500).map(order).collect();
            let table = result_table(&documents);
            assert_eq!(table.rows.len(), 1000);
            assert_eq!(table.note.as_deref(), Some("Showing 1000 of 1500 documents."));
        }

        #[test]
        fn cuts_a_cell_at_160_characters_with_the_whole_value_as_its_tooltip_after_40() {
            let long = "x".repeat(300);
            let cell = result_cell(Some(&json!(long)));
            let ResultCell::Value { text, tooltip, .. } = &cell else { panic!("Expected a value") };
            assert_eq!(text.chars().count(), 161);
            assert!(text.ends_with('…'));
            assert_eq!(tooltip.as_deref(), Some(format!("\"{long}\"").as_str()));
            assert!(to_json(&result_cell(Some(&json!("short")))).get("tooltip").is_none());
            assert_eq!(
                to_json(&result_cell(Some(&json!({ "$oid": "64b7f0c2a1b2c3d4e5f60718" })))).get("type"),
                Some(&json!("objectId"))
            );
        }

        #[test]
        fn shows_the_documents_as_mongosh_text_with_json_and_copies_them_as_relaxed_extended_json() {
            let value = result_value(LastValue::Cursor {
                documents: vec![json!({ "_id": { "$oid": "64b7f0c2a1b2c3d4e5f60718" } })],
            });
            let result = with_value(value);
            let shown = done(view(input(&result, ResultLayout::Json)));
            let ShownValue::Text { text } = &shown.value else { panic!("Expected a text") };
            assert!(text.contains("ObjectId(\"64b7f0c2a1b2c3d4e5f60718\")"));
            assert_eq!(
                shown.copy_json_text,
                Some(relaxed_text(&json!([{ "_id": { "$oid": "64b7f0c2a1b2c3d4e5f60718" } }])))
            );
            assert_eq!(relaxed_text(&json!({ "n": { "$numberInt": "5" } })), "{\n  \"n\": 5\n}");
            assert_eq!(shown.toolbar.json.pressed, Some(true));
            assert!(!shown.toolbar.copy.disabled);
        }

        #[test]
        fn shows_a_value_as_text_with_table_disabled() {
            let result = with_value(result_value(LastValue::Value { value: json!(1204) }));
            let shown = done(view(input(&result, ResultLayout::Table)));
            assert_eq!(to_json(&shown.value), json!({ "kind": "text", "text": "1204" }));
            assert!(shown.toolbar.table.disabled);
        }

        #[test]
        fn shows_a_value_that_cannot_be_bson_as_its_text() {
            let result = with_value(result_value(LastValue::Text { text: "[Function total]".to_owned() }));
            assert_eq!(
                to_json(&done(view(input(&result, ResultLayout::Table))).value),
                json!({ "kind": "text", "text": "[Function total]" })
            );
            assert_eq!(
                printed_line(&[Printed::Function { name: String::new() }], PrintLayout::Line),
                "[Function anonymous]"
            );
        }

        #[test]
        fn disables_both_copies_when_there_is_no_value_and_says_the_script_has_no_value() {
            let result = result();
            let shown = done(view(input(&result, ResultLayout::Table)));
            assert_eq!(
                to_json(&shown.value),
                json!({ "kind": "message", "text": "The script ran; its last statement has no value." })
            );
            assert!(shown.toolbar.copy.disabled);
            assert!(shown.toolbar.copy_json.disabled);
            let printed = RunResult { output: vec!["a".to_owned()], ..result };
            assert_eq!(to_json(&done(view(input(&printed, ResultLayout::Table))).value), json!({ "kind": "none" }));
        }

        #[test]
        fn says_no_documents_for_an_empty_cursor() {
            let result = with_value(result_value(LastValue::Cursor { documents: Vec::new() }));
            assert_eq!(
                to_json(&done(view(input(&result, ResultLayout::Table))).value),
                json!({ "kind": "message", "text": "No documents." })
            );
        }

        #[test]
        fn shows_the_printed_lines_under_output_printjson_on_its_own_lines() {
            let lines = vec![
                "a".to_owned(),
                printed_line(&[Printed::Value { value: json!({ "b": { "$numberInt": "1" } }) }], PrintLayout::Pretty),
            ];
            let result = RunResult { output: lines, ..result() };
            let shown = done(view(input(&result, ResultLayout::Table)));
            assert_eq!(to_json(&shown.output), json!({ "title": "Output", "lines": ["a", "{ b: 1 }"] }));
        }

        #[test]
        fn shows_an_error_with_the_link_to_its_line_in_the_script() {
            let error = RunError { message: "boom".to_owned(), line: Some(script_line(Some(2), 3).unwrap_or(0)) };
            let result = RunResult { error: Some(error), output: vec!["before".to_owned()], ..result() };
            let shown = done(view(input(&result, ResultLayout::Table)));
            assert_eq!(
                to_json(&shown.error),
                json!({
                    "message": "boom",
                    "line": {
                        "label": "line 4",
                        "name": "Show the line in the playground",
                        "line": 4,
                        "element": "playground.results@list"
                    }
                })
            );
            assert_eq!(shown.value, ShownValue::None);
            assert_eq!(shown.output.map(|output| output.lines), Some(vec!["before".to_owned()]));
        }

        #[test]
        fn says_what_a_playground_does_before_the_first_run_or_that_the_connection_is_read_only() {
            let before = ResultsInput { result: None, run: None, read_only: false, layout: ResultLayout::Table };
            assert_eq!(
                to_json(&view(before)),
                json!({
                    "state": "before",
                    "lines": [
                        "Run a playground with Ctrl+Enter.",
                        "A playground runs what its script says. Dropping a collection or a database is confirmed first; every other write runs as written. Nothing a playground does is recorded in the undo history."
                    ]
                })
            );
            let read_only = view(ResultsInput { read_only: true, ..before });
            let ResultsView::Before { lines } = read_only else { panic!("Expected before") };
            assert_eq!(
                lines[1],
                "The connection is read-only: the script can read, and every write it makes is refused."
            );
        }

        #[test]
        fn keeps_the_results_before_dimmed_while_running() {
            let run = run();
            let result = result();
            let shown = view(ResultsInput {
                run: Some(&run),
                result: Some(&result),
                read_only: false,
                layout: ResultLayout::Table,
            });
            let json = to_json(&shown);
            assert_eq!(json.get("state"), Some(&json!("running")));
            assert_eq!(json.get("running"), Some(&json!("Running Playground 1 on Local › shop…")));
            assert_eq!(json.pointer("/before/summary"), Some(&json!("Playground 1 · Local › shop · 38 ms")));
        }
    }
}
