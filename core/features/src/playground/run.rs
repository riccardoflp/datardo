//! Ported from `src/features/playground/run.ts`
//! Feature: playground.run — runs the whole script, the selected lines or one statement on the playground's
//! connection, in a process of its own (D40, D51, D78, T6), and shows what it returned. The plan is one app step,
//! `run <title> on <connection> › <database>`, which the core carries out until the run ends: it starts a process for
//! the run with the text to run, answers each call the script makes after the check of `playground.writes`, and ends
//! the process when the script ends or is stopped. Ported from Mongoster's `src/playground/playground.ts`
//! (`Playgrounds.run`) and `src/playground/shell.ts` (`runPlayground`).
//!
//! Where the TypeScript parsed JavaScript (D78, Q150: the core does not):
//!
//! - the text is not rewritten here: the step carries it as written (`args.text`, in place of `args.code` or
//!   `args.error`), and the process of the run rewrites it first (`playground.rewrite`); a text that does not parse
//!   ends the run at once, its result the syntax error on the line of the script, as before;
//! - **Run statement** needs the statements of the script: the plan asks for them first, with the app read
//!   `playground.run:statements` (action `playground.statements`, `{ text }`), which the core answers through the
//!   playground's process (`[]` for a script that does not parse); the rest of the plan is as in TypeScript.

use super::plans::common::{app_step, mongo_connection};
use super::statements::{Statement, database_of_part, line_of, line_starts, statement_at_caret, statement_on_line};
use datardo_shared::js::utf16_slice;
use super::target::{TargetChoice, TargetFeature, chosen_target};
use super::text::{run as text_run, target as text_target};
use super::types::{PlaygroundTab, playground_of, run_in_progress, start_args, started_tab};
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply,
    Step, Undo, need_read, refuse, run,
};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::connection_state;
use datardo_shared::state::playgrounds::{PlaygroundState, RunPart};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The read that connects the playground's connection before a run when it is not connected: null, or the error.
pub const CONNECT_READ_ID: &str = "playground.run:connect";

/// The read of the statements of the script, for **Run statement**: what `playground.statements` finds, from the
/// playground's process.
pub const STATEMENTS_READ_ID: &str = "playground.run:statements";

/// The words that make the tree and the open pages of the connection be read again after a run:
/// `/insert|update|replace|delete|drop|create|rename|bulkWrite|findOneAnd/u`.
const WRITE_WORDS: [&str; 9] =
    ["insert", "update", "replace", "delete", "drop", "create", "rename", "bulkWrite", "findOneAnd"];

/// Whether a text holds a word of writing.
fn writes(text: &str) -> bool {
    WRITE_WORDS.iter().any(|word| text.contains(word))
}

/// What a run runs: the text, where it starts in the script, its title, and the database it starts on.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunText {
    /// The text.
    pub text: String,
    /// The line of the script it starts on, from 1.
    pub first_line: u64,
    /// The title of the run.
    pub title: String,
    /// The database it starts on.
    pub database: String,
}

/// A range of the text, as offsets in UTF-16 code units; `from` is before `to`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Range {
    /// Where it starts.
    pub from: f64,
    /// Where it ends.
    pub to: f64,
}

/// Where the part to run is: the selection (from the editor, or as it last reported it), a line, the caret.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Where {
    /// The selection.
    pub selection: Option<Range>,
    /// The line of a **Run** button.
    pub line: Option<f64>,
    /// The caret.
    pub caret: Option<f64>,
}

/// What a run is titled and runs on by default.
#[derive(Clone, Copy, Debug)]
pub struct RunContext<'a> {
    /// The title of the playground.
    pub title: &'a str,
    /// The database it runs on until its script calls `use("…")`.
    pub default_database: &'a str,
}

fn where_of(args: &JsonObject, playground: &PlaygroundState) -> Where {
    let given = args.get("selection").filter(|value| !value.is_null());
    let kept = playground.selection.map(|range| json!({ "from": range.from, "to": range.to }));
    let selection = match given {
        Some(value) => range_of(value),
        None => kept.as_ref().and_then(range_of),
    };
    Where { selection, line: args.get("line").and_then(Json::as_f64), caret: args.get("caret").and_then(Json::as_f64) }
}

fn part_of(answers: &Answers) -> RunPart {
    let part = match answers.get("args") {
        Some(Json::String(part)) => Some(part.clone()),
        _ => start_args(answers).get("part").and_then(Json::as_str).map(str::to_owned),
    };
    match part.as_deref() {
        Some("selection") => RunPart::Selection,
        Some("statement") => RunPart::Statement,
        _ => RunPart::All,
    }
}

fn range_of(value: &Json) -> Option<Range> {
    let range = value.as_object()?;
    let from = range.get("from")?.as_f64()?;
    let to = range.get("to")?.as_f64()?;
    (from < to).then_some(Range { from, to })
}

fn piece(source: &str, range: Range, context: RunContext<'_>) -> RunText {
    let starts = line_starts(source);
    let first = line_of(&starts, range.from);
    let last = line_of(&starts, range.from.max(range.to - 1.0));
    RunText {
        text: utf16_slice(source, range.from, range.to),
        first_line: first,
        title: text_run::lines(context.title, first, last),
        database: database_of_part(source, range.from, context.default_database),
    }
}

/// The text a run runs: the whole script (**Run all**, or `Ctrl+Enter` with nothing selected), the selected text, or
/// the statement of a **Run** button (`line`) or at the caret, among the `statements` of the script. A part runs on
/// the database of the last `use("…")` written before it, although that line is not run.
#[must_use]
pub fn run_text(
    source: &str,
    part: RunPart,
    place: Where,
    context: RunContext<'_>,
    statements: &[Statement],
) -> RunText {
    let whole = || RunText {
        text: source.to_owned(),
        first_line: 1,
        title: context.title.to_owned(),
        database: context.default_database.to_owned(),
    };
    match part {
        RunPart::Selection => place.selection.map_or_else(whole, |selection| piece(source, selection, context)),
        RunPart::Statement => {
            let caret_line = place.caret.map_or(1, |caret| line_of(&line_starts(source), caret));
            let statement = match place.line {
                None => statement_at_caret(statements, caret_line),
                // Only a whole line is the line of a Run button.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                Some(line) if line >= 0.0 && line.fract() == 0.0 => statement_on_line(statements, line as u64),
                Some(_) => None,
            };
            #[allow(clippy::cast_precision_loss)]
            statement.map_or_else(whole, |statement| {
                piece(source, Range { from: statement.start as f64, to: statement.end as f64 }, context)
            })
        }
        RunPart::All => whole(),
    }
}

/// The arguments of the run step: the text to run, as written, which the process of the run rewrites first.
fn run_args(tab: &PlaygroundTab<'_>, connection: &ConnectionView, ran: &RunText) -> Json {
    json!({
        "tab": tab.id(),
        "title": ran.title,
        "connection": connection.saved.id,
        "database": ran.database,
        "firstLine": ran.first_line,
        "text": ran.text,
        "writes": writes(&ran.text),
    })
}

/// The statements the read `playground.run:statements` answered; none when it answered something else.
fn statements_of(answer: &Json) -> Vec<Statement> {
    serde_json::from_value(answer.clone()).unwrap_or_default()
}

/// Feature: playground.run — `run <title> on <connection> › <database>`, the run of the active playground (or of
/// `args.tab`): `args` is the variant of the command (`all`, `selection`, `statement`), or `{ part, tab, text,
/// selection, caret, line }` from the editor. One playground runs at a time (D51).
///
/// # Errors
/// When the answer of the read of the databases is not what the read gives.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let tab = started_tab(context, &args);
    let playground = tab.and_then(|tab| playground_of(&context.state, tab.id()));
    let (Some(tab), Some(playground)) = (tab, playground) else {
        return Ok(refuse("playground.run/no-playground", text_run::NO_PLAYGROUND));
    };
    if run_in_progress(&context.state).is_some() {
        return Ok(refuse("playground.run/running", text_run::RUNNING));
    }
    let mut steps: Vec<Step> = Vec::new();
    let mut default_database = playground.default_database.clone();
    let connection = match mongo_connection(&context.state, Some(tab.connection.as_str())) {
        Some(connection) => connection,
        None => {
            let (connection, database) = match chosen_target(&context.state, answers, None, TargetFeature::Run)? {
                TargetChoice::Outcome(outcome) => return Ok(outcome),
                TargetChoice::Chosen { connection, database } => (connection, database),
            };
            default_database = database;
            steps.push(app_step(
                text_target::step(tab.title, &connection.saved.name, &default_database),
                "playground.set-target",
                json!({ "tab": tab.id(), "connection": connection.saved.id, "database": default_database }),
            ));
            connection
        }
    };
    if connection_state(&context.state.connections, &connection.saved.id) != ConnectionStateName::Connected {
        match answers.get("connected") {
            None => {
                return Ok(need_read("connected", CONNECT_READ_ID, json!({ "connection": connection.saved.id })));
            }
            Some(Json::String(error)) => {
                return Ok(refuse(
                    "playground.run/not-connected",
                    text_run::not_connected(&connection.saved.name, error),
                ));
            }
            Some(_) => {}
        }
    }
    let source = args.get("text").and_then(Json::as_str).unwrap_or(&playground.text);
    let part = part_of(answers);
    let statements = match (part, answers.get("statements")) {
        (RunPart::Statement, None) => {
            return Ok(need_read("statements", STATEMENTS_READ_ID, json!({ "text": source })));
        }
        (RunPart::Statement, Some(answer)) => statements_of(answer),
        _ => Vec::new(),
    };
    let ran = run_text(
        source,
        part,
        where_of(&args, playground),
        RunContext { title: tab.title, default_database: &default_database },
        &statements,
    );
    let step_args = run_args(&tab, connection, &ran);
    steps.push(app_step(
        text_run::step(&ran.title, &connection.saved.name, &ran.database),
        "playground.run",
        step_args,
    ));
    Ok(run(Plan {
        title: ran.title,
        steps,
        danger: Danger::None,
        touches: None,
        undo: Undo::Cannot { cannot: text_run::CANNOT_UNDO.to_owned() },
        // The writes are published call by call, by `oplog.playground-writes`, not by the runner after the step.
        publishes: false,
        // The step returns once the run has started: the host reads the tree again when the run ends (`args.writes`).
        after: Vec::new(),
    }))
}

/// playground.run.
pub const RUN: OperationFeature = OperationFeature { id: "playground.run", plan };

fn connect_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.connect".to_owned(), args: args.clone() }))
}

fn connect_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(error)) => Json::String(error),
        _ => Json::Null,
    })
}

/// The read that connects the connection: an app read that answers null once connected, or the error's text.
pub const CONNECT_READ: ReadFeature =
    ReadFeature { id: CONNECT_READ_ID, request: connect_request, parse: connect_parse, after: None };

fn statements_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.statements".to_owned(), args: args.clone() }))
}

fn statements_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let statements = replies.first().map(|reply| statements_of(&reply.to_json())).unwrap_or_default();
    Ok(serde_json::to_value(statements)?)
}

/// The read of the statements of a script (`{ text }`): an app read the core answers through the playground's
/// process, which parses the text as `playground.statements` does; `[]` for a script that does not parse.
pub const STATEMENTS_READ: ReadFeature =
    ReadFeature { id: STATEMENTS_READ_ID, request: statements_request, parse: statements_parse, after: None };

#[cfg(test)]
mod tests {
    mod playground_run {
        use super::super::*;
        use crate::playground::testing::{
            Setup, answers, args_of, cache, context_of, first_tab, local, plan_of, playground_of, playground_tab_of,
            production, question_of, state_of, with_playground, with_playground_state,
        };
        use datardo_shared::feature::{Outcome, ReadNeed};
        use datardo_shared::ids::{ConnectionId, FeatureId, TabId};
        use datardo_shared::state::Record;
        use datardo_shared::state::playgrounds::PlaygroundRun;

        const SCRIPT: &str = "use(\"shop\");\n\nconst a = 1;\ndb.orders\n  .find({})\nprint(a);";

        /// The statements of [`SCRIPT`], as the playground's process finds them.
        const SCRIPT_STATEMENTS: [Statement; 4] = [
            Statement { first_line: 1, last_line: 1, start: 0, end: 12 },
            Statement { first_line: 3, last_line: 3, start: 14, end: 26 },
            Statement { first_line: 4, last_line: 5, start: 27, end: 48 },
            Statement { first_line: 6, last_line: 6, start: 49, end: 58 },
        ];

        #[allow(clippy::cast_precision_loss)]
        fn offset_of_line(source: &str, line: usize) -> f64 {
            let before: Vec<&str> = source.split('\n').take(line - 1).collect();
            (before.join("\n").encode_utf16().count() + usize::from(line > 1)) as f64
        }

        fn running() -> PlaygroundRun {
            PlaygroundRun {
                tab: TabId::from("t2"),
                title: "Playground 2".into(),
                connection: ConnectionId::from("c-local"),
                connection_name: "Local".into(),
                database: "shop".into(),
                started_at: 0.0,
                first_line: 1,
                waiting_for_drop: None,
            }
        }

        fn planned(state: datardo_shared::state::AppState, given: Json) -> Outcome {
            plan(&context_of("playground.run", state), &answers(given))
                .unwrap_or_else(|failure| refuse("failure", failure.message))
        }

        #[test]
        fn runs_the_whole_script_with_run_all_titled_playground_1() {
            let found = plan_of(planned(with_playground(SCRIPT), json!({ "args": "all" })));
            assert_eq!(found.title, "Playground 1");
            assert_eq!(found.steps.len(), 1);
            assert_eq!(found.steps.first().map(Step::text), Some("run Playground 1 on Local › shop"));
            assert_eq!(
                args_of(&found, "playground.run"),
                json!({
                    "tab": "t1",
                    "title": "Playground 1",
                    "connection": "c-local",
                    "database": "shop",
                    "firstLine": 1,
                    "text": SCRIPT,
                    "writes": false,
                })
            );
            assert_eq!(found.danger, Danger::None);
            assert!(!found.publishes);
        }

        #[test]
        fn runs_the_selected_lines_3_to_5_alone_titled_with_their_lines() {
            let selection = json!({ "from": offset_of_line(SCRIPT, 3), "to": offset_of_line(SCRIPT, 6) - 1.0 });
            let found = plan_of(planned(
                with_playground(SCRIPT),
                json!({ "args": { "part": "selection", "selection": selection } }),
            ));
            assert_eq!(found.title, "Playground 1 (lines 3–5)");
            let args = args_of(&found, "playground.run");
            assert_eq!(args.get("firstLine"), Some(&json!(3)));
            assert_eq!(args.get("database"), Some(&json!("shop")));
        }

        #[test]
        fn titles_a_selection_inside_line_4_with_its_one_line() {
            let from = offset_of_line(SCRIPT, 4);
            let ran = run_text(
                SCRIPT,
                RunPart::Selection,
                Where { selection: Some(Range { from, to: from + 2.0 }), ..Where::default() },
                RunContext { title: "Playground 1", default_database: &playground_of(SCRIPT).default_database },
                &[],
            );
            assert_eq!((ran.title.as_str(), ran.text.as_str(), ran.first_line), ("Playground 1 (line 4)", "db", 4));
        }

        #[test]
        fn runs_the_statement_of_a_run_button_alone_on_the_database_of_the_use_before_it() {
            let ran = run_text(
                SCRIPT,
                RunPart::Statement,
                Where { line: Some(4.0), ..Where::default() },
                RunContext { title: "Playground 1", default_database: "test" },
                &SCRIPT_STATEMENTS,
            );
            assert_eq!(
                ran,
                RunText {
                    text: "db.orders\n  .find({})".into(),
                    first_line: 4,
                    title: "Playground 1 (lines 4–5)".into(),
                    database: "shop".into(),
                }
            );
        }

        #[test]
        fn runs_a_statement_on_the_default_database_without_a_use_before_it() {
            let source = "db.orders.find()\nuse(\"shop\")";
            let statements = [
                Statement { first_line: 1, last_line: 1, start: 0, end: 16 },
                Statement { first_line: 2, last_line: 2, start: 17, end: 28 },
            ];
            let ran = run_text(
                source,
                RunPart::Statement,
                Where { caret: Some(0.0), ..Where::default() },
                RunContext { title: "Playground 1", default_database: "test" },
                &statements,
            );
            assert_eq!(ran.database, "test");
        }

        #[test]
        fn runs_the_whole_script_with_ctrl_enter_when_nothing_is_selected() {
            let found = plan_of(planned(with_playground(SCRIPT), json!({ "args": "selection" })));
            assert_eq!(found.title, "Playground 1");
        }

        #[test]
        fn starts_the_process_with_the_text_as_written_which_rewrites_it_and_reports_a_syntax_error() {
            // The TypeScript made the syntax error the result here; the process of the run does it now (rewrite.rs).
            let broken = "a = 1;\n\ndb.orders.find({";
            let args = args_of(&plan_of(planned(with_playground(broken), json!({}))), "playground.run");
            assert_eq!(args.get("code"), None);
            assert_eq!(args.get("error"), None);
            assert_eq!(args.get("text"), Some(&json!(broken)));
        }

        #[test]
        fn asks_for_the_statements_of_the_script_before_running_a_statement() {
            let state = with_playground(SCRIPT);
            assert_eq!(
                planned(state.clone(), json!({ "args": { "part": "statement", "line": 4 } })),
                Outcome::Read {
                    need: ReadNeed {
                        key: "statements".into(),
                        read: FeatureId::from("playground.run:statements"),
                        args: json!({ "text": SCRIPT }),
                    }
                }
            );
            let found = plan_of(planned(
                state,
                json!({ "args": { "part": "statement", "line": 4 }, "statements": SCRIPT_STATEMENTS }),
            ));
            assert_eq!(found.title, "Playground 1 (lines 4–5)");
            assert_eq!(args_of(&found, "playground.run").get("text"), Some(&json!("db.orders\n  .find({})")));
            let parsed = (STATEMENTS_READ.parse)(&[Reply::App(json!(SCRIPT_STATEMENTS))], &json!({}));
            assert_eq!(parsed.ok(), Some(json!(SCRIPT_STATEMENTS)));
            assert_eq!((STATEMENTS_READ.parse)(&[Reply::App(json!("x"))], &json!({})).ok(), Some(json!([])));
        }

        #[test]
        fn reads_the_tree_again_after_a_text_that_writes_and_not_after_one_that_reads() {
            let writing = plan_of(planned(with_playground("db.orders.insertOne({ _id: 1 })"), json!({})));
            assert_eq!(args_of(&writing, "playground.run").get("writes"), Some(&json!(true)));
            let reading = plan_of(planned(with_playground("db.orders.find()"), json!({})));
            assert_eq!(args_of(&reading, "playground.run").get("writes"), Some(&json!(false)));
        }

        #[test]
        fn refuses_with_no_playground_tab_active() {
            assert_eq!(
                planned(state_of(Setup::default()), json!({ "args": "all" })),
                refuse("playground.run/no-playground", "Open a playground to run it: New playground creates one.")
            );
        }

        #[test]
        fn refuses_a_second_run_while_one_is_in_progress_in_another_tab() {
            let mut playgrounds = Record::new();
            playgrounds.insert(first_tab().as_str(), playground_of("1"));
            let mut second = playground_of("2");
            second.tab = TabId::from("t2");
            second.run = Some(running());
            playgrounds.insert("t2", second);
            let state = state_of(Setup {
                tabs: vec![
                    playground_tab_of("t1", "Playground 1", &local()),
                    playground_tab_of("t2", "Playground 2", &local()),
                ],
                playgrounds,
                ..Setup::default()
            });
            assert_eq!(planned(state, json!({})), refuse("playground.run/running", "A playground is already running."));
        }

        #[test]
        fn connects_a_connection_that_is_not_connected_first_and_refuses_when_it_cannot() {
            let state = with_playground_state(playground_of("1"), Setup { connected: Vec::new(), ..Setup::default() });
            assert_eq!(
                planned(state.clone(), json!({})),
                Outcome::Read {
                    need: ReadNeed {
                        key: "connected".into(),
                        read: FeatureId::from("playground.run:connect"),
                        args: json!({ "connection": "c-local" }),
                    }
                }
            );
            assert_eq!(
                planned(state.clone(), json!({ "connected": "refused" })),
                refuse("playground.run/not-connected", "Could not connect to Local: refused")
            );
            assert_eq!(plan_of(planned(state, json!({ "connected": null }))).steps.len(), 1);
        }

        #[test]
        fn asks_for_another_connection_when_the_playgrounds_was_removed_and_sets_it_first() {
            let state = with_playground_state(
                playground_of("1"),
                Setup {
                    saved: vec![production(), cache()],
                    connected: vec![production().saved.id],
                    ..Setup::default()
                },
            );
            assert_eq!(question_of(planned(state.clone(), json!({}))).title, "Playground connection");
            let found = plan_of(planned(
                state,
                json!({ "connection": "c-prod", "databases": { "databases": ["shop"] }, "database": "shop" }),
            ));
            let actions: Vec<&str> = found
                .steps
                .iter()
                .filter_map(|step| match step {
                    Step::App(step) => Some(step.action.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(actions, vec!["playground.set-target", "playground.run"]);
            assert_eq!(args_of(&found, "playground.run").get("connection"), Some(&json!("c-prod")));
        }

        #[test]
        fn reads_whether_the_connection_connected_null_or_its_error() {
            assert_eq!((CONNECT_READ.parse)(&[Reply::App(json!("refused"))], &json!({})).ok(), Some(json!("refused")));
            assert_eq!((CONNECT_READ.parse)(&[Reply::App(json!(null))], &json!({})).ok(), Some(json!(null)));
        }
    }
}
