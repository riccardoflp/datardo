//! Ported from `src/features/watch/export.ts`
//! Feature: watch.export
//!
//! Writes the change events of the list to a file of JSON Lines in UTF-8, one change event as the server sent it on
//! each line, as canonical Extended JSON so that every BSON type survives, oldest first (Datardo's choice). It asks
//! which ones, **The `<shown>` shown** or **All `<n>`**, only when the toggles or the search hide some; then the file,
//! in the system's dialog for saving. The text is made when the plan is: a change event arriving during the export is
//! not in the file. The change events a pause holds are not in the list and are not written.
//!
//! Started on the page's tab, with `{ offsetMinutes }`: the time zone of the name the dialog proposes.

use super::copy_events::shown_oldest_first;
use super::page::state::{WatchPage, context_page};
use super::text::export_text;
use super::types::WatchEvent;
use crate::history::types::{number_of, object_of};
use crate::javascript::date_parts;
use crate::js_like::json_text;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::feature::{
    After, Answers, Context, Decided, FileAction, FileContent, FileStep, Level, NO_DANGER, Outcome, Plan, ReadFeature,
    ReadRequest, ReadStart, Reply, Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::text_units::is_js_space;
use serde_json::json;

/// The identifier of the read of the file's place, with the system's file dialog.
pub const FILE_READ_ID: &str = "watch.export:file";

fn two(value: u32) -> String {
    format!("{value:02}")
}

/// `20261118-101500`: the time in the time zone `offset_minutes` east of UTC.
#[must_use]
pub fn file_time(milliseconds: f64, offset_minutes: f64) -> String {
    let Some(date) = date_parts(milliseconds + offset_minutes * 60_000.0) else {
        // An invalid date, whose getters give NaN.
        return "NaNNaNNaN-NaNNaNNaN".to_owned();
    };
    let day = format!("{}{}{}", date.year, two(date.month), two(date.day));
    format!("{day}-{}{}{}", two(date.hours), two(date.minutes), two(date.seconds))
}

/// Whether a character cannot be in a file name, or is a space.
fn is_replaced(character: char) -> bool {
    is_js_space(character) || matches!(character, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// A name as a part of a file name: the characters a file name cannot hold, and spaces, as `-`.
#[must_use]
pub fn file_name_part(name: &str) -> String {
    let mut part = String::with_capacity(name.len());
    let mut in_run = false;
    for character in name.chars() {
        if is_replaced(character) {
            if !in_run {
                part.push('-');
            }
            in_run = true;
        } else {
            part.push(character);
            in_run = false;
        }
    }
    let part = part.trim_matches('-');
    if part.is_empty() { "deployment".to_owned() } else { part.to_owned() }
}

/// The name the dialog proposes: `watch-<collection, database or connection>-<yyyyMMdd-HHmmss>.jsonl`.
#[must_use]
pub fn export_file_name(watched_name: &str, now: f64, offset_minutes: f64) -> String {
    format!("watch-{}-{}.jsonl", file_name_part(watched_name), file_time(now, offset_minutes))
}

/// The text of the file: one change event on each line, as canonical Extended JSON, oldest first.
#[must_use]
pub fn json_lines(events: &[WatchEvent]) -> String {
    events.iter().map(|event| format!("{}\n", json_text(&Json::Object(event.event.clone())))).collect()
}

#[allow(clippy::cast_precision_loss)]
fn which_question(shown: usize, all: usize) -> Outcome {
    let choice = |value: &str, label: String| Choice {
        value: value.to_owned(),
        label,
        description: None,
        color: None,
        element: None,
    };
    ask(Question {
        title: export_text::TITLE.to_owned(),
        text: None,
        button: export_text::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "which".to_owned(),
            label: export_text::WHICH.to_owned(),
            choices: vec![
                choice("shown", export_text::shown(shown as f64)),
                choice("all", export_text::all(all as f64)),
            ],
            default: Some("shown".to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// The file step: `write C:\exports\watch-orders-20261118-101500.jsonl`, its writer given the text.
#[must_use]
pub fn export_step(path: &str, events: &[WatchEvent]) -> FileStep {
    FileStep {
        text: step_text(StepToWrite::File { action: FileAction::Write, path }, None),
        on_failure: None,
        group: None,
        action: FileAction::Write,
        path: path.to_owned(),
        content: Some(FileContent { writer: "watch.export".to_owned(), args: json!({ "text": json_lines(events) }) }),
    }
}

fn watched_name(context: &Context, page: &WatchPage) -> String {
    let watched = &page.watched;
    let connection = saved_connection(&context.state.connections, &ConnectionId::from(watched.connection.as_str()))
        .map(|saved| saved.saved.name.clone());
    watched
        .collection
        .clone()
        .or_else(|| watched.database.clone())
        .or(connection)
        .unwrap_or_else(|| watched.connection.clone())
}

/// Feature: watch.export — which ones when some are hidden, the file, then `write <file>`.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(page) = context_page(context).map(|(_, page)| page).filter(|page| !page.events.is_empty()) else {
        return Ok(refuse("watch.export/nothing-to-export", export_text::NOTHING));
    };
    let shown = shown_oldest_first(page);
    let hides = shown.len() < page.events.len();
    let which = answers.get("which");
    if hides && which.is_none() {
        return Ok(which_question(shown.len(), page.events.len()));
    }
    let events = if hides && which.and_then(Json::as_str) == Some("shown") { shown } else { page.events.clone() };
    let Some(file) = answers.get("file") else {
        let offset = number_of(object_of(answers.get("args")).get("offsetMinutes")).unwrap_or(0.0);
        let name = export_file_name(&watched_name(context, page), context.now, offset);
        return Ok(need_read("file", FILE_READ_ID, json!({ "mode": "save", "name": name })));
    };
    let file = file.as_str();
    #[allow(clippy::cast_precision_loss)]
    let count = events.len() as f64;
    Ok(run(Plan {
        title: export_text::TITLE.to_owned(),
        steps: file.map(|file| Step::File(export_step(file, &events))).into_iter().collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: export_text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: file
            .map(|file| After::Notify {
                level: Level::Success,
                text: export_text::done(count, file),
                actions: None,
                details: None,
                element: None,
            })
            .into_iter()
            .collect(),
    }))
}

fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "watch.choose-file".to_owned(), args: args.clone() }))
}

fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(path)) => Json::String(path),
        _ => Json::Null,
    })
}

/// `watch.export:file`: the system's save dialog, an app read that answers the path, or null when it was closed.
pub const FILE_READ: ReadFeature = ReadFeature { id: "watch.export:file", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod watch_export {
        use super::super::*;
        use crate::watch::page::state::{default_memory, new_page};
        use crate::watch::testing::{on_page, orders, outcome_json, page_of, typescript_outcome};
        use crate::watch::types::EventCategory;
        use datardo_shared::feature::first_answers;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn answers(value: Json) -> Answers {
            value.as_object().cloned().unwrap_or_default()
        }

        fn page() -> WatchPage {
            page_of(&["1", "2-delete", "3"], vec![])
        }

        fn file_text(outcome: Outcome) -> String {
            let Outcome::Run { plan } = outcome else {
                panic!("Expected a plan, got {outcome:?}");
            };
            match plan.steps.first() {
                Some(Step::File(step)) => step.content.as_ref().unwrap().args["text"].as_str().unwrap().to_owned(),
                other => panic!("Expected a file step, got {other:?}"),
            }
        }

        #[test]
        fn refuses_an_empty_list() {
            let outcome =
                plan(&on_page("watch.export", new_page(orders(), default_memory())), &Answers::new()).unwrap();
            assert_eq!(
                outcome_json(&outcome),
                json!({
                    "kind": "refuse",
                    "code": "watch.export/nothing-to-export",
                    "message": "There is no change event to export.",
                })
            );
            assert_eq!(outcome_json(&outcome), typescript_outcome("export empty"));
        }

        #[test]
        fn asks_only_for_the_file_when_nothing_is_hidden_then_writes_one_change_event_a_line_oldest_first() {
            let context = on_page("watch.export", page());
            let read = plan(&context, &first_answers(json!({ "offsetMinutes": 60 }))).unwrap();
            assert_eq!(
                outcome_json(&read),
                json!({
                    "kind": "read",
                    "need": {
                        "key": "file",
                        "read": "watch.export:file",
                        "args": { "mode": "save", "name": "watch-orders-20251117-182000.jsonl" },
                    },
                })
            );
            assert_eq!(outcome_json(&read), typescript_outcome("export file"));
            let written = plan(&context, &answers(json!({ "file": "C:\\exports\\watch-orders.jsonl" }))).unwrap();
            assert_eq!(outcome_json(&written), typescript_outcome("export write"));
            let Outcome::Run { plan: shown } = &written else {
                panic!("Expected a plan, got {written:?}");
            };
            assert_eq!(shown.steps[0].text(), "write C:\\exports\\watch-orders.jsonl");
            let text = file_text(written.clone());
            let lines: Vec<&str> = text.trim_end().split('\n').collect();
            assert_eq!(lines.len(), 3);
            let first: Json = serde_json::from_str(lines[0]).unwrap();
            assert_eq!(first["_id"], json!({ "_data": "token-1" }));
            assert_eq!(
                to_json(&shown.after),
                json!([{
                    "kind": "notify",
                    "level": "success",
                    "text": "Exported 3 change events to C:\\exports\\watch-orders.jsonl",
                }])
            );
        }

        #[test]
        fn asks_which_ones_when_the_toggles_hide_some_and_writes_the_hidden_only_with_all() {
            let hiding = WatchPage { hidden_types: vec![EventCategory::Delete], ..page() };
            let context = on_page("watch.export", hiding);
            let asked = plan(&context, &Answers::new()).unwrap();
            assert_eq!(outcome_json(&asked), typescript_outcome("export which"));
            let choices = &outcome_json(&asked)["question"]["fields"][0]["choices"];
            assert_eq!(choices[0]["label"], "The 2 shown");
            assert_eq!(choices[1]["label"], "All 3");
            let shown = plan(&context, &answers(json!({ "which": "shown", "file": "f.jsonl" }))).unwrap();
            assert_eq!(outcome_json(&shown), typescript_outcome("export shown"));
            assert!(!file_text(shown).contains("token-2"));
            let all = plan(&context, &answers(json!({ "which": "all", "file": "f.jsonl" }))).unwrap();
            assert_eq!(outcome_json(&all), typescript_outcome("export all"));
            assert!(file_text(all).contains("token-2"));
        }

        #[test]
        fn keeps_every_type_as_canonical_extended_json() {
            let context = on_page("watch.export", page_of(&["4-update-long"], vec![]));
            let outcome = plan(&context, &answers(json!({ "file": "f.jsonl" }))).unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("export long"));
            let text = file_text(outcome);
            assert!(text.contains("{\"$numberLong\":\"5\"}"));
            assert!(text.contains("\"wallTime\":{\"$date\":{\"$numberLong\":\"1763400000004\"}}"));
            assert_eq!(export_file_name("Local", 0.0, 0.0), "watch-Local-19700101-000000.jsonl");
        }
    }
}
