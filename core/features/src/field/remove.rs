//! Ported from `src/features/field/remove.ts`
//! Feature: field.remove
//!
//! Removes a field from the documents matching the filter of the query bar with `$unset`, also from every element of
//! an expanded array (`items[].sku`). Started from **Remove field…** in the menu of a column header with `{ connection,
//! database, collection, field, array?, view?, filter, written? }`; it counts the documents it changes and those it
//! leaves out, and confirms.

use super::path_rules::field_path_error;
use super::remove_plan::{RemovePlan, remove_plan};
use super::text::{self, documents_text};
use super::types::{
    Buttons, FieldPlace, GuardCodes, after_of, count_need, count_of, danger_of, field_undo, filter_of, guard, label_of,
    layout_step, place_of, scope_of, undo_title, update_many_step,
};
use datardo_shared::feature::{Answers, Context, Decided, Failure, OperationFeature, Outcome, Plan, Step, refuse, run};
use datardo_shared::json::Json;

/// The plan of the removal of the column's field.
#[must_use]
pub fn removal_of(place: &FieldPlace) -> RemovePlan {
    remove_plan(&filter_of(place), &place.field, place.array.as_deref())
}

fn left_out_line(place: &FieldPlace, left_out: f64) -> Vec<String> {
    if left_out <= 0.0 {
        return Vec::new();
    }
    vec![match &place.array {
        None => text::remove::left_out(left_out, &place.field),
        Some(array) => text::remove::left_out_elements(left_out, array),
    }]
}

fn question_of(place: &FieldPlace, count: f64) -> String {
    let scope = scope_of(place);
    match &place.array {
        None => text::remove::question(&place.field, count, &scope),
        Some(array) => text::remove::question_elements(&label_of(place), array, count, &scope),
    }
}

/// The plan once the documents are counted.
fn remove_run(context: &Context, place: &FieldPlace, reached: f64, removed: f64) -> Decided<Outcome> {
    let removal = removal_of(place);
    let label = label_of(place);
    let left_out = left_out_line(place, reached - removed);
    if removed == 0.0 {
        let mut message = vec![text::no_field(&scope_of(place), &label)];
        message.extend(left_out);
        return Ok(refuse("field.remove/no-field", message.join("\n")));
    }
    let undo = field_undo(context, place, &removal.filter, removed)?;
    let namespace = format!("{}.{}", place.database, place.collection);
    let mut lines = vec![question_of(place, removed)];
    lines.extend(left_out);
    Ok(run(Plan {
        title: undo_title(&text::remove::undo(&label), place),
        steps: vec![
            Step::Engine(update_many_step(place, &removal.filter, Json::Object(removal.update.clone()))),
            Step::App(layout_step(place, text::remove::layout_step(&label, &namespace), None)),
        ],
        danger: danger_of(
            place,
            &lines,
            undo.recorded,
            Buttons { some: text::remove::CONFIRM, all: text::remove::CONFIRM_ALL },
        ),
        touches: Some(documents_text(removed)),
        undo: undo.undo,
        publishes: true,
        after: after_of(place, text::remove::done(&label, removed, &place.collection)),
    }))
}

/// Feature: field.remove — refuses, counts, then plans the `$unset`.
///
/// # Errors
/// When it is not started on a column of a saved connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Err(Failure::new(
            "field.remove needs { connection, database, collection, field } of a saved connection.",
        ));
    };
    let refused = guard(
        &place,
        GuardCodes {
            read_only: "field.remove/read-only",
            view: "field.remove/view",
            invalid_filter: "field.remove/invalid-filter",
        },
    );
    if let Some(refused) = refused {
        return Ok(refused);
    }
    if let Some(invalid) = field_path_error(&place.field) {
        return Ok(refuse("field.remove/invalid-path", text::invalid_path(&label_of(&place), &invalid)));
    }
    let removal = removal_of(&place);
    let Some(reached) = count_of(answers, "reached") else {
        return Ok(count_need(context, &place, "reached", &removal.reached));
    };
    match count_of(answers, "removed") {
        None => Ok(count_need(context, &place, "removed", &removal.filter)),
        Some(removed) => remove_run(context, &place, reached, removed),
    }
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "field.remove", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::field::testing::{Start, danger_text, field_context, plan_of, read_of, started};
    use serde_json::json;

    fn context() -> Context {
        field_context("field.remove", json!({}))
    }

    fn undo_off() -> Context {
        field_context("field.remove", json!({ "datardo.undo.enabled": false }))
    }

    fn by_kind() -> Start {
        Start { filter: Some(json!({ "kind": "x" })), written: Some("{ kind: \"x\" }"), ..Start::field("tmp") }
    }

    fn counted(start: &Start, reached: u32, removed: u32) -> Answers {
        started(start, json!({ "reached": reached, "removed": removed }))
    }

    mod field_remove {
        use super::*;

        #[test]
        fn removes_tmp_from_every_matching_document_also_where_it_is_null() {
            let first = read_of(plan(&context(), &started(&Start::field("tmp"), json!({}))));
            assert_match(&first, &json!({ "key": "reached", "read": "query.count" }));
            assert_match(&first["args"], &json!({ "filter": "{ tmp: { $exists: true } }" }));
            let removed = plan_of(plan(&context(), &counted(&Start::field("tmp"), 4, 4)));
            assert_eq!(
                removed["steps"][0]["text"],
                "db.people.updateMany({ tmp: { $exists: true } }, { $unset: { tmp: \"\" } })"
            );
        }

        #[test]
        fn removes_meta_a_where_meta_is_a_sub_document_and_counts_a_document_where_meta_is_an_array() {
            let removed = plan_of(plan(&context(), &counted(&Start::field("meta.a"), 3, 2)));
            assert_eq!(
                removed["steps"][0]["text"],
                "db.people.updateMany({ $and: [{ \"meta.a\": { $exists: true } }, { meta: { $not: { $type: \"array\" } } }] }, \
                 { $unset: { \"meta.a\": \"\" } })"
            );
            assert_eq!(
                danger_text(&removed),
                "Remove meta.a from 2 documents of people?\n\
                 1 document where meta.a is inside an array is left out: remove it from the elements with Update many and $[].\n\
                 The filter is empty, so every document of the collection is affected."
            );
        }

        #[test]
        fn removes_items_sku_from_the_elements_of_items_leaving_out_a_document_where_items_is_not_an_array() {
            let start = Start { array: Some("items"), ..Start::field("items.sku") };
            let removed = plan_of(plan(&context(), &counted(&start, 4, 3)));
            assert_eq!(
                removed["steps"][0]["text"],
                "db.people.updateMany({ $and: [{ \"items.sku\": { $exists: true } }, { items: { $type: \"array\" } }] }, \
                 { $unset: { \"items.$[].sku\": \"\" } })"
            );
            let text = danger_text(&removed);
            let lines: Vec<&str> = text.split('\n').collect();
            assert_eq!(lines[0], "Remove items[].sku from the elements of items in 3 documents of people?");
            assert_eq!(lines[1], "1 document where items isn't an array is left out.");
            assert_eq!(removed["title"], "Remove field items[].sku");
        }

        #[test]
        fn with_an_empty_filter_and_the_undo_history_on_removes_in_all_with_no_name_to_type() {
            let removed = plan_of(plan(&context(), &counted(&Start::field("tmp"), 7, 7)));
            assert_match(&removed["danger"], &json!({ "kind": "confirm", "button": "Remove in all" }));
            assert!(danger_text(&removed).contains("Remove tmp from 7 documents of people?"));
        }

        #[test]
        fn with_an_empty_filter_and_the_undo_history_off_asks_to_type_people() {
            let removed = plan_of(plan(&undo_off(), &counted(&Start::field("tmp"), 7, 7)));
            assert_match(
                &removed["danger"],
                &json!({ "kind": "destructive", "button": "Remove in all", "name": "people" }),
            );
        }

        #[test]
        fn with_a_filter_and_the_undo_history_off_confirms_with_remove() {
            let removed = plan_of(plan(&undo_off(), &counted(&by_kind(), 2, 2)));
            assert_match(&removed["danger"], &json!({ "kind": "confirm", "button": "Remove" }));
            assert_eq!(removed["title"], "Remove field tmp where { kind: \"x\" }");
        }

        #[test]
        fn takes_the_column_tmp_out_of_the_columns_layout() {
            let removed = plan_of(plan(&context(), &counted(&Start::field("tmp"), 1, 1)));
            assert_match(
                &removed["steps"][1],
                &json!({ "kind": "app", "action": "table.rename-in-layout", "args": { "from": "tmp" } }),
            );
            assert!(removed["steps"][1]["args"].get("to").is_none());
        }

        #[test]
        fn is_in_the_undo_history_as_remove_field_tmp_and_publishes_for_redis_oplog() {
            let removed = plan_of(plan(&context(), &counted(&Start::field("tmp"), 1, 1)));
            assert_eq!(removed["title"], "Remove field tmp");
            assert_eq!(removed["publishes"], true);
            assert_match(&removed["after"][0], &json!({ "text": "Removed tmp from 1 document of people." }));
        }

        #[test]
        fn says_that_no_document_has_the_field_with_the_documents_left_out() {
            assert_json(
                &plan(&context(), &counted(&Start::field("meta.a"), 2, 0)).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "field.remove/no-field",
                    "message": "No document of people has meta.a.\n2 documents where meta.a is inside an array are left out: remove it from the elements with Update many and $[].",
                }),
            );
        }

        #[test]
        fn is_refused_on_a_view_and_on_a_read_only_connection() {
            let view = Start { view: true, ..Start::field("tmp") };
            assert_match(
                &plan(&context(), &started(&view, json!({}))).unwrap(),
                &json!({ "code": "field.remove/view" }),
            );
            let production = Start { connection: Some("c-production"), ..Start::field("tmp") };
            assert_match(
                &plan(&context(), &started(&production, json!({}))).unwrap(),
                &json!({ "code": "field.remove/read-only" }),
            );
        }
    }
}
