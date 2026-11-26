//! Ported from `src/features/relation/open-referenced.ts`
//! Feature: relation.open-referenced
//!
//! Opens the collection a reference leads to, filtered on the documents the value names (`relation.targets`). Started
//! from a line of **Go from here**, a cell or its menu with `{ connection, database, outgoing, path, value, label? }`:
//! the outgoing references of the collection, the field's path and its value; `label` (`users._id`) when the line or
//! the entry names one target. When the field refers to several collections and none is named, the user picks one.

use super::model::args::{json_arg, relations_arg, required_start};
use super::model::open_filtered::open_filtered_plan;
use super::targets::reference_targets;
use super::text;
use super::types::ReferenceTarget;
use crate::nav::types::app_plan;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, ask, run};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};

/// The question when the field refers to several collections: one of their labels, each with its filter.
#[must_use]
pub fn target_question(targets: &[ReferenceTarget]) -> Question {
    Question {
        title: text::open::REFERENCED_TITLE.to_owned(),
        text: None,
        button: text::open::PICK_BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "target".to_owned(),
            label: text::open::PICK.to_owned(),
            choices: targets
                .iter()
                .map(|each| Choice {
                    value: each.label.clone(),
                    label: each.label.clone(),
                    description: Some(each.filter_text.clone()),
                    color: None,
                    element: None,
                })
                .collect(),
            default: None,
        })],
        element: None,
        about: None,
        key: None,
    }
}

fn chosen<'a>(targets: &'a [ReferenceTarget], label: Option<&Json>) -> Option<&'a ReferenceTarget> {
    let Some(Json::String(label)) = label else {
        return None;
    };
    targets.iter().find(|each| each.label == *label)
}

/// Feature: relation.open-referenced — `open shop.users with the filter { _id: ObjectId("…") }`.
///
/// # Errors
///
/// When it is started on no database, or with `outgoing` references that are not relations.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let (args, place) = required_start(context, answers)?;
    let path = args.get("path").and_then(Json::as_str).unwrap_or("");
    let targets =
        reference_targets(&relations_arg(&args, "outgoing")?, path, json_arg(&args, "value"), &place.database);
    let named = chosen(&targets, args.get("label")).or_else(|| chosen(&targets, answers.get("target")));
    let target = if targets.len() == 1 { targets.first() } else { named };
    if let Some(target) = target {
        return Ok(open_filtered_plan(&place, target, text::open::REFERENCED_TITLE));
    }
    Ok(if targets.len() > 1 && !answers.contains_key("target") {
        ask(target_question(&targets))
    } else {
        run(app_plan(text::open::REFERENCED_TITLE, Vec::new(), Vec::new()))
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "relation.open-referenced", plan };

#[cfg(test)]
mod tests {
    mod relation_open_referenced {
        use super::super::*;
        use crate::relation::model::open_filtered::OPEN_FILTERED_ACTION;
        use crate::relation::targets::collection_references;
        use crate::relation::testing::{ada, context_on, oid, plan_of, question_of, shop_references};
        use datardo_shared::json::{JsonObject, to_json};
        use serde_json::json;

        fn follow(path: &str, value: Json, more: Json, label: Option<&str>) -> Outcome {
            let outgoing = collection_references(&shop_references(), "orders").outgoing;
            let mut args = json!({ "connection": "c-local", "database": "shop", "outgoing": outgoing, "path": path, "value": value });
            if let Some(label) = label {
                args["label"] = json!(label);
            }
            let mut answers = JsonObject::new();
            answers.insert("args".to_owned(), args);
            if let Json::Object(more) = more {
                answers.extend(more);
            }
            plan(&context_on("relation.open-referenced", None), &answers).unwrap()
        }

        fn steps(outcome: Outcome) -> Json {
            to_json(&plan_of(outcome).steps)
        }

        #[test]
        fn opens_shop_users_with_the_filter_of_the_customer_then_runs_the_query() {
            let opened = to_json(&plan_of(follow("customer", ada(), json!({}), None)));
            assert_eq!(
                opened["steps"],
                json!([{
                    "kind": "app",
                    "text": "open shop.users with the filter { _id: ObjectId(\"65f1c0a2b3d4e5f6a7b8c9aa\") }",
                    "action": OPEN_FILTERED_ACTION,
                    "args": {
                        "connection": "c-local",
                        "database": "shop",
                        "collection": "users",
                        "filter": "{ _id: ObjectId(\"65f1c0a2b3d4e5f6a7b8c9aa\") }",
                        "filterJson": { "_id": ada() },
                        "sort": "",
                        "projection": ""
                    }
                }])
            );
            // The window shows the filter in the bar of the tab and runs it: the plan starts nothing after its step.
            assert_eq!(opened["after"], json!([]));
            assert_eq!(opened["danger"], json!({ "kind": "none" }));
            assert_eq!(opened["undo"], json!({ "cannot": "Nothing is written; Back returns to where you were." }));
        }

        #[test]
        fn opens_the_3_values_of_a_cell_holding_3_references_with_in() {
            let opened = steps(follow("tagIds", json!([oid("01"), oid("02"), oid("03")]), json!({}), None));
            assert_eq!(opened[0]["args"]["collection"], json!("tags"));
            assert_eq!(opened[0]["args"]["filterJson"], json!({ "_id": { "$in": [oid("01"), oid("02"), oid("03")] } }));
        }

        #[test]
        fn asks_where_to_open_a_field_that_refers_to_users_and_admins_and_opens_the_one_chosen() {
            let question = question_of(follow("owner", ada(), json!({}), None));
            let Some(Field::PickOne(field)) = question.fields.first() else { panic!("expected a pick-one") };
            assert_eq!(field.key, "target");
            assert_eq!(field.label, "Open the referenced document in");
            let labels: Vec<&str> = field.choices.iter().map(|choice| choice.label.as_str()).collect();
            assert_eq!(labels, ["users._id", "admins._id"]);
            let chosen = steps(follow("owner", ada(), json!({ "target": "admins._id" }), None));
            assert_eq!(chosen[0]["args"]["collection"], json!("admins"));
        }

        #[test]
        fn opens_nothing_when_the_question_is_closed() {
            assert_eq!(steps(follow("owner", ada(), json!({ "target": null }), None)), json!([]));
        }

        #[test]
        fn opens_the_collection_a_line_names_without_asking() {
            let opened = steps(follow("owner", ada(), json!({}), Some("users._id")));
            assert_eq!(opened[0]["args"]["collection"], json!("users"));
        }

        #[test]
        fn opens_a_reference_to_a_unique_field_on_that_field() {
            let opened = steps(follow("customerEmail", json!("ada@example.com"), json!({}), None));
            assert_eq!(opened[0]["args"]["collection"], json!("users"));
            assert_eq!(opened[0]["args"]["filter"], json!("{ email: \"ada@example.com\" }"));
        }

        #[test]
        fn is_allowed_on_a_read_only_connection_it_writes_nothing() {
            let opened = steps(follow("customer", ada(), json!({}), None));
            assert!(opened.as_array().unwrap().iter().all(|step| step["kind"] == json!("app")));
        }
    }
}
