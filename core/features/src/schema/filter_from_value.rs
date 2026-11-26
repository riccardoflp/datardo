//! Ported from `src/features/schema/filter-from-value.ts`
//! Feature: schema.filter-from-value
//!
//! A click on a value, a bar of a histogram or a type in the Schema section adds a condition on that field to the
//! filter of the query bar, and the sample is read again: the value itself (`status: "paid"`), the range of the bar
//! (`age: { $gte: 15, $lt: 20 }`) or the type (`total: { $type: "double" }`), on the path of the field. It writes nothing
//! to a deployment.
//!
//! Started with `{ tab?, filter, size?, path, click }`: the collection tab, the text of the filter as typed, the size of
//! **Sample**, the path of the field (`schema.analyze`), and what was clicked.
//!
//! The merging is the query bar's for a value dropped on it (`query.add-condition`, M9): until that card is built, a
//! stand-in here merges the condition into the parsed filter and writes it in the filter layout of `query.format`.

use crate::aggregate::mongosh::format::{Layout, formatted_value, is_typed_value};
use crate::aggregate::mongosh::parse::js_ordered;
use crate::aggregate::types::{PipelinePlace, collection_target, place_of, start_args};
use crate::schema::sample::{read_filter, sample_size};
use crate::schema::text;
use crate::schema::types::{BsonType, JsonDocument};
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The app action that puts a filter in the query bar of a collection tab and makes it blink once.
pub const SET_FILTER_ACTION: &str = "query.set-filter";

/// What was clicked: a value, a bar of a histogram (its bounds, as values of the type), or a type.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SchemaClick {
    /// A value.
    Value {
        /// The value, canonical Extended JSON.
        #[serde(default)]
        value: Json,
    },
    /// A bar of a histogram.
    Range {
        /// Its first bound, included.
        #[serde(default)]
        from: Json,
        /// Its last bound, excluded.
        #[serde(default)]
        to: Json,
    },
    /// A type.
    Type {
        /// The type.
        #[serde(rename = "type")]
        type_: BsonType,
    },
}

/// The condition a click adds on its field.
#[must_use]
pub fn condition_of(click: &SchemaClick) -> Json {
    match click {
        SchemaClick::Value { value } => value.clone(),
        SchemaClick::Range { from, to } => json!({ "$gte": from, "$lt": to }),
        SchemaClick::Type { type_ } => json!({ "$type": type_ }),
    }
}

/// A document of operators only: `{ $gte: 15 }`, not a value of a BSON type such as `{ $date: … }`.
fn operators_of(value: Option<&Json>) -> Option<&JsonObject> {
    let document = value.and_then(Json::as_object)?;
    if is_typed_value(value?) {
        return None;
    }
    (!document.is_empty() && document.keys().all(|key| key.starts_with('$'))).then_some(document)
}

/// A condition merged into a filter: operators join the operators the field already has, the new one replacing the
/// same one; a value replaces what the field had. A field already there keeps its place; a new one goes last.
#[must_use]
pub fn merged_condition(filter: &JsonDocument, path: &str, condition: &Json) -> JsonDocument {
    let merged = match (operators_of(Some(condition)), operators_of(filter.get(path))) {
        (Some(added), Some(before)) => {
            let mut joined = before.clone();
            for (key, value) in added {
                joined.insert(key.clone(), value.clone());
            }
            Json::Object(js_ordered(joined))
        }
        _ => condition.clone(),
    };
    let mut after = filter.clone();
    after.insert(path.to_owned(), merged);
    js_ordered(after)
}

fn empty_plan() -> Plan {
    Plan {
        title: text::filter::TITLE.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::filter::TAB_ONLY.to_owned() },
        publishes: false,
        after: vec![],
    }
}

/// What was clicked, when the arguments hold a click.
fn click_of(value: Option<&Json>) -> Option<SchemaClick> {
    let kind = value?.get("kind")?.as_str()?;
    if !matches!(kind, "value" | "range" | "type") {
        return None;
    }
    serde_json::from_value(value?.clone()).ok()
}

/// The step that sets the filter, and the read that analyzes what is left.
fn filter_plan(place: &PipelinePlace, after: JsonDocument, added: &JsonDocument, size: u64) -> Plan {
    let filter_text = formatted_value(&Json::Object(after.clone()), Layout::Filter);
    let one_line = formatted_value(&Json::Object(added.clone()), Layout::OneLine);
    let condition = one_line.strip_prefix("{ ").unwrap_or(&one_line);
    let condition = condition.strip_suffix(" }").unwrap_or(condition);
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::String(place.connection.0.clone()));
    args.insert("database".to_owned(), Json::String(place.database.clone()));
    args.insert("collection".to_owned(), Json::String(place.collection.clone()));
    let mut start = JsonObject::new();
    if let Some(tab) = &place.tab {
        args.insert("tab".to_owned(), Json::String(tab.0.clone()));
        start.insert("tab".to_owned(), Json::String(tab.0.clone()));
    }
    args.insert("filter".to_owned(), Json::String(filter_text.clone()));
    args.insert("filterJson".to_owned(), Json::Object(after));
    start.insert("filter".to_owned(), Json::String(filter_text));
    start.insert("size".to_owned(), Json::from(size));
    Plan {
        steps: vec![Step::App(AppStep {
            text: text::filter::step(condition, &place.collection),
            on_failure: None,
            group: None,
            action: SET_FILTER_ACTION.to_owned(),
            args: Json::Object(args),
        })],
        after: vec![After::Start {
            feature: FeatureId::from("schema.sample"),
            target: collection_target(place),
            args: Some(Json::Object(start)),
        }],
        ..empty_plan()
    }
}

/// Feature: schema.filter-from-value — the plan of a click in the table of the Schema section.
///
/// # Errors
/// Never: a click it cannot place plans nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers).cloned().unwrap_or_default();
    let place = place_of(context, answers);
    let path = args.get("path").and_then(Json::as_str).filter(|path| !path.is_empty());
    let (Some(place), Some(path), Some(click)) = (place, path, click_of(args.get("click"))) else {
        return Ok(run(empty_plan()));
    };
    let filter = match read_filter(args.get("filter"), context) {
        Ok(filter) => filter,
        Err(message) => {
            return Ok(refuse("schema.filter-from-value/invalid-filter", text::refusals::fix_filter(&message)));
        }
    };
    let condition = condition_of(&click);
    let after = merged_condition(&filter, path, &condition);
    let mut added = JsonObject::new();
    added.insert(path.to_owned(), condition);
    Ok(run(filter_plan(&place, after, &js_ordered(added), sample_size(args.get("size")))))
}

/// The feature, as the runner starts it.
pub const FILTER_FROM_VALUE: OperationFeature = OperationFeature { id: "schema.filter-from-value", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod schema_filter_from_value {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::schema::testing::{context_in_tab, context_on, int};
        use datardo_shared::feature::first_answers;
        use datardo_shared::json::to_json;
        use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};

        fn plan_of(outcome: Outcome) -> Plan {
            match outcome {
                Outcome::Run { plan } => *plan,
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        fn click(value: Json) -> SchemaClick {
            serde_json::from_value(value).unwrap()
        }

        /// The filter the plan of a click sets, as the query bar shows it, and the filter as Extended JSON.
        fn clicked(filter: &str, path: &str, click: &SchemaClick) -> (String, Json) {
            let args = json!({ "filter": filter, "path": path, "click": click });
            let outcome = plan(&context_on("schema.filter-from-value", false), &first_answers(args)).unwrap();
            let Some(Step::App(step)) = plan_of(outcome).steps.into_iter().next() else {
                panic!("Expected an app step");
            };
            (step.args["filter"].as_str().unwrap().to_owned(), step.args["filterJson"].clone())
        }

        /// The filter after a click, on one line in mongosh syntax.
        fn after(filter: &str, path: &str, click: &SchemaClick) -> String {
            mongosh_value(&clicked(filter, path, click).1, WHOLE_VALUE)
        }

        fn paid() -> SchemaClick {
            SchemaClick::Value { value: json!("paid") }
        }

        fn age_range() -> SchemaClick {
            SchemaClick::Range { from: int(15), to: int(20) }
        }

        fn document(value: Json) -> JsonDocument {
            value.as_object().unwrap().clone()
        }

        #[test]
        fn makes_an_empty_filter_status_paid_in_one_app_step_then_analyzes_again() {
            let args = json!({ "filter": "", "path": "status", "click": paid(), "size": 100 });
            let outcome =
                plan_of(plan(&context_in_tab("schema.filter-from-value", false), &first_answers(args)).unwrap());
            assert_eq!(outcome.steps.len(), 1);
            assert_match(
                &outcome.steps[0],
                &json!({
                    "kind": "app",
                    "text": "add status: \"paid\" to the filter of orders",
                    "action": SET_FILTER_ACTION,
                    "args": {
                        "connection": "c-local",
                        "database": "shop",
                        "collection": "orders",
                        "tab": "t1",
                        "filterJson": { "status": "paid" },
                    },
                }),
            );
            let [After::Start { feature, target, args: Some(args) }] = outcome.after.as_slice() else {
                panic!("Expected the start of schema.sample");
            };
            assert_eq!(feature.as_str(), "schema.sample");
            assert_match(target, &json!({ "kind": "collection", "collection": "orders" }));
            assert_eq!(args["tab"], json!("t1"));
            assert!(args["filter"].as_str().unwrap().contains("status: \"paid\""));
            assert_eq!(args["size"], json!(100));
            assert_eq!(to_json(&outcome.danger), json!({ "kind": "none" }));
            assert_eq!(
                to_json(&outcome.undo),
                json!({ "cannot": "It changes the filter of the tab, not a deployment, so nothing is recorded." })
            );
        }

        #[test]
        fn adds_the_range_of_a_bar_then_merges_the_type_into_it_then_replaces_the_value_of_status() {
            let first = after("{ status: \"paid\" }", "age", &age_range());
            assert_eq!(first, "{ status: \"paid\", age: { $gte: 15, $lt: 20 } }");
            let second = after(&first, "age", &click(json!({ "kind": "type", "type": "int" })));
            assert_eq!(second, "{ status: \"paid\", age: { $gte: 15, $lt: 20, $type: \"int\" } }");
            assert_eq!(
                after(&second, "status", &SchemaClick::Value { value: json!("new") }),
                "{ status: \"new\", age: { $gte: 15, $lt: 20, $type: \"int\" } }"
            );
        }

        #[test]
        fn gives_each_click_of_the_card_its_condition() {
            let at = SchemaClick::Range {
                from: json!({ "$date": { "$numberLong": "1705536000000" } }),
                to: json!({ "$date": { "$numberLong": "1708128000000" } }),
            };
            assert_eq!(
                after("", "at", &at),
                "{ at: { $gte: ISODate(\"2024-01-18T00:00:00.000Z\"), $lt: ISODate(\"2024-02-17T00:00:00.000Z\") } }"
            );
            assert_eq!(
                after("", "total", &click(json!({ "kind": "type", "type": "double" }))),
                "{ total: { $type: \"double\" } }"
            );
            assert_eq!(after("", "tags", &SchemaClick::Value { value: json!("a") }), "{ tags: \"a\" }");
            assert_eq!(after("", "items.sku", &SchemaClick::Value { value: json!("A1") }), "{ \"items.sku\": \"A1\" }");
        }

        #[test]
        fn adds_an_object_id_as_an_object_id_and_a_long_value_as_a_number_that_matches_it() {
            let id = json!({ "$oid": "65f1c0de9a1b2c3d4e5f6a01" });
            assert_eq!(clicked("", "_id", &SchemaClick::Value { value: id.clone() }).1, json!({ "_id": id }));
            assert_eq!(
                after("", "_id", &SchemaClick::Value { value: id }),
                "{ _id: ObjectId(\"65f1c0de9a1b2c3d4e5f6a01\") }"
            );
            let long = json!({ "$numberLong": "5" });
            assert_eq!(clicked("", "qty", &SchemaClick::Value { value: long.clone() }).1, json!({ "qty": long }));
        }

        #[test]
        fn writes_the_filter_as_the_query_bar_formats_a_filter_it_changes() {
            let (text, _) = clicked("{ status: \"paid\" }", "age", &age_range());
            assert!(text.contains("status: \"paid\""));
            assert!(text.contains("$gte: 15"));
        }

        #[test]
        fn adds_nothing_to_the_filter_status_and_says_why() {
            let args = json!({ "filter": "{ status: ", "path": "status", "click": paid() });
            let outcome = plan(&context_on("schema.filter-from-value", false), &first_answers(args)).unwrap();
            assert_match(&outcome, &json!({ "kind": "refuse", "code": "schema.filter-from-value/invalid-filter" }));
            let Outcome::Refuse { message, .. } = outcome else { panic!("Expected a refusal") };
            let reason = message.strip_prefix("Fix the filter before adding conditions by drag & drop: ").unwrap();
            assert!(!reason.is_empty());
            let args = json!({ "filter": "[1]", "path": "status", "click": paid() });
            let Outcome::Refuse { message, .. } =
                plan(&context_on("schema.filter-from-value", false), &first_answers(args)).unwrap()
            else {
                panic!("Expected a refusal")
            };
            assert_eq!(message, "Fix the filter before adding conditions by drag & drop: must be an object");
        }

        #[test]
        fn sends_nothing_to_the_server_itself_one_app_step_and_the_sample_read_after_it() {
            let args = json!({ "path": "status", "click": paid() });
            let outcome = plan_of(plan(&context_on("schema.filter-from-value", true), &first_answers(args)).unwrap());
            assert_eq!(outcome.steps.len(), 1);
            assert_eq!(to_json(&outcome.steps)[0]["kind"], json!("app"));
            let started: Vec<String> = outcome
                .after
                .iter()
                .map(|each| match each {
                    After::Start { feature, .. } => feature.as_str().to_owned(),
                    other => to_json(other)["kind"].as_str().unwrap().to_owned(),
                })
                .collect();
            assert_eq!(started, vec!["schema.sample"]);
        }

        #[test]
        fn plans_nothing_without_a_path_or_a_click() {
            let args = json!({ "path": "status" });
            let outcome = plan_of(plan(&context_on("schema.filter-from-value", false), &first_answers(args)).unwrap());
            assert!(outcome.steps.is_empty());
        }

        #[test]
        fn merges_operators_with_operators_and_lets_a_value_replace_them_a_new_field_going_last() {
            assert_eq!(condition_of(&click(json!({ "kind": "type", "type": "string" }))), json!({ "$type": "string" }));
            let filter = document(json!({ "a": { "$gte": int(1), "$lt": int(5) }, "b": "x" }));
            assert_eq!(
                Json::Object(merged_condition(&filter, "a", &json!({ "$lt": int(9) }))),
                json!({ "a": { "$gte": int(1), "$lt": int(9) }, "b": "x" })
            );
            assert_eq!(Json::Object(merged_condition(&filter, "a", &int(3))), json!({ "a": int(3), "b": "x" }));
            let dated = document(json!({ "d": { "$date": { "$numberLong": "0" } } }));
            assert_eq!(
                Json::Object(merged_condition(&dated, "d", &json!({ "$gte": int(1) }))),
                json!({ "d": { "$gte": int(1) } })
            );
            assert_eq!(merged_condition(&filter, "c", &json!("y")).keys().collect::<Vec<_>>(), vec!["a", "b", "c"]);
        }

        #[test]
        fn gives_the_plans_typescript_gives() {
            let cases: Json =
                serde_json::from_str(include_str!("../../tests/fixtures/schema/filter-from-value.json")).unwrap();
            for case in cases.as_array().unwrap() {
                let context = if case["inTab"] == json!(true) {
                    context_in_tab("schema.filter-from-value", false)
                } else {
                    context_on("schema.filter-from-value", false)
                };
                let outcome = plan(&context, &first_answers(case["args"].clone())).unwrap();
                assert_eq!(to_json(&outcome), case["outcome"], "{}", case["args"]);
                if let Outcome::Run { plan } = &outcome
                    && let Some(Step::App(step)) = plan.steps.first()
                {
                    let keys: Vec<&String> = step.args["filterJson"].as_object().unwrap().keys().collect();
                    let expected = &case["outcome"]["plan"]["steps"][0]["args"]["filterJson"];
                    assert_eq!(keys, expected.as_object().unwrap().keys().collect::<Vec<_>>(), "{}", case["args"]);
                }
            }
        }
    }
}
