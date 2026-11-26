//! Ported from `src/features/field/rename.ts`
//! Feature: field.rename
//!
//! Renames a field, or moves it to another field path, in the documents matching the filter of the query bar, with
//! `$rename`. Started from **Rename field…** in the menu of a column header with `{ connection, database, collection,
//! field, array?, view?, filter, written? }`; it asks the new name, counts the documents it renames, those it leaves
//! out because of arrays and those whose value at the new name it replaces, and confirms.

use super::path_rules::{field_path_error, rename_error};
use super::rename_plan::{RenamePlan, rename_plan};
use super::text::{self, documents_text};
use super::types::{
    Buttons, FieldPlace, GuardCodes, after_of, count_need, count_of, danger_of, field_undo, filter_of, guard, label_of,
    layout_step, place_of, scope_of, undo_title, update_many_step,
};
use datardo_shared::feature::{
    Answers, Context, Decided, Failure, OperationFeature, Outcome, Plan, Step, ask, refuse, run,
};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};

/// The dialog **Rename `<field>`**: the new name, filled with the current one; `problem` says why it is asked again.
#[must_use]
pub fn rename_question(place: &FieldPlace, typed: Option<&str>, problem: Option<&str>) -> Question {
    Question {
        title: text::rename::title(&place.field),
        text: problem.map(str::to_owned),
        button: text::rename::BUTTON.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "name".to_owned(),
            label: text::rename::prompt(&place.field, &scope_of(place)),
            default: Some(typed.unwrap_or(&place.field).to_owned()),
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![
                TextRule::NotEmpty { message: text::paths::ENTER_NAME.to_owned() },
                TextRule::NotOneOf { values: vec![place.field.clone()], message: text::paths::DIFFERENT.to_owned() },
            ]),
        })],
        element: None,
        about: None,
        key: None,
    }
}

/// The counts a rename reads before it confirms.
struct RenameCounts {
    reached: f64,
    renamed: f64,
    overwrites: f64,
}

/// The counts, or the read of the first one not read yet.
enum Counted {
    Counts(RenameCounts),
    Need(Outcome),
}

fn counts_of(context: &Context, answers: &Answers, place: &FieldPlace, plan: &RenamePlan) -> Counted {
    let Some(reached) = count_of(answers, "reached") else {
        return Counted::Need(count_need(context, place, "reached", &plan.reached));
    };
    let Some(renamed) = count_of(answers, "renamed") else {
        return Counted::Need(count_need(context, place, "renamed", &plan.filter));
    };
    if renamed == 0.0 {
        return Counted::Counts(RenameCounts { reached, renamed, overwrites: 0.0 });
    }
    match count_of(answers, "overwrites") {
        None => Counted::Need(count_need(context, place, "overwrites", &plan.overwrites)),
        Some(overwrites) => Counted::Counts(RenameCounts { reached, renamed, overwrites }),
    }
}

/// The plan once the documents are counted.
fn rename_run(context: &Context, place: &FieldPlace, to: &str, counts: &RenameCounts) -> Decided<Outcome> {
    let plan = rename_plan(&filter_of(place), &place.field, to);
    let left_out = counts.reached - counts.renamed;
    let scope = scope_of(place);
    if counts.renamed == 0.0 {
        let mut message = vec![text::no_field(&scope, &place.field)];
        if left_out > 0.0 {
            message.push(text::rename::left_out(left_out, &place.field, to));
        }
        return Ok(refuse("field.rename/no-field", message.join("\n")));
    }
    let mut lines = vec![text::rename::question(&place.field, to, counts.renamed, &scope)];
    if counts.overwrites > 0.0 {
        lines.push(text::rename::overwrites(counts.overwrites, to, &place.field));
    }
    if left_out > 0.0 {
        lines.push(text::rename::left_out(left_out, &place.field, to));
    }
    let undo = field_undo(context, place, &plan.filter, counts.renamed)?;
    let namespace = format!("{}.{}", place.database, place.collection);
    Ok(run(Plan {
        title: undo_title(&text::rename::undo(&place.field, to), place),
        steps: vec![
            Step::Engine(update_many_step(place, &plan.filter, Json::Object(plan.update.clone()))),
            Step::App(layout_step(place, text::rename::layout_step(&place.field, to, &namespace), Some(to))),
        ],
        danger: danger_of(
            place,
            &lines,
            undo.recorded,
            Buttons { some: text::rename::CONFIRM, all: text::rename::CONFIRM_ALL },
        ),
        touches: Some(documents_text(counts.renamed)),
        undo: undo.undo,
        publishes: true,
        after: after_of(place, text::rename::done(&place.field, to, counts.renamed, &place.collection)),
    }))
}

/// Feature: field.rename — refuses, asks the new name, counts, then plans the `$rename`.
///
/// # Errors
/// When it is not started on a column of a saved connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Err(Failure::new(
            "field.rename needs { connection, database, collection, field } of a saved connection.",
        ));
    };
    let refused = guard(
        &place,
        GuardCodes {
            read_only: "field.rename/read-only",
            view: "field.rename/view",
            invalid_filter: "field.rename/invalid-filter",
        },
    );
    if let Some(refused) = refused {
        return Ok(refused);
    }
    if let Some(array) = &place.array {
        let message =
            format!("{}\n{}", text::array_element(&label_of(&place), array, text::rename::ACTION), text::ARRAY_ADVICE);
        return Ok(refuse("field.rename/array-element", message));
    }
    if let Some(invalid) = field_path_error(&place.field) {
        return Ok(refuse("field.rename/invalid-path", text::invalid_path(&place.field, &invalid)));
    }
    let Some(typed) = answers.get("name").and_then(Json::as_str) else {
        return Ok(ask(rename_question(&place, None, None)));
    };
    if let Some(problem) = rename_error(&place.field, typed) {
        return Ok(ask(rename_question(&place, Some(typed), Some(&problem))));
    }
    let to = js_trim(typed);
    match counts_of(context, answers, &place, &rename_plan(&filter_of(&place), &place.field, to)) {
        Counted::Counts(counts) => rename_run(context, &place, to, &counts),
        Counted::Need(need) => Ok(need),
    }
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "field.rename", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::field::testing::{Start, danger_text, field_context, message_of, plan_of, read_of, started};
    use datardo_shared::json::to_json;
    use serde_json::json;

    fn by_kind() -> Start {
        Start { filter: Some(json!({ "kind": "x" })), written: Some("{ kind: \"x\" }"), ..Start::field("name") }
    }

    fn context() -> Context {
        field_context("field.rename", json!({}))
    }

    fn undo_off() -> Context {
        field_context("field.rename", json!({ "datardo.undo.enabled": false }))
    }

    fn counted(start: &Start, to: &str, reached: u32, renamed: u32, overwrites: u32) -> Answers {
        started(start, json!({ "name": to, "reached": reached, "renamed": renamed, "overwrites": overwrites }))
    }

    fn outcome(context: &Context, answers: &Answers) -> Json {
        to_json(&plan(context, answers).unwrap())
    }

    /// The answers of the arguments of `start` with `filter` in place of its filter, and what was answered since.
    fn with_filter(filter: Json, more: Json) -> Answers {
        let mut answers = started(&Start::field("name"), more);
        if let Some(Json::Object(args)) = answers.get_mut("args") {
            args.insert("filter".to_owned(), filter);
        }
        answers
    }

    mod field_rename {
        use super::*;

        #[test]
        fn asks_the_new_name_in_a_dialog_titled_rename_name_filled_with_the_current_name() {
            let asked = outcome(&context(), &started(&by_kind(), json!({})));
            assert_eq!(asked["kind"], "ask");
            assert_eq!(asked["question"]["title"], "Rename name");
            assert_match(
                &asked["question"]["fields"][0],
                &json!({
                    "key": "name",
                    "default": "name",
                    "label": "New name of name in the documents matching the filter (a dotted path moves it into a sub-document)",
                }),
            );
        }

        #[test]
        fn counts_the_documents_it_reaches_renames_and_overwrites_with_the_filter_of_field_rename_plan() {
            let first = read_of(plan(&context(), &started(&by_kind(), json!({ "name": "fullName" }))));
            assert_match(&first, &json!({ "key": "reached", "read": "query.count" }));
            assert_match(
                &first["args"],
                &json!({ "filter": "{ $and: [{ kind: \"x\" }, { name: { $exists: true } }] }", "exact": true }),
            );
            let second = read_of(plan(&context(), &started(&by_kind(), json!({ "name": "fullName", "reached": 3 }))));
            assert_eq!(second["key"], "renamed");
            let third = read_of(plan(
                &context(),
                &started(&by_kind(), json!({ "name": "fullName", "reached": 3, "renamed": 3 })),
            ));
            assert_eq!(third["key"], "overwrites");
            assert_match(
                &third["args"],
                &json!({
                    "filter": "{ $and: [{ $and: [{ kind: \"x\" }, { name: { $exists: true } }] }, { fullName: { $exists: true } }] }"
                }),
            );
        }

        #[test]
        fn asks_about_3_documents_matching_the_filter_and_says_that_1_already_has_fullname() {
            let renamed = plan_of(plan(&context(), &counted(&by_kind(), "fullName", 3, 3, 1)));
            assert_json(
                &renamed["danger"],
                &json!({
                    "kind": "confirm",
                    "text": "Rename name to fullName in 3 documents matching the filter?\n1 document already has fullName: its value is replaced by that of name.",
                    "button": "Rename",
                }),
            );
            assert_eq!(renamed["touches"], "3 documents");
        }

        #[test]
        fn shows_the_updatemany_with_rename_exactly_as_it_is_sent() {
            let renamed = plan_of(plan(&context(), &counted(&by_kind(), "fullName", 3, 3, 0)));
            let step = &renamed["steps"][0];
            assert_eq!(
                step["text"],
                "db.people.updateMany({ $and: [{ kind: \"x\" }, { name: { $exists: true } }] }, { $rename: { name: \"fullName\" } })"
            );
            assert_match(step, &json!({ "kind": "engine", "writes": true }));
        }

        #[test]
        fn leaves_out_and_counts_a_document_where_addr_is_an_array() {
            let moved = plan_of(plan(&context(), &counted(&Start::field("addr.city"), "city", 4, 3, 0)));
            assert_eq!(
                moved["steps"][0]["text"],
                "db.people.updateMany({ $and: [{ \"addr.city\": { $exists: true } }, { addr: { $not: { $type: \"array\" } } }] }, \
                 { $rename: { \"addr.city\": \"city\" } })"
            );
            assert!(danger_text(&moved).contains(
                "1 document with addr.city or city inside an array is left out: $rename can't go through arrays."
            ));
        }

        #[test]
        fn asks_again_for_a_name_on_the_same_path_and_for_a_different_one() {
            let inside = outcome(&context(), &started(&Start::field("a"), json!({ "name": "a.b" })));
            assert_eq!(
                inside["question"]["text"],
                "a and a.b are on the same path: a field can't be moved inside itself or its parent"
            );
            let outside = outcome(&context(), &started(&Start::field("a.b"), json!({ "name": "a" })));
            assert!(outside["question"]["text"].as_str().unwrap().contains("are on the same path"));
            let same = outcome(&context(), &started(&Start::field("name"), json!({ "name": "name" })));
            assert_eq!(same["question"]["text"], "Enter a different name");
        }

        #[test]
        fn with_an_empty_filter_and_the_undo_history_on_renames_in_all_with_no_name_to_type() {
            let all = plan_of(plan(&context(), &counted(&Start::field("name"), "fullName", 5, 5, 0)));
            assert_json(
                &all["danger"],
                &json!({
                    "kind": "confirm",
                    "text": "Rename name to fullName in 5 documents of people?\nThe filter is empty, so every document of the collection is affected.",
                    "button": "Rename in all",
                }),
            );
            assert_json(
                &all["undo"],
                &json!({
                    "keeps": {
                        "kind": "filter",
                        "connection": "c-local",
                        "database": "shop",
                        "collection": "people",
                        "filter": { "name": { "$exists": true } },
                        "written": {},
                        "count": 5,
                    }
                }),
            );
        }

        #[test]
        fn with_an_empty_filter_and_the_undo_history_off_asks_to_type_people() {
            let all = plan_of(plan(&undo_off(), &counted(&Start::field("name"), "fullName", 5, 5, 0)));
            assert_match(
                &all["danger"],
                &json!({ "kind": "destructive", "button": "Rename in all", "name": "people" }),
            );
        }

        #[test]
        fn with_an_empty_filter_over_the_limit_of_the_undo_history_asks_to_type_people() {
            let all = plan_of(plan(&context(), &counted(&Start::field("name"), "fullName", 50_000, 50_000, 0)));
            assert_match(&all["danger"], &json!({ "kind": "destructive", "name": "people" }));
            assert_eq!(all["touches"], "50,000 documents");
            assert_json(
                &all["undo"],
                &json!({ "cannot": "This can't be undone: the undo history keeps operations of up to 10,000 documents." }),
            );
        }

        #[test]
        fn records_nothing_when_the_undo_history_is_off_and_its_confirmation_says_so() {
            let off = plan_of(plan(&undo_off(), &counted(&by_kind(), "fullName", 3, 3, 0)));
            assert!(off["undo"].get("cannot").is_some());
            assert!(off["undo"].get("keeps").is_none());
        }

        #[test]
        fn reads_the_filter_of_the_query_bar_given_as_text_in_mongosh_syntax_and_keeps_it_as_written() {
            let typed = json!("{ age: { $gt: 30 } }");
            let read = read_of(plan(&context(), &with_filter(typed.clone(), json!({ "name": "fullName" }))));
            assert_match(
                &read["args"],
                &json!({ "filter": "{ $and: [{ age: { $gt: 30 } }, { name: { $exists: true } }] }" }),
            );
            let counts = json!({ "name": "fullName", "reached": 3, "renamed": 3, "overwrites": 0 });
            let renamed = plan_of(plan(&context(), &with_filter(typed, counts)));
            assert_eq!(renamed["title"], "Rename field name to fullName where { age: { $gt: 30 } }");
            assert_match(
                &outcome(&context(), &with_filter(json!("{ age: "), json!({}))),
                &json!({ "kind": "refuse", "code": "field.rename/invalid-filter" }),
            );
            assert_match(
                &outcome(&context(), &with_filter(json!("5"), json!({}))),
                &json!({ "code": "field.rename/invalid-filter" }),
            );
        }

        #[test]
        fn with_a_filter_and_the_undo_history_off_confirms_with_rename_and_no_name_to_type() {
            let renamed = plan_of(plan(&undo_off(), &counted(&by_kind(), "fullName", 3, 3, 0)));
            assert_match(&renamed["danger"], &json!({ "kind": "confirm", "button": "Rename" }));
        }

        #[test]
        fn makes_the_column_fullname_take_the_place_of_name_in_the_columns_layout() {
            let renamed = plan_of(plan(&context(), &counted(&by_kind(), "fullName", 3, 3, 0)));
            assert_match(
                &renamed["steps"][1],
                &json!({
                    "kind": "app",
                    "action": "table.rename-in-layout",
                    "args": { "connection": "c-local", "database": "shop", "collection": "people", "from": "name", "to": "fullName" },
                }),
            );
        }

        #[test]
        fn writes_nothing_on_items_sku_and_says_to_use_update_many_with_map() {
            let start = Start { array: Some("items"), ..Start::field("items.sku") };
            let refused = outcome(&context(), &started(&start, json!({})));
            assert_match(&refused, &json!({ "kind": "refuse", "code": "field.rename/array-element" }));
            assert_eq!(
                message_of(&refused),
                "items[].sku is a field of the elements of the array items: $rename can't change fields inside arrays.\n\
                 Use Update many with a pipeline that rewrites the array, e.g. [ { $set: { items: { $map: { input: \"$items\", in: … } } } } ]."
            );
        }

        #[test]
        fn says_that_no_document_matching_the_filter_has_name_and_asks_nothing_more() {
            assert_json(
                &outcome(&context(), &counted(&by_kind(), "fullName", 0, 0, 0)),
                &json!({
                    "kind": "refuse",
                    "code": "field.rename/no-field",
                    "message": "No document matching the filter has name.",
                }),
            );
        }

        #[test]
        fn is_in_the_undo_history_as_rename_field_name_to_fullname_where_kind_x() {
            let renamed = plan_of(plan(&context(), &counted(&by_kind(), "fullName", 3, 3, 0)));
            assert_eq!(renamed["title"], "Rename field name to fullName where { kind: \"x\" }");
            assert_eq!(renamed["publishes"], true);
            assert_json(
                &renamed["after"][0],
                &json!({ "kind": "notify", "level": "success", "text": "Renamed name to fullName in 3 documents of people." }),
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection_on_a_view_and_with_a_filter_that_does_not_parse() {
            let production = Start { connection: Some("c-production"), ..by_kind() };
            assert_json(
                &outcome(&context(), &started(&production, json!({}))),
                &json!({
                    "kind": "refuse",
                    "code": "field.rename/read-only",
                    "message": "The connection Production is read-only.",
                }),
            );
            let view = Start { view: true, ..by_kind() };
            assert_match(&outcome(&context(), &started(&view, json!({}))), &json!({ "code": "field.rename/view" }));
            let invalid = with_filter(json!({ "kind": "invalid", "message": "x" }), json!({}));
            assert_json(
                &outcome(&context(), &invalid),
                &json!({
                    "kind": "refuse",
                    "code": "field.rename/invalid-filter",
                    "message": "Invalid query syntax — check the highlighted field.",
                }),
            );
        }

        #[test]
        fn refuses_a_field_that_cannot_be_changed() {
            assert_json(
                &outcome(&context(), &started(&Start::field("_id.x"), json!({}))),
                &json!({
                    "kind": "refuse",
                    "code": "field.rename/invalid-path",
                    "message": "_id.x: _id can't be changed.",
                }),
            );
        }
    }
}
