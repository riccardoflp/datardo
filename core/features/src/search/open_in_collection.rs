//! Ported from `src/features/search/open-in-collection.ts`
//! Feature: search.open-in-collection
//!
//! Opens the collection tab of a group filtered on the documents the search found in it: `open shop.orders with the
//! filter { _id: { $in: [ObjectId("…"), ObjectId("…")] } }`, with the `_id`s kept (the first 1,000, in the order they
//! were found), or `{ _id: ObjectId("…") }` for one document; the sort and the projection are empty, and the window runs
//! the query. Nothing is written, so it works on a read-only connection, where the tab opens read-only.
//!
//! Started with `{ connection, database, collection, ids, found }` from a group (the `_id`s kept and the number of
//! documents found), or `{ connection, database, collection, id }` from an item.

use super::text;
use crate::nav::types::{app_plan, app_step, start_args};
use crate::query::format::{Layout, formatted_value};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Undo, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_number_text;
use datardo_shared::json::Json;
use serde_json::json;

/// The app action that opens a collection tab (or makes it active) on its Documents section with a filter.
pub const OPEN_FILTERED_ACTION: &str = "query.open-filtered";

/// The `_id`s a step's text shows; the others are counted (`runner.step-text` cuts lists the same way).
pub const IDS_SHOWN: usize = 10;

/// The collection a plan opens, the `_id`s kept and the number of documents found.
struct OpenArgs {
    connection: ConnectionId,
    database: String,
    collection: String,
    ids: Vec<Json>,
    found: f64,
}

fn open_args(answers: &Answers) -> Option<OpenArgs> {
    let args = start_args(answers);
    let text_of = |name: &str| args.get(name).and_then(Json::as_str).map(str::to_owned);
    let (Some(connection), Some(database), Some(collection)) =
        (text_of("connection"), text_of("database"), text_of("collection"))
    else {
        return None;
    };
    let connection = ConnectionId::from(connection);
    if let Some(id) = args.get("id") {
        return Some(OpenArgs { connection, database, collection, ids: vec![id.clone()], found: 1.0 });
    }
    let kept = match args.get("ids") {
        Some(Json::Array(ids)) => ids.clone(),
        _ => Vec::new(),
    };
    let count = kept.len() as f64;
    // A JSON number is never NaN, so `f64::max` is `Math.max`.
    let found = args.get("found").and_then(Json::as_f64).map_or(count, |found| found.max(count));
    Some(OpenArgs { connection, database, collection, ids: kept, found })
}

/// The filter of the documents found: `{ _id: <id> }` for one, `{ _id: { $in: [<ids>] } }` for several.
#[must_use]
pub fn found_filter(ids: &[Json]) -> Json {
    match ids {
        [only] => json!({ "_id": only }),
        _ => json!({ "_id": { "$in": ids } }),
    }
}

/// The filter as the step shows it: the first 10 `_id`s, and how many more.
fn shown_filter(ids: &[Json]) -> String {
    if ids.len() <= IDS_SHOWN {
        return formatted_value(&found_filter(ids), Layout::OneLine, None);
    }
    let shown: Vec<String> = ids.iter().take(IDS_SHOWN).map(|id| formatted_value(id, Layout::OneLine, None)).collect();
    format!(
        "{{ _id: {{ $in: [{}, … and {} more] }} }}",
        shown.join(", "),
        js_number_text((ids.len() - IDS_SHOWN) as f64)
    )
}

/// Feature: search.open-in-collection — the collection tab with the filter of the documents found.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(asked) = open_args(answers).filter(|asked| !asked.ids.is_empty()) else {
        let mut empty = app_plan(text::TITLE, Vec::new(), Vec::new());
        empty.undo = Undo::Cannot { cannot: text::open::NOTHING_WRITTEN.to_owned() };
        return Ok(run(empty));
    };
    let namespace = format!("{}.{}", asked.database, asked.collection);
    let filter = found_filter(&asked.ids);
    let step = app_step(
        &text::open::step(&namespace, &shown_filter(&asked.ids)),
        OPEN_FILTERED_ACTION,
        json!({
            "connection": asked.connection,
            "database": asked.database,
            "collection": asked.collection,
            "filter": formatted_value(&filter, Layout::Filter, None),
            "filterJson": filter,
            "sort": "",
            "projection": "",
        }),
    );
    let kept = asked.ids.len() as f64;
    let more = if asked.found > kept {
        vec![After::Notify {
            level: Level::Info,
            text: text::open::more(&asked.collection, kept, asked.found),
            actions: None,
            details: None,
            element: None,
        }]
    } else {
        Vec::new()
    };
    // The window shows the filter in the bar of the tab and runs it (`query.run`), as for a saved query.
    let mut opened = app_plan(&text::open::title(&namespace), vec![step], more);
    opened.danger = NO_DANGER;
    opened.undo = Undo::Cannot { cannot: text::open::NOTHING_WRITTEN.to_owned() };
    Ok(run(opened))
}

/// The feature, as the runner starts it.
pub const OPEN_IN_COLLECTION: OperationFeature = OperationFeature { id: "search.open-in-collection", plan };

#[cfg(test)]
mod tests {
    mod search_open_in_collection {
        use super::super::*;
        use crate::connection::testing::{answers, assert_json, assert_match, plan_of};
        use crate::search::testing::{context_on, int, local, long, object_id, production, uuid};
        use datardo_shared::connection::ConnectionView;
        use datardo_shared::json::to_json;

        fn first() -> Json {
            object_id("65f1c0a2b3d4e5f6a7b8c9d0")
        }

        fn second() -> Json {
            object_id("65f1c0a2b3d4e5f6a7b8c9d1")
        }

        fn third() -> Json {
            object_id("65f1c0a2b3d4e5f6a7b8c9d2")
        }

        fn opened_on(args: Json, on: &ConnectionView) -> Json {
            let mut context = context_on("search.open-in-collection");
            context.target = datardo_shared::target::Target::Connection { connection: on.saved.id.clone() };
            let mut started = json!({ "connection": on.saved.id, "database": "shop", "collection": "orders" });
            if let (Some(started), Json::Object(args)) = (started.as_object_mut(), args) {
                started.extend(args);
            }
            plan_of(&to_json(&plan(&context, &answers(json!({ "args": started }))).unwrap()))
        }

        fn opened(args: Json) -> Json {
            opened_on(args, &local())
        }

        fn step_of(plan: &Json) -> Json {
            let step = plan["steps"][0].clone();
            assert_eq!(step["kind"], "app", "Expected an app step");
            step
        }

        #[test]
        fn opens_shop_orders_filtered_on_the_three_ids_of_its_group_and_runs_the_query() {
            let plan = opened(json!({ "ids": [first(), second(), third()], "found": 3 }));
            let step = step_of(&plan);
            assert_eq!(
                step["text"],
                json!(
                    "open shop.orders with the filter { _id: { $in: [ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d0\"), ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d1\"), ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d2\")] } }"
                )
            );
            assert_match(
                &step["args"],
                &json!({ "filterJson": { "_id": { "$in": [first(), second(), third()] } }, "sort": "", "projection": "" }),
            );
            // The window shows the filter in the bar of the tab and runs it: the plan starts nothing after its step.
            assert_json(&plan["after"], &json!([]));
            assert_json(&plan["danger"], &json!({ "kind": "none" }));
        }

        #[test]
        fn filters_on_one_id_without_in_for_a_group_of_one_document() {
            let step = step_of(&opened(json!({ "ids": [first()], "found": 1 })));
            assert_eq!(
                step["text"],
                json!("open shop.orders with the filter { _id: ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d0\") }")
            );
        }

        #[test]
        fn keeps_1_000_ids_of_2_345_and_says_so_in_a_notification() {
            let ids: Vec<Json> = (0..1000).map(int).collect();
            let plan = opened(json!({ "ids": ids, "found": 2345 }));
            let step = step_of(&plan);
            assert_eq!(step["args"]["filterJson"]["_id"]["$in"].as_array().unwrap().len(), 1000);
            assert!(step["text"].as_str().unwrap().contains(", … and 990 more] } }"));
            assert!(plan["after"].as_array().unwrap().contains(&json!({
                "kind": "notify",
                "level": "info",
                "text": "orders: the filter has the first 1,000 of 2,345 matching documents.",
            })));
        }

        #[test]
        fn opens_one_item_alone_from_its_menu_whatever_the_number_of_documents_of_its_group() {
            let plan = opened(json!({ "id": second() }));
            assert_eq!(
                step_of(&plan)["text"],
                json!("open shop.orders with the filter { _id: ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d1\") }")
            );
            assert!(!plan["after"].as_array().unwrap().iter().any(|each| each["kind"] == "notify"));
        }

        #[test]
        fn writes_each_id_with_its_type() {
            let texts: Vec<Json> = [
                long("42"),
                json!("A-17"),
                uuid("3f2b8c1e-5d4a-4e7b-9c6f-1a2b3c4d5e6f"),
                json!({ "a": int(1), "b": int(2) }),
            ]
            .into_iter()
            .map(|id| step_of(&opened(json!({ "id": id })))["text"].clone())
            .collect();
            assert_json(
                &texts,
                &json!([
                    "open shop.orders with the filter { _id: NumberLong(42) }",
                    "open shop.orders with the filter { _id: \"A-17\" }",
                    "open shop.orders with the filter { _id: UUID(\"3f2b8c1e-5d4a-4e7b-9c6f-1a2b3c4d5e6f\") }",
                    "open shop.orders with the filter { _id: { a: 1, b: 2 } }",
                ]),
            );
        }

        #[test]
        fn filters_on_the_documents_found_so_far_while_the_search_runs() {
            assert_match(
                &step_of(&opened(json!({ "ids": [first(), second()], "found": 2 })))["args"],
                &json!({ "filterJson": { "_id": { "$in": [first(), second()] } } }),
            );
        }

        #[test]
        fn works_on_a_read_only_connection() {
            let plan = opened_on(json!({ "ids": [first()], "found": 1 }), &production());
            assert_eq!(plan["steps"].as_array().unwrap().len(), 1);
        }
    }
}
