//! Ported from `src/features/gridfs/drop-bucket.ts`
//! Feature: gridfs.drop-bucket
//!
//! Drops the two collections of a bucket, with every file in it: `db.fs.files.estimatedDocumentCount()` is read
//! first, for the number of files the confirmation shows, then two steps, `db.fs.files.drop()` and
//! `db.fs.chunks.drop()`, then, only when the connection keeps a color for the bucket or its `.chunks`, the step that
//! forgets it. Destructive: the name of the bucket is typed to confirm. The tabs of the bucket are closed and the tree
//! is read again. Started with `{ connection, database, bucket }`. Ported from Mongoster's `dropBucket`.

use super::list::list_args;
use super::text;
use super::types::{
    BucketPart, BucketPlace, bucket_args, bucket_place, bucket_request, bucket_step, refused_read_only, where_text,
};
use super::write::plan::{WritePlan, close_bucket_tabs, notify_success, refresh_after, write_plan};
use crate::document::write::values::number_of;
use crate::tree::color_of::Dropped;
use crate::tree::parts::forget_step::forget_step;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{
    Answers, AppStep, Context, Danger, Decided, OperationFeature, Outcome, ReadFeature, ReadRequest, ReadStart, Reply,
    Step, need_read, run,
};
use datardo_shared::json::{Json, js_number};
use datardo_shared::state::connections::saved_connection;

/// The identifier of the read of the number of files.
pub const COUNT_READ_ID: &str = "gridfs.drop-bucket:count";

fn count_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = list_args(args);
    let count = bucket_request(&asked.at, BucketPart::Files, "estimatedDocumentCount", Vec::new(), None);
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest { connection: asked.at.connection, request: EngineRequest::Mongodb(count) }],
        failed_requests: None,
    }))
}

fn count_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let reply = replies.first().map(Reply::to_json);
    Ok(js_number(number_of(reply.as_ref()).unwrap_or(0.0)))
}

/// `gridfs.drop-bucket:count`: `db.fs.files.estimatedDocumentCount()`.
pub const COUNT_READ: ReadFeature =
    ReadFeature { id: COUNT_READ_ID, request: count_request, parse: count_parse, after: None };

/// The step that forgets the color of the bucket and of its `.chunks`, when the connection keeps one (`tree.color-of`).
fn forget_of_bucket(context: &Context, place: &BucketPlace) -> Vec<AppStep> {
    let Some(connection) = saved_connection(&context.state.connections, &place.at.connection) else {
        return Vec::new();
    };
    forget_step(
        connection,
        &connection.saved.id,
        &Dropped::Bucket { database: place.at.database.clone(), bucket: place.at.bucket.clone() },
        &context.state.table.formatting.kept,
    )
}

/// Feature: gridfs.drop-bucket — the number of files, then the destructive plan of the two drops, and of forgetting
/// the color of the bucket once both succeeded.
///
/// # Errors
/// When the feature is started on no bucket.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = bucket_place(context, answers)?;
    let message = text::read_only_bucket(&place.connection_name);
    if let Some(refused) = refused_read_only(&place, "gridfs.drop-bucket/read-only", Some(message)) {
        return Ok(refused);
    }
    if !answers.contains_key("count") {
        return Ok(need_read("count", COUNT_READ_ID, Json::Object(bucket_args(&place.at))));
    }
    let count = answers.get("count").and_then(Json::as_f64).unwrap_or(0.0);
    let place_text = where_text(&place);
    let mut steps = vec![
        Step::Engine(bucket_step(&place.at, bucket_request(&place.at, BucketPart::Files, "drop", Vec::new(), None))),
        Step::Engine(bucket_step(&place.at, bucket_request(&place.at, BucketPart::Chunks, "drop", Vec::new(), None))),
    ];
    steps.extend(forget_of_bucket(context, &place).into_iter().map(Step::App));
    let mut after = close_bucket_tabs(context, &place.at);
    after.push(notify_success(text::drop_bucket::dropped(&place_text), Vec::new()));
    after.push(refresh_after(&place.at));
    Ok(run(write_plan(WritePlan {
        title: text::drop_bucket::plan(&place_text),
        steps,
        danger: Danger::Destructive {
            text: format!(
                "{}\n{}",
                text::drop_bucket::question(&place_text, count),
                text::drop_bucket::detail(&place.at.bucket)
            ),
            button: text::drop_bucket::BUTTON.to_owned(),
            name: place.at.bucket.clone(),
        },
        cannot_undo: text::drop_bucket::UNDO.to_owned(),
        after,
    })))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.drop-bucket", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{context_of, from_json, mongo_connection, state_of};
    use crate::gridfs::testing::{
        assert_match, context, context_on, local, mongo_requests, on_fs, on_fs_of, outcome, plan_of, production,
        refusal_of, sent_requests, step_texts,
    };
    use crate::manage::testing::state_with_rules;
    use datardo_shared::state::tabs::Tab;
    use datardo_shared::target::Target;
    use serde_json::json;

    fn counted(count: Json) -> Answers {
        on_fs(json!({}), json!({ "count": count }))
    }

    /// A context on `shop` of a connection saved alone, as `contextOf(…, stateWith([connection]), …)` gives it.
    fn context_with(state: datardo_shared::state::AppState) -> Context {
        context_of(
            "gridfs.drop-bucket",
            state,
            Target::Database { connection: "c-local".into(), database: "shop".to_owned() },
        )
    }

    fn dropped_with(connection: &datardo_shared::connection::ConnectionView) -> Json {
        let context = context_with(state_of(std::slice::from_ref(connection)));
        plan_of(plan(&context, &counted(json!(2))))
    }

    mod gridfs_drop_bucket {
        use super::*;

        #[test]
        fn reads_the_number_of_files_then_asks_to_type_fs_before_dropping_both_collections() {
            assert_match(
                &outcome(plan(&context("gridfs.drop-bucket"), &on_fs(json!({}), json!({})))),
                &json!({ "kind": "read", "need": { "key": "count", "read": "gridfs.drop-bucket:count" } }),
            );
            let plan = plan_of(plan(&context("gridfs.drop-bucket"), &counted(json!(1234))));
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "destructive",
                    "text": "Delete the GridFS bucket Local › shop › fs and its 1,234 files?\nDrops fs.files and fs.chunks. This can't be undone.",
                    "button": "Delete",
                    "name": "fs",
                })
            );
            assert_eq!(
                step_texts(&plan),
                ["db.getCollection(\"fs.files\").drop()", "db.getCollection(\"fs.chunks\").drop()"]
            );
            assert!(
                plan["undo"]["cannot"]
                    .as_str()
                    .is_some_and(|cannot| cannot.starts_with("It cannot be undone from the undo history"))
            );
        }

        #[test]
        fn says_its_1_file() {
            let plan = plan_of(plan(&context("gridfs.drop-bucket"), &counted(json!(1))));
            assert!(plan["danger"]["text"].as_str().is_some_and(|text| text.contains("and its 1 file?")));
        }

        #[test]
        fn closes_the_tab_of_the_bucket_and_leaves_the_bucket_photos_alone() {
            let tab = |id: &str, bucket: &str| -> Tab {
                from_json(json!({
                    "id": id,
                    "shows": { "kind": "page", "connection": "c-local", "page": "gridfs", "title": bucket, "database": "shop", "of": [bucket] },
                    "lastActive": 0,
                    "loaded": true,
                }))
            };
            let mut state = state_of(&[local()]);
            state.tabs.tabs = vec![tab("t1", "fs"), tab("t2", "photos")];
            let plan = plan_of(plan(&context_on("gridfs.drop-bucket", &local(), Some(state)), &counted(json!(2))));
            let started: Vec<&Json> =
                plan["after"].as_array().into_iter().flatten().filter(|after| after["kind"] == "start").collect();
            assert_eq!(
                started,
                [
                    &json!({ "kind": "start", "feature": "tab.close", "target": { "kind": "app" }, "args": { "tab": "t1" } })
                ]
            );
            let collections: Vec<Json> =
                sent_requests(&plan).iter().map(|request| request["collection"].clone()).collect();
            assert_eq!(collections, [json!("fs.files"), json!("fs.chunks")]);
        }

        #[test]
        fn reads_the_count_with_estimated_document_count() {
            let requests = mongo_requests((COUNT_READ.request)(
                &context("gridfs.drop-bucket"),
                &json!({ "connection": "c-local", "database": "shop", "bucket": "fs" }),
            ));
            assert_match(&requests[0], &json!({ "collection": "fs.files", "method": "estimatedDocumentCount" }));
            let parsed = (COUNT_READ.parse)(&[Reply::Mongo(json!({ "$numberInt": "1234" }))], &Json::Null);
            assert_eq!(parsed, Ok(json!(1234)));
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let production = production();
            let outcome = plan(
                &context_on("gridfs.drop-bucket", &production, None),
                &on_fs_of(json!({}), &production, json!({})),
            );
            assert_eq!(
                refusal_of(outcome),
                json!({ "code": "gridfs.drop-bucket/read-only", "message": "The connection Production is read-only." })
            );
        }

        // test/unit/manage/forget-colors.test.ts
        #[test]
        fn ends_with_forget_the_color_of_the_gridfs_bucket_shop_fs_after_the_drops_of_its_two_collections() {
            let colored = mongo_connection(&json!({
                "color": "red",
                "databaseColors": { "shop": "teal", "crm": "pink" },
                "collectionColors": { "shop.orders": "#1e90ff", "shop.logs": "teal", "shop.fs.files": "pink", "crm.users": "gray" },
            }));
            assert_eq!(
                step_texts(&dropped_with(&colored)),
                [
                    "db.getCollection(\"fs.files\").drop()",
                    "db.getCollection(\"fs.chunks\").drop()",
                    "forget the color of the GridFS bucket shop.fs",
                ]
            );
        }

        // test/unit/manage/forget-exclusions.test.ts
        #[test]
        fn ends_with_forget_the_exclusion_from_searches_of_the_gridfs_bucket_shop_fs() {
            let colored = mongo_connection(&json!({
                "color": "red",
                "databaseColors": { "shop": "teal", "crm": "pink" },
                "collectionColors": { "shop.orders": "#1e90ff", "shop.logs": "teal" },
                "exclusions": ["crm", "crm.users", "shop.fs.files", "shop.logs"],
            }));
            assert_eq!(
                step_texts(&dropped_with(&colored)),
                [
                    "db.getCollection(\"fs.files\").drop()",
                    "db.getCollection(\"fs.chunks\").drop()",
                    "forget the exclusion from searches of the GridFS bucket shop.fs",
                ]
            );
        }

        // test/unit/manage/forget-formatting.test.ts: the plan; what the action `tree.forget-colors` then does is the
        // application's.
        #[test]
        fn ends_with_forget_the_formatting_rules_of_the_gridfs_bucket_shop_fs_and_forgets_those_of_shop_fs_files() {
            let dropped = plan_of(plan(&context_with(state_with_rules()), &counted(json!(2))));
            assert_eq!(
                step_texts(&dropped).last().map(String::as_str),
                Some("forget the formatting rules of the GridFS bucket shop.fs")
            );
        }
    }
}
