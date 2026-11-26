//! Ported from `src/features/table/export-formatting.ts`
//! Feature: table.export-formatting
//!
//! Writes formatting rules to a file, to pass them to someone else; nothing of the connection is in it. Asks which of
//! the scopes that reach the collection and have rules, then where, with the system's save dialog (the app read
//! `table.export-formatting:file`, which answers the path or null when the dialog was closed); then writes the file
//! `table.formatting-file` gives. Nothing is written to a deployment, so it works on a view and through a read-only
//! connection.

use super::format_scopes::{RulesByScope, rules_by_scope};
use super::formatting_file::{FORMATTING_FILE_SUFFIX, FilePlace, formatting_file_text};
use super::parts::formatting_plan::{SectionNames, connection_name, section_title};
use super::text;
use super::types::{TableCollection, collection_of, start_args, table_plan};
use crate::js_like::is_mark;
use datardo_shared::feature::{
    After, Answers, Context, Decided, FileAction, FileContent, FileStep, Level, NO_DANGER, OperationFeature, Outcome,
    Plan, ReadFeature, ReadRequest, ReadStart, Reply, Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::formatting_rules::{FORMAT_SCOPES, FormatScope};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickMany, Question};
use serde_json::json;

/// The identifier of the read of the file's place, with the system's save dialog.
pub const EXPORT_FILE_READ: &str = "table.export-formatting:file";

/// The app action of the main process that shows the system's save dialog and answers the path chosen.
pub const CHOOSE_EXPORT_FILE_ACTION: &str = "table.choose-formatting-file";

/// The writer of the main process that writes the text of a formatting file (`FileStep.content`).
pub const FORMATTING_FILE_WRITER: &str = "table.formatting-file";

/// Whether a character is kept in a proposed file name: `[\p{L}\p{N}._-]`, a letter as near as the standard library
/// and the table of marks tell it.
fn is_kept(character: char) -> bool {
    (character.is_alphabetic() && !is_mark(character)) || character.is_numeric() || matches!(character, '.' | '_' | '-')
}

/// The name the save dialog proposes: `<collection>.datardo-formatting.json`, every character of the collection's
/// name other than a letter, a digit, `.`, `-` or `_` written `_`.
#[must_use]
pub fn proposed_file_name(collection: &str) -> String {
    let name: String = collection.chars().map(|each| if is_kept(each) { each } else { '_' }).collect();
    format!("{name}{FORMATTING_FILE_SUFFIX}")
}

/// How the list of scopes names one: **Collection orders**, **Database shop**, **Connection Local**, **Everywhere**.
fn scope_choice(scope: FormatScope, context: &Context, place: &TableCollection) -> String {
    if scope == FormatScope::Collection {
        return text::export_file::collection(&place.collection);
    }
    let connection = connection_name(context, &place.connection);
    section_title(scope, SectionNames { database: &place.database, connection: &connection })
}

fn scopes_question(context: &Context, place: &TableCollection, rules: &RulesByScope) -> Outcome {
    let offered: Vec<FormatScope> = FORMAT_SCOPES.into_iter().filter(|scope| !rules.of(*scope).is_empty()).collect();
    ask(Question {
        title: text::export_file::TITLE.to_owned(),
        text: None,
        button: text::export_file::NEXT.to_owned(),
        fields: vec![Field::PickMany(PickMany {
            key: "scopes".to_owned(),
            label: text::export_file::CHOOSE.to_owned(),
            choices: offered
                .iter()
                .map(|scope| Choice {
                    value: scope.name().to_owned(),
                    label: scope_choice(*scope, context, place),
                    description: Some(text::formatting_file::rules(rules.of(*scope).len() as f64)),
                    color: None,
                    element: None,
                })
                .collect(),
            default: Some(offered.iter().map(|scope| scope.name().to_owned()).collect()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// What the save dialog is asked with: its title, its button, the name it proposes in the home folder, the type.
#[must_use]
pub fn dialog_args(collection: &str) -> Json {
    json!({
        "title": text::export_file::TITLE,
        "button": text::export_file::BUTTON,
        "name": proposed_file_name(collection),
        "kind": text::export_file::KIND,
        "extensions": ["json"],
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn export_plan(path: &str, written: String, count: usize) -> Outcome {
    run(Plan {
        title: text::export_file::TITLE.to_owned(),
        steps: vec![Step::File(FileStep {
            text: text::export_file::write(path),
            on_failure: None,
            group: None,
            action: FileAction::Write,
            path: path.to_owned(),
            content: Some(FileContent { writer: FORMATTING_FILE_WRITER.to_owned(), args: json!({ "text": written }) }),
        })],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::export_file::NOTHING_TO_UNDO.to_owned() },
        publishes: false,
        after: vec![After::Notify {
            level: Level::Success,
            text: text::export_file::exported(count as f64, file_name(path)),
            actions: None,
            details: None,
            element: None,
        }],
    })
}

/// Feature: table.export-formatting
///
/// Refused when no scope that reaches the collection has a rule (`/no-rules`); else asks which scopes, all checked,
/// then where; then `write <path of the file>`. Dismissing either question, or choosing no scope, writes nothing.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = collection_of(context, &start_args(answers));
    let rules = rules_by_scope(&context.state.table.formatting.kept, &place);
    if FORMAT_SCOPES.into_iter().all(|scope| rules.of(scope).is_empty()) {
        return Ok(refuse("table.export-formatting/no-rules", text::export_file::NO_RULES));
    }
    let Some(Json::Array(picked)) = answers.get("scopes") else {
        return Ok(scopes_question(context, &place, &rules));
    };
    let chosen: Vec<FormatScope> = FORMAT_SCOPES
        .into_iter()
        .filter(|scope| picked.iter().any(|each| each.as_str() == Some(scope.name())) && !rules.of(*scope).is_empty())
        .collect();
    if chosen.is_empty() {
        return Ok(run(table_plan(text::export_file::TITLE, vec![], vec![])));
    }
    let Some(file) = answers.get("file") else {
        return Ok(need_read("file", EXPORT_FILE_READ, dialog_args(&place.collection)));
    };
    let path = match file {
        Json::String(path) if !path.is_empty() => path,
        _ => return Ok(run(table_plan(text::export_file::TITLE, vec![], vec![]))),
    };
    let count: usize = chosen.iter().map(|scope| rules.of(*scope).len()).sum();
    let written =
        formatting_file_text(&rules, &chosen, FilePlace { database: &place.database, collection: &place.collection });
    Ok(export_plan(path, written, count))
}

/// Feature: table.export-formatting.
pub const EXPORT_FORMATTING: OperationFeature = OperationFeature { id: "table.export-formatting", plan };

fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: CHOOSE_EXPORT_FILE_ACTION.to_owned(), args: args.clone() }))
}

fn file_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(path)) => Json::String(path),
        _ => Json::Null,
    })
}

/// `table.export-formatting:file`: the system's save dialog, an app read that answers the path, or null when closed.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: EXPORT_FILE_READ, request: file_request, parse: file_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_export_formatting {
        use super::super::*;
        use crate::table::format_transfer::{Scopes, answers, context_of, decided, kept_with, state_of, steps_of};
        use crate::table::testing::{by_field, condition};
        use datardo_shared::formatting_rules::{FormatRule, KeptFormatting};
        use datardo_shared::json::to_json;

        fn cond(id: &str, written: &str, color: &str) -> FormatRule {
            FormatRule::Condition(condition(id, written, color, None))
        }

        fn kept() -> KeptFormatting {
            kept_with(
                Scopes {
                    collection: vec![
                        cond("o1", "{ amount: { $gt: 5 } }", "green"),
                        FormatRule::Field(by_field("o2", "status", &json!({}))),
                    ],
                    database: vec![cond("d", "{ status: \"failed\" }", "red")],
                    global: vec![cond("g", "{ deleted: true }", "gray")],
                    ..Scopes::default()
                },
                &[],
            )
        }

        fn context() -> Context {
            context_of("table.export-formatting", state_of(kept()))
        }

        #[test]
        fn dismissing_either_question_writes_nothing_no_scope_chosen_or_the_save_dialog_closed() {
            assert!(steps_of(&decided(plan(&context(), &answers(json!({ "scopes": [] }))))).is_empty());
            let closed = decided(plan(&context(), &answers(json!({ "scopes": ["global"], "file": null }))));
            assert!(steps_of(&closed).is_empty());
        }

        #[test]
        fn offers_collection_orders_2_rules_database_shop_and_everywhere_all_checked_and_no_connection_local() {
            let asked = to_json(&decided(plan(&context(), &answers(json!({})))));
            assert_eq!(asked["kind"], json!("ask"));
            let field = &asked["question"]["fields"][0];
            assert_eq!(field["kind"], json!("pick-many"));
            assert_eq!(field["default"], json!(["collection", "database", "global"]));
            let choices: Vec<_> = field["choices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|choice| (choice["label"].clone(), choice["description"].clone()))
                .collect();
            assert_eq!(
                choices,
                [
                    (json!("Collection orders"), json!("2 rules")),
                    (json!("Database shop"), json!("1 rule")),
                    (json!("Everywhere"), json!("1 rule")),
                ]
            );
        }

        #[test]
        fn proposes_orders_datardo_formatting_json_and_my_orders_2024_datardo_formatting_json_for_my_orders_2024() {
            assert_eq!(proposed_file_name("orders"), "orders.datardo-formatting.json");
            assert_eq!(proposed_file_name("my orders/2024"), "my_orders_2024.datardo-formatting.json");
            assert_eq!(
                to_json(&decided(plan(&context(), &answers(json!({ "scopes": ["global"] }))))),
                json!({ "kind": "read", "need": { "key": "file", "read": EXPORT_FILE_READ, "args": dialog_args("orders") } })
            );
        }

        #[test]
        fn writes_a_file_with_no_connection_id_name_host_or_secret_and_with_the_names_shop_and_orders() {
            let outcome = decided(plan(
                &context(),
                &answers(json!({ "scopes": ["collection", "database", "global"], "file": "/home/me/x.json" })),
            ));
            let Outcome::Run { plan } = outcome else { panic!("no plan") };
            let written = match &plan.steps[0] {
                Step::File(step) => step.content.as_ref().unwrap().args["text"].as_str().unwrap().to_owned(),
                _ => String::new(),
            };
            assert!(!written.contains("c-local"));
            assert!(!written.contains("Local"));
            assert!(!written.contains("localhost"));
            assert!(written.contains("\"shop\""));
            assert!(written.contains("\"orders\""));
            assert_eq!(
                to_json(&plan.after),
                json!([{
                    "kind": "notify",
                    "level": "success",
                    "text": "4 rules exported to x.json. The file has nothing of the connection: no name, no address, no password.",
                }])
            );
        }

        #[test]
        fn with_no_rule_anywhere_says_there_are_no_formatting_rules_to_export_and_asks_nothing() {
            let context = context_of("table.export-formatting", state_of(KeptFormatting::default()));
            assert_eq!(
                to_json(&decided(plan(&context, &answers(json!({}))))),
                json!({
                    "kind": "refuse",
                    "code": "table.export-formatting/no-rules",
                    "message": "There are no formatting rules to export.",
                })
            );
        }
    }
}
