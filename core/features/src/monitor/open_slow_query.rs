//! Ported from `src/features/monitor/open-slow-query.ts`
//! Feature: monitor.open-slow-query
//!
//! Puts the filter, sort and projection of a slow operation, or its pipeline, in the collection tab, and runs it; with
//! **Explain**, on the Explain section. Started with `{ connection, namespace, kind, query, explain }`, the example of
//! a group or an operation of the Slow queries section. One app step, `monitor.open-query`, which the main process
//! carries out: `{ connection, database, collection, filter?, sort?, projection?, pipeline?, explain }`, opening the
//! tab (`tab.open`) when none is open. It writes nothing: an `update` or a `delete` opens as the filter that chose its
//! documents. Ported from Mongoster's `src/monitor.ts › openOperation`, `src/shared/profile.ts › canOpen`.

use super::parts::ejson::{is_record, list_of, record_of};
use super::parts::requests::split_namespace;
use super::parts::slow_text::open as open_text;
use super::types::{QueryParts, is_on, required_connection, start_args, text_arg};
use crate::aggregate::from_text::BODY_WIDTH;
use crate::aggregate::mongosh::format::{Layout as StageLayout, formatted_value as stage_text};
use crate::nav::types::app_step;
use crate::query::format::{Layout, formatted_value};
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Undo, refuse, run};
use datardo_shared::json::{Json, JsonObject};
use serde_json::json;

/// The kinds of operation that open in their collection.
const OPENING_KINDS: [&str; 7] = ["find", "aggregate", "count", "distinct", "findAndModify", "update", "delete"];

/// Whether an operation opens in its collection: a query on a collection whose name does not start with `$cmd`.
#[must_use]
pub fn can_open(kind: &str, namespace: &str) -> bool {
    let (_, collection) = split_namespace(namespace);
    OPENING_KINDS.contains(&kind) && !collection.is_empty() && !collection.starts_with("$cmd")
}

/// The query parts of the arguments.
fn query_of_args(value: Option<&Json>) -> QueryParts {
    let fields = record_of(value);
    let part = |name: &str| fields.and_then(|fields| fields.get(name)).filter(|value| is_record(*value)).cloned();
    QueryParts {
        filter: part("filter"),
        sort: part("sort"),
        projection: part("projection"),
        pipeline: fields
            .and_then(|fields| fields.get("pipeline"))
            .filter(|pipeline| pipeline.is_array())
            .map(|pipeline| list_of(pipeline).to_vec()),
        update: None,
    }
}

/// What is put in the query bar: the projection only for a `find`, the sort for a `find` and a `findAndModify`.
#[must_use]
pub fn opened_query(kind: &str, query: &QueryParts) -> QueryParts {
    if kind == "aggregate" {
        return QueryParts { pipeline: Some(query.pipeline.clone().unwrap_or_default()), ..QueryParts::default() };
    }
    let with_sort = kind == "find" || kind == "findAndModify";
    QueryParts {
        filter: Some(query.filter.clone().unwrap_or_else(|| json!({}))),
        sort: if with_sort { query.sort.clone() } else { None },
        projection: if kind == "find" { query.projection.clone() } else { None },
        ..QueryParts::default()
    }
}

/// Feature: monitor.open-slow-query — the one app step; refused for an operation that does not open.
///
/// # Errors
/// When the feature is started on no connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = required_connection(context, &args)?;
    let namespace = text_arg(&args, "namespace").unwrap_or("");
    let kind = text_arg(&args, "kind").unwrap_or("");
    if !can_open(kind, namespace) {
        return Ok(refuse("monitor.open-slow-query/unsupported", open_text::CANNOT_OPEN));
    }
    let (database, collection) = split_namespace(namespace);
    let opened = opened_query(kind, &query_of_args(args.get("query")));
    let step_text = if opened.pipeline.is_none() {
        let filter = opened.filter.clone().unwrap_or_else(|| json!({}));
        open_text::filter(namespace, &formatted_value(&filter, Layout::OneLine, None))
    } else {
        open_text::pipeline(namespace)
    };
    let mut step_args = JsonObject::new();
    step_args.insert("connection".to_owned(), Json::from(connection.id.as_str()));
    step_args.insert("database".to_owned(), Json::from(database));
    step_args.insert("collection".to_owned(), Json::from(collection));
    if let Json::Object(parts) = serde_json::to_value(&opened)? {
        step_args.extend(parts);
    }
    step_args.insert("explain".to_owned(), Json::Bool(is_on(&args, "explain")));
    Ok(run(Plan {
        title: open_text::title(namespace),
        steps: vec![app_step(&step_text, "monitor.open-query", Json::Object(step_args))],
        danger: Danger::None,
        touches: None,
        undo: Undo::Cannot { cannot: open_text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// A stage of a pipeline as the pipeline editor holds it: its operator, its body in mongosh syntax, enabled.
fn stage_of(stage: &Json) -> Json {
    match record_of(stage).and_then(|fields| fields.iter().next()) {
        None => json!({ "name": "", "body": "", "enabled": true }),
        Some((name, body)) => json!({
            "name": name,
            "body": stage_text(body, StageLayout::Pretty { width: BODY_WIDTH, level: None }),
            "enabled": true,
        }),
    }
}

/// The query the app step `monitor.open-query` puts in the collection tab, as a saved query is loaded there
/// (`saved-query.run`): a find's filter, sort and projection in mongosh syntax, or a pipeline's stages, each enabled.
#[must_use]
pub fn opened_query_text(args: &Json) -> Json {
    let fields = record_of(args);
    let field = |name: &str| fields.and_then(|fields| fields.get(name));
    if let Some(pipeline @ Json::Array(_)) = field("pipeline") {
        return json!({ "kind": "pipeline", "stages": list_of(pipeline).iter().map(stage_of).collect::<Vec<_>>() });
    }
    let part = |name: &str| match field(name) {
        Some(value) if is_record(value) => formatted_value(value, Layout::OneLine, None),
        _ => String::new(),
    };
    json!({ "kind": "find", "filter": part("filter"), "sort": part("sort"), "projection": part("projection") })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "monitor.open-slow-query", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::testing::{context_on, local, monitor_state, plan_of, production, started_with};
    use datardo_shared::js::json_text;
    use datardo_shared::json::to_json;

    fn query() -> Json {
        json!({ "filter": { "status": "paid" }, "sort": { "createdAt": -1 }, "projection": { "total": 1 } })
    }

    fn open_with(kind: &str, parts: &Json, explain: bool) -> Decided<Outcome> {
        let context = context_on("monitor.open-slow-query", &local(), monitor_state());
        plan(
            &context,
            &started_with(json!({
                "connection": "c-local", "namespace": "shop.orders", "kind": kind, "query": parts, "explain": explain,
            })),
        )
    }

    fn first_step(outcome: Decided<Outcome>) -> Json {
        to_json(&plan_of(outcome).steps[0])
    }

    mod monitor_open_slow_query {
        use super::*;

        #[test]
        fn opens_a_find_of_shop_orders_with_its_filter_sort_and_projection() {
            let shown = plan_of(open_with("find", &query(), false));
            assert_eq!(shown.title, "Open shop.orders");
            assert_eq!(
                to_json(&shown.steps),
                json!([{
                    "kind": "app",
                    "text": "open shop.orders with the filter { status: \"paid\" }",
                    "action": "monitor.open-query",
                    "args": {
                        "connection": "c-local",
                        "database": "shop",
                        "collection": "orders",
                        "filter": { "status": "paid" },
                        "sort": { "createdAt": -1 },
                        "projection": { "total": 1 },
                        "explain": false,
                    },
                }])
            );
            assert_eq!(shown.danger, Danger::None);
        }

        #[test]
        fn leaves_the_projection_out_of_a_count() {
            let step = first_step(open_with("count", &query(), false));
            assert_eq!(step["args"]["filter"], json!({ "status": "paid" }));
            assert!(!json_text(&step).contains("projection"));
        }

        #[test]
        fn opens_an_aggregate_with_its_pipeline() {
            let pipeline = json!([{ "$match": { "status": "paid" } }, { "$limit": 10 }]);
            let step = first_step(open_with("aggregate", &json!({ "pipeline": pipeline }), false));
            assert_eq!(step["text"], json!("open shop.orders with the pipeline"));
            assert_eq!(step["args"]["pipeline"], pipeline);
        }

        #[test]
        fn opens_the_same_with_explain() {
            assert_eq!(first_step(open_with("find", &query(), true))["args"]["explain"], json!(true));
        }

        #[test]
        fn opens_an_update_as_its_filter_also_on_a_read_only_connection() {
            let update = json!({ "filter": { "_id": 7 }, "update": { "$set": { "status": "paid" } } });
            let context = context_on("monitor.open-slow-query", &production(), monitor_state());
            let step = first_step(plan(
                &context,
                &started_with(json!({
                    "connection": "c-production", "namespace": "shop.orders", "kind": "update", "query": update,
                })),
            ));
            assert_eq!(step["args"]["filter"], json!({ "_id": 7 }));
            assert!(!json_text(&step).contains("$set"));
        }

        #[test]
        fn does_not_open_shop_cmd_aggregate_nor_an_insert() {
            assert!(!can_open("aggregate", "shop.$cmd.aggregate"));
            assert!(!can_open("insert", "shop.orders"));
            assert_eq!(
                to_json(&open_with("insert", &json!({}), false).unwrap()),
                json!({
                    "kind": "refuse",
                    "code": "monitor.open-slow-query/unsupported",
                    "message": "This operation cannot be opened in its collection.",
                })
            );
        }

        /// From `test/unit/monitor/page-choices.test.ts`.
        #[test]
        fn gives_the_collection_tab_the_filter_the_sort_and_the_projection_as_one_line_texts_in_mongosh_syntax() {
            let opened = opened_query_text(&json!({
                "filter": { "status": "paid" },
                "sort": { "createdAt": { "$numberInt": "-1" } },
                "projection": { "total": 1 },
            }));
            assert_eq!(
                opened,
                json!({
                    "kind": "find",
                    "filter": "{ status: \"paid\" }",
                    "sort": "{ createdAt: -1 }",
                    "projection": "{ total: 1 }",
                })
            );
        }

        /// From `test/unit/monitor/page-choices.test.ts`.
        #[test]
        fn gives_the_pipeline_editor_one_enabled_stage_per_stage_of_the_pipeline() {
            let opened =
                opened_query_text(&json!({ "pipeline": [{ "$match": { "status": "paid" } }, { "$limit": 5 }] }));
            assert_eq!(opened["kind"], json!("pipeline"));
            let stages: Vec<_> = opened["stages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|stage| (stage["name"].clone(), stage["enabled"].clone()))
                .collect();
            assert_eq!(stages, [(json!("$match"), json!(true)), (json!("$limit"), json!(true))]);
        }
    }
}
