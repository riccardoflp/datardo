//! Ported from `src/features/table/import-formatting.ts`
//! Feature: table.import-formatting
//!
//! Adds the formatting rules of a file to the user's own, where the user chooses; nothing is replaced. The file is
//! chosen in the system's open dialog and read in the main process, 1 MB at most (the app read
//! `table.import-formatting:file`); it is read without trusting it (`table.formatting-file`). Then the groups to import
//! are chosen, and where they go: each into its own scope of the tab's collection, or all into one. Each rule is added
//! after those already there with a new id, a rule equal to one already there is skipped, and a scope keeps 100 rules
//! at most. Nothing is written to a deployment.

use super::format_scopes::{RulesByScope, place_of_scope, rules_by_scope};
use super::formatting_file::{
    FormattingFile, FormattingFileProblem, FormattingFileReason, FormattingGroup, groups_of_formatting_file,
    rules_with_imported,
};
use super::parts::formatting_plan::{
    ScopeSave, SectionNames, connection_name, new_rule_ids, place_label, save_scopes_step, section_title,
};
use super::text;
use super::types::{TableCollection, collection_of, start_args, table_plan};
use crate::js_like::json_text;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, Failure, Level, NO_DANGER, Outcome, ReadFeature, ReadRequest, ReadStart,
    Reply, Undo, ask, need_read, refuse, run,
};
use datardo_shared::formatting_rules::{FORMAT_SCOPES, FormatRule, FormatScope};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickMany, PickOne, Question};
use datardo_shared::text_units::js_number_text;
use std::collections::BTreeMap;

/// The identifier of the read of the file, with the system's open dialog.
pub const IMPORT_FILE_READ: &str = "table.import-formatting:file";

/// The app action of the main process that shows the open dialog and reads the file chosen.
pub const READ_IMPORT_FILE_ACTION: &str = "table.read-formatting-file";

/// What a group is called when the user chooses what to import.
#[must_use]
pub fn group_label(group: &FormattingGroup) -> String {
    match group.scope {
        FormatScope::Global => text::import_file::EVERYWHERE.to_owned(),
        FormatScope::Connection => text::import_file::A_CONNECTION.to_owned(),
        FormatScope::Database => {
            group.database.as_deref().map_or_else(|| text::import_file::A_DATABASE.to_owned(), text::sections::database)
        }
        FormatScope::Collection => match &group.collection {
            None => text::import_file::A_COLLECTION.to_owned(),
            Some(collection) => text::import_file::collection(group.database.as_deref(), collection),
        },
    }
}

/// The refusal of a text that is not a formatting file, each code written whole.
fn problem_refusal(problem: &FormattingFileProblem) -> Outcome {
    match problem.reason {
        FormattingFileReason::TooLarge => refuse("table.import-formatting/too-large", problem.message.clone()),
        FormattingFileReason::NotJson => refuse("table.import-formatting/not-json", problem.message.clone()),
        FormattingFileReason::NotFormatting => {
            refuse("table.import-formatting/not-formatting", problem.message.clone())
        }
        FormattingFileReason::Newer => refuse("table.import-formatting/newer", problem.message.clone()),
    }
}

/// `${value}` of a value of JSON, as a template literal writes it.
fn template_text(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::Object(_) => "[object Object]".to_owned(),
        Json::Array(items) => items
            .iter()
            .map(|item| if item.is_null() { String::new() } else { template_text(item) })
            .collect::<Vec<_>>()
            .join(","),
        Json::Bool(_) | Json::Null => json_text(value),
    }
}

/// What the plan does with the file the read answered: its groups, or nothing, or a refusal.
enum FileRead {
    Groups(FormattingFile),
    Instead(Outcome),
}

/// The groups of the file the read answered (its name and text, why it could not be read, or nothing when the dialog
/// was closed), or what the feature does instead: nothing, or a refusal.
fn file_of(read: &Json) -> Decided<FileRead> {
    let Json::Object(given) = read else {
        return Ok(FileRead::Instead(run(table_plan(text::import_file::TITLE, vec![], vec![]))));
    };
    if let Some(error) = given.get("error") {
        return Ok(FileRead::Instead(refuse(
            "table.import-formatting/unreadable",
            text::import_file::unreadable(&template_text(error)),
        )));
    }
    if given.contains_key("tooLarge") {
        return Ok(FileRead::Instead(refuse("table.import-formatting/too-large", text::formatting_file::TOO_LARGE)));
    }
    let Some(Json::String(written)) = given.get("text") else {
        // The main process always answers a text; anything else is an error of the app, as it was in TypeScript.
        return Err(Failure::new("Cannot read properties of undefined (reading 'length')"));
    };
    let file = match groups_of_formatting_file(written) {
        Ok(file) => file,
        Err(problem) => return Ok(FileRead::Instead(problem_refusal(&problem))),
    };
    if file.groups.is_empty() {
        let message = if file.unreadable > 0 {
            text::import_file::no_usable_rules(file.unreadable as f64)
        } else {
            text::import_file::NO_RULES.to_owned()
        };
        return Ok(FileRead::Instead(refuse("table.import-formatting/empty", message)));
    }
    Ok(FileRead::Groups(file))
}

fn choice(value: &str, label: String, description: Option<String>) -> Choice {
    Choice { value: value.to_owned(), label, description, color: None, element: None }
}

fn groups_question(file: &FormattingFile) -> Outcome {
    let values: Vec<String> = (0..file.groups.len()).map(|index| index.to_string()).collect();
    ask(Question {
        title: text::import_file::TITLE.to_owned(),
        text: None,
        button: text::import_file::NEXT.to_owned(),
        fields: vec![Field::PickMany(PickMany {
            key: "groups".to_owned(),
            label: text::import_file::CHOOSE.to_owned(),
            choices: file
                .groups
                .iter()
                .enumerate()
                .map(|(index, group)| {
                    choice(
                        &index.to_string(),
                        group_label(group),
                        Some(text::formatting_file::rules(group.rules.len() as f64)),
                    )
                })
                .collect(),
            default: Some(values),
        })],
        element: None,
        about: None,
        key: None,
    })
}

fn where_question(context: &Context, place: &TableCollection) -> Outcome {
    let connection = connection_name(context, &place.connection);
    let names = SectionNames { database: &place.database, connection: &connection };
    let label = |scope: FormatScope| {
        text::import_file::all_into(&if scope == FormatScope::Collection {
            text::export_file::collection(&place.collection)
        } else {
            section_title(scope, names)
        })
    };
    let mut choices = vec![choice(
        "same",
        text::import_file::SAME_SCOPES.to_owned(),
        Some(text::import_file::same_scopes_tip(&place.collection, &place.database, &connection)),
    )];
    choices.extend(FORMAT_SCOPES.into_iter().map(|scope| choice(scope.name(), label(scope), None)));
    ask(Question {
        title: text::import_file::TITLE.to_owned(),
        text: None,
        button: text::import_file::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "into".to_owned(),
            label: text::import_file::WHERE.to_owned(),
            choices,
            default: Some("same".to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// Where the groups of a file go: each into its own scope, or all into one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImportInto {
    /// Each group into its own scope.
    Same,
    /// Every group into this scope.
    Scope(FormatScope),
}

/// What an import adds to each scope, and the counts the notification says.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Imported {
    /// The rules of each scope that gets rules, after the import.
    pub rules: BTreeMap<FormatScope, Vec<FormatRule>>,
    /// How many rules each scope gets.
    pub added: BTreeMap<FormatScope, usize>,
    /// How many were already there.
    pub already: usize,
    /// How many did not fit.
    pub over: usize,
}

/// Feature: table.import-formatting
///
/// The groups added to the scopes that reach a collection, each into its own scope (`same`) or all into one, in their
/// order, each rule after those already there with an id of `new_id` (`table.formatting-file`).
pub fn imported_rules(
    existing: &RulesByScope,
    groups: &[FormattingGroup],
    into: ImportInto,
    new_id: &mut dyn FnMut() -> String,
) -> Imported {
    let mut imported = Imported::default();
    for group in groups {
        let scope = match into {
            ImportInto::Same => group.scope,
            ImportInto::Scope(scope) => scope,
        };
        let current = imported.rules.get(&scope).map_or_else(|| existing.of(scope), Vec::as_slice);
        let merged = rules_with_imported(current, &group.rules, new_id);
        if merged.added > 0 {
            imported.rules.insert(scope, merged.rules);
            *imported.added.entry(scope).or_default() += merged.added;
        }
        imported.already += merged.already;
        imported.over += merged.over;
    }
    imported
}

fn import_plan(context: &Context, place: &TableCollection, imported: &Imported, unreadable: usize) -> Outcome {
    let steps: Vec<AppStep> = FORMAT_SCOPES
        .into_iter()
        .filter_map(|scope| {
            let rules = imported.rules.get(&scope)?;
            let count = imported.added.get(&scope).copied().unwrap_or_default();
            let scope_place = place_of_scope(scope, place);
            let step_text = text::import_file::add_step(count as f64, &place_label(context, &scope_place));
            Some(save_scopes_step(&step_text, &[ScopeSave { place: scope_place, rules: rules.clone() }]))
        })
        .collect();
    let added: usize = imported.added.values().sum();
    let summary =
        text::import_file::summary(added as f64, imported.already as f64, unreadable as f64, imported.over as f64);
    let mut plan = table_plan(text::import_file::TITLE, steps, vec![]);
    plan.danger = NO_DANGER;
    plan.undo = Undo::Cannot { cannot: text::import_file::CANNOT_UNDO.to_owned() };
    plan.after = vec![After::Notify {
        level: if added > 0 { Level::Success } else { Level::Info },
        text: summary,
        actions: None,
        details: None,
        element: None,
    }];
    run(plan)
}

/// Feature: table.import-formatting
///
/// Asks for the file, the groups to import (all checked) and where they go; then one app step for each scope that
/// gets rules: `add 3 formatting rules to Local / shop / orders`. Refused, with the message of
/// `table.formatting-file`, for a file over 1 MB, not JSON, not a file of formatting rules or of a later version; for
/// a file without a rule that can be used (`/empty`); for a file that cannot be read (`/unreadable`). Dismissing any
/// question adds nothing.
///
/// # Errors
/// When the read answers a file without its text, which the main process never does.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = collection_of(context, &start_args(answers));
    let Some(read) = answers.get("file") else {
        return Ok(need_read("file", IMPORT_FILE_READ, Json::Null));
    };
    let file = match file_of(read)? {
        FileRead::Groups(file) => file,
        FileRead::Instead(outcome) => return Ok(outcome),
    };
    let Some(Json::Array(picked)) = answers.get("groups") else {
        return Ok(groups_question(&file));
    };
    let groups: Vec<FormattingGroup> = file
        .groups
        .iter()
        .enumerate()
        .filter(|(index, _)| picked.iter().any(|each| each.as_str() == Some(index.to_string().as_str())))
        .map(|(_, group)| group.clone())
        .collect();
    if groups.is_empty() {
        return Ok(run(table_plan(text::import_file::TITLE, vec![], vec![])));
    }
    let into = match answers.get("into").and_then(Json::as_str) {
        Some("same") => ImportInto::Same,
        Some(name) => match FormatScope::from_name(name) {
            Some(scope) => ImportInto::Scope(scope),
            None => return Ok(where_question(context, &place)),
        },
        None => return Ok(where_question(context, &place)),
    };
    let ids = new_rule_ids(context, groups.iter().map(|group| group.rules.len()).sum());
    let mut next = 0;
    let mut new_id = || {
        let id = ids.get(next).cloned();
        next += 1;
        id.unwrap_or_else(|| format!("f-{}-{next}", js_number_text(context.now)))
    };
    let existing = rules_by_scope(&context.state.table.formatting.kept, &place);
    let imported = imported_rules(&existing, &groups, into, &mut new_id);
    Ok(import_plan(context, &place, &imported, file.unreadable))
}

/// Feature: table.import-formatting.
pub const IMPORT_FORMATTING: datardo_shared::feature::OperationFeature =
    datardo_shared::feature::OperationFeature { id: "table.import-formatting", plan };

fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: READ_IMPORT_FILE_ACTION.to_owned(), args: args.clone() }))
}

fn file_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(replies.first().map_or(Json::Null, Reply::to_json))
}

/// `table.import-formatting:file`: the open dialog and the file's text, an app read; null when it was closed.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: IMPORT_FILE_READ, request: file_request, parse: file_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_import_formatting {
        use super::super::*;
        use crate::table::format_transfer::{
            Scopes, after_steps, answers, context_of, decided, ids, kept_with, place, state_of, steps_of,
        };
        use crate::table::formatting_file::{FilePlace, formatting_file_text, with_id};
        use crate::table::testing::{by_field, condition};
        use datardo_shared::formatting_rules::KeptFormatting;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn cond(id: &str, written: &str, color: &str) -> FormatRule {
            FormatRule::Condition(condition(id, written, color, None))
        }

        fn r1() -> FormatRule {
            cond("x1", "{ a: 1 }", "red")
        }

        fn r2() -> FormatRule {
            cond("x2", "{ b: 1 }", "blue")
        }

        fn r3() -> FormatRule {
            cond("x3", "{ c: 1 }", "green")
        }

        fn orders() -> FilePlace<'static> {
            FilePlace { database: "shop", collection: "orders" }
        }

        /// The file of these groups, as a Datardo export writes it.
        fn file_of(scopes: &RulesByScope, place: FilePlace<'_>) -> String {
            formatting_file_text(scopes, &FORMAT_SCOPES, place)
        }

        fn imported(kept: &KeptFormatting, text: &str, into: &str) -> (Outcome, KeptFormatting) {
            let file = json!({ "name": "x.json", "text": text });
            let context = context_of("table.import-formatting", state_of(kept.clone()));
            let asked = to_json(&decided(plan(&context, &answers(json!({ "file": file })))));
            assert_eq!(asked["kind"], json!("ask"), "no question: {asked}");
            let groups = asked["question"]["fields"][0]["default"].clone();
            let outcome = decided(plan(&context, &answers(json!({ "file": file, "groups": groups, "into": into }))));
            let after = match &outcome {
                Outcome::Run { .. } => after_steps(kept, &steps_of(&outcome)),
                _ => kept.clone(),
            };
            (outcome, after)
        }

        fn summary_of(outcome: &Outcome) -> Option<String> {
            match outcome {
                Outcome::Run { plan } => match plan.after.first() {
                    Some(After::Notify { text, .. }) => Some(text.clone()),
                    _ => None,
                },
                _ => None,
            }
        }

        fn conditions(rules: &[FormatRule]) -> Vec<Json> {
            rules.iter().map(|rule| to_json(rule)["condition"].clone()).collect()
        }

        #[test]
        fn importing_three_rules_where_one_already_is_adds_two_with_new_ids_the_same_file_again_adds_none() {
            let kept = kept_with(Scopes { collection: vec![with_id(&r1(), "mine".into())], ..Scopes::default() }, &[]);
            let text =
                file_of(&RulesByScope { collection: vec![r1(), r2(), r3()], ..RulesByScope::default() }, orders());
            let (first, after) = imported(&kept, &text, "collection");
            assert_eq!(summary_of(&first).as_deref(), Some("Imported 2 formatting rules, 1 was already there."));
            let rules = rules_by_scope(&after, &place()).collection;
            assert_eq!(conditions(&rules), [json!("{ a: 1 }"), json!("{ b: 1 }"), json!("{ c: 1 }")]);
            assert!(!rules[1..].iter().any(|rule| rule.id() == "x2" || rule.id() == "x3"));
            assert_eq!(steps_of(&first)[0].text, "add 2 formatting rules to Local / shop / orders");
            let (again, again_after) = imported(&after, &text, "collection");
            assert_eq!(summary_of(&again).as_deref(), Some("Imported 0 formatting rules, 3 were already there."));
            assert_eq!(rules_by_scope(&again_after, &place()).collection.len(), 3);
        }

        #[test]
        fn a_file_exported_by_datardo_and_imported_again_adds_nothing() {
            let field = by_field("f", "status", &json!({ "pinned": [{ "value": "\"ok\"", "color": "green" }] }));
            let kept = kept_with(
                Scopes { collection: vec![r1(), FormatRule::Field(field)], global: vec![r2()], ..Scopes::default() },
                &[],
            );
            let text = file_of(&rules_by_scope(&kept, &place()), orders());
            let (again, after) = imported(&kept, &text, "same");
            assert_eq!(summary_of(&again).as_deref(), Some("Imported 0 formatting rules, 3 were already there."));
            assert_eq!(rules_by_scope(&after, &place()), rules_by_scope(&kept, &place()));
        }

        #[test]
        fn importing_two_rules_into_a_scope_that_has_99_adds_one_and_says_1_rule_did_not_fit() {
            let many: Vec<FormatRule> =
                (0..99).map(|index| cond(&format!("m{index}"), &format!("{{ m: {index} }}"), "gray")).collect();
            let kept = kept_with(Scopes { global: many, ..Scopes::default() }, &[]);
            let text = file_of(&RulesByScope { global: vec![r1(), r2()], ..RulesByScope::default() }, orders());
            let (outcome, after) = imported(&kept, &text, "global");
            assert_eq!(
                summary_of(&outcome).as_deref(),
                Some("Imported 1 formatting rule. 1 rule did not fit: a scope keeps at most 100.")
            );
            assert_eq!(rules_by_scope(&after, &place()).global.len(), 100);
        }

        #[test]
        fn the_same_scopes_puts_a_group_of_crm_leads_into_shop_orders_and_a_group_database_into_shop() {
            let leads = FilePlace { database: "crm", collection: "leads" };
            let scopes = RulesByScope { collection: vec![r1()], database: vec![r2()], ..RulesByScope::default() };
            let (_, after) = imported(&KeptFormatting::default(), &file_of(&scopes, leads), "same");
            let rules = rules_by_scope(&after, &place());
            assert_eq!(ids(&rules.collection).len(), 1);
            assert_eq!(conditions(&rules.collection), [json!("{ a: 1 }")]);
            assert_eq!(conditions(&rules.database), [json!("{ b: 1 }")]);
        }

        #[test]
        fn all_into_everywhere_puts_every_chosen_group_into_the_rules_for_everywhere() {
            let scopes = RulesByScope {
                collection: vec![r1()],
                database: vec![r2()],
                global: vec![r3()],
                ..RulesByScope::default()
            };
            let (outcome, after) = imported(&KeptFormatting::default(), &file_of(&scopes, orders()), "global");
            assert_eq!(rules_by_scope(&after, &place()).global.len(), 3);
            let texts: Vec<String> = steps_of(&outcome).into_iter().map(|step| step.text).collect();
            assert_eq!(texts, ["add 3 formatting rules to everywhere"]);
        }

        #[test]
        fn a_file_exported_by_mongoster_mongoster_formatting_json_is_imported_like_one_of_datardo_field_rules_pins_and_palettes()
         {
            let text = include_str!("../../tests/fixtures/table/orders.mongoster-formatting.json");
            let (outcome, after) = imported(&KeptFormatting::default(), text, "same");
            assert_eq!(summary_of(&outcome).as_deref(), Some("Imported 5 formatting rules."));
            let rules = rules_by_scope(&after, &place());
            let collection: Vec<Json> = rules.collection.iter().map(to_json).collect();
            let expected = json!({
                "kind": "field", "field": "status", "target": "row", "mode": "values",
                "pinned": [{ "value": "\"failed\"", "color": "red" }, { "value": "\"late\"", "color": "orange" }],
                "palette": "blue", "name": "Status",
            });
            for (key, value) in expected.as_object().unwrap() {
                assert_eq!(&collection[0][key], value, "{key}");
            }
            assert_eq!(
                (&collection[1]["min"], &collection[1]["max"], &collection[1]["scale"]),
                (&json!(0), &json!(500), &json!({ "from": "red", "to": "green" }))
            );
            assert_eq!(
                (&collection[2]["enabled"], &collection[2]["field"], &collection[2]["color"]),
                (&json!(false), &json!("amount"), &json!("purple"))
            );
            let database = to_json(&rules.database[0]);
            assert_eq!(
                (&database["kind"], &database["mode"], &database["scale"]),
                (&json!("field"), &json!("boolean"), &json!({ "from": "green", "to": "red" }))
            );
            let global = to_json(&rules.global[0]);
            assert_eq!((&global["condition"], &global["name"]), (&json!("{ deleted: true }"), &json!("Deleted")));
        }

        #[test]
        fn dismissing_any_question_adds_nothing_a_file_that_cannot_be_read_or_has_no_rule_is_refused() {
            let context = context_of("table.import-formatting", state_of(KeptFormatting::default()));
            let outcome = |value: Json| to_json(&decided(plan(&context, &answers(value))));
            assert_eq!(
                outcome(json!({})),
                json!({ "kind": "read", "need": { "key": "file", "read": IMPORT_FILE_READ, "args": null } })
            );
            assert!(steps_of(&decided(plan(&context, &answers(json!({ "file": null }))))).is_empty());
            let global = RulesByScope { global: vec![r1()], ..RulesByScope::default() };
            let file = json!({ "name": "x.json", "text": file_of(&global, orders()) });
            assert!(steps_of(&decided(plan(&context, &answers(json!({ "file": file, "groups": [] }))))).is_empty());
            assert_eq!(outcome(json!({ "file": file, "groups": ["0"], "into": null }))["kind"], json!("ask"));
            assert_eq!(
                outcome(json!({ "file": { "error": "EACCES" } })),
                json!({
                    "kind": "refuse",
                    "code": "table.import-formatting/unreadable",
                    "message": "The file could not be read: EACCES",
                })
            );
            let empty = json!({ "name": "x", "text": file_of(&RulesByScope::default(), orders()) });
            assert_eq!(outcome(json!({ "file": empty }))["code"], json!("table.import-formatting/empty"));
            assert_eq!(
                outcome(json!({ "file": { "tooLarge": true } }))["code"],
                json!("table.import-formatting/too-large")
            );
        }
    }
}
