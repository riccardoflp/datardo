//! What the tests of the GridFS area start the features from (`test/unit/gridfs/context.ts`): the bucket `fs` of `shop`
//! on Local (or on the read-only Production), the replies of MongoDB 8.2 recorded by
//! `test/integration/gridfs/record-replies.test.ts`, and readers of what a feature returns.

use super::types::{BucketPlace, BucketRef, GridFile, JsonRecord, file_of};
use crate::connection::testing::{mongo_connection, state_of};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Context, Decided, Platform, ReadStart, StartedBy};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppState;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

pub(crate) use crate::connection::testing::assert_match;
pub(crate) use crate::document::testing::{outcome, plan_of, question_of, refusal_of, step_texts};

/// Local, a MongoDB connection that writes.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(&json!({}))
}

/// Production, a read-only MongoDB connection.
pub(crate) fn production() -> ConnectionView {
    mongo_connection(&json!({ "name": "Production", "readOnly": true }))
}

/// 2026-11-18 13:02:11 UTC, the time of the tests.
pub(crate) const NOW: f64 = 1_795_006_931_000.0;

/// A context of the feature on the database `shop` of the connection, at a fixed time.
pub(crate) fn context_on(feature: &str, connection: &ConnectionView, state: Option<AppState>) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: NOW,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Database { connection: connection.saved.id.clone(), database: "shop".to_owned() },
        state: Arc::new(state.unwrap_or_else(|| state_of(std::slice::from_ref(connection)))),
        zone: datardo_shared::zone::LocalZone::UTC,
    }
}

/// A context of the feature on `shop` of Local.
pub(crate) fn context(feature: &str) -> Context {
    context_on(feature, &local(), None)
}

/// The bucket `fs` of `shop` on Local, as the features see it.
pub(crate) fn fs() -> BucketPlace {
    BucketPlace {
        at: BucketRef { connection: local().saved.id, database: "shop".to_owned(), bucket: "fs".to_owned() },
        connection_name: "Local".to_owned(),
        read_only: false,
    }
}

/// The arguments of a feature started on the bucket `fs` of `shop` of a connection, with more arguments, and the
/// answers given so far.
pub(crate) fn on_fs_of(more: Json, connection: &ConnectionView, answers: Json) -> JsonRecord {
    let mut args = json!({ "connection": connection.saved.id, "database": "shop", "bucket": "fs" });
    if let (Json::Object(args), Json::Object(more)) = (&mut args, more) {
        args.extend(more);
    }
    let mut all = JsonRecord::new();
    all.insert("args".to_owned(), args);
    if let Json::Object(answers) = answers {
        all.extend(answers);
    }
    all
}

/// The arguments of a feature started on the bucket `fs` of `shop` of Local, and the answers given so far.
pub(crate) fn on_fs(more: Json, answers: Json) -> JsonRecord {
    on_fs_of(more, &local(), answers)
}

/// The `_id` of `logo.png`.
pub(crate) fn logo_id() -> Json {
    json!({ "$oid": "65f1c0ffee0000000000a2c1" })
}

/// A file the open dialog answered, at `C:\Users\ada\<name>` (`chosen` of `bucket.test.ts`).
pub(crate) fn chosen(name: &str, size: u64, hex: &str) -> Json {
    json!({ "path": format!("C:\\Users\\ada\\{name}"), "name": name, "size": size, "id": { "$oid": hex } })
}

/// `logo.png` of 734,003 bytes, as the open dialog answered it.
pub(crate) fn logo() -> Json {
    chosen("logo.png", 734_003, "65f1c0ffee0000000000b001")
}

/// A files document, as the driver writes one, with more fields.
pub(crate) fn files_document(more: Json) -> JsonRecord {
    let mut document = match json!({
        "_id": logo_id(),
        "length": { "$numberLong": "734003" },
        "chunkSize": { "$numberInt": "261120" },
        "uploadDate": { "$date": { "$numberLong": "1795006931000" } },
        "filename": "logo.png",
        "metadata": { "contentType": "image/png" },
    }) {
        Json::Object(document) => document,
        _ => JsonRecord::new(),
    };
    if let Json::Object(more) = more {
        document.extend(more);
    }
    document
}

/// A file, as `gridfs.list` returns it.
pub(crate) fn grid_file(more: Json) -> GridFile {
    file_of(&files_document(more))
}

/// A file, as `gridfs.list` returns it, as JSON.
pub(crate) fn grid_file_json(more: Json) -> Json {
    to_json(&grid_file(more))
}

/// The MongoDB requests of a read.
#[track_caller]
pub(crate) fn mongo_requests(read: Decided<ReadStart>) -> Vec<Json> {
    match read {
        Ok(ReadStart::Request(request)) => {
            let request = to_json(&request);
            request["requests"]
                .as_array()
                .map(|all| all.iter().map(|each| each["request"].clone()).collect())
                .unwrap_or_default()
        }
        Ok(ReadStart::Outcome(outcome)) => panic!("Expected a request, got {}", to_json(&outcome)),
        Err(failure) => panic!("failed: {failure}"),
    }
}

/// The MongoDB requests of a plan's steps, in order.
pub(crate) fn sent_requests(plan: &Json) -> Vec<Json> {
    plan["steps"]
        .as_array()
        .map(|steps| {
            steps
                .iter()
                .filter(|step| step["kind"] == "engine" && step["request"]["engine"] == "mongodb")
                .map(|step| step["request"].clone())
                .collect()
        })
        .unwrap_or_default()
}

/// A reply of MongoDB 8.2 recorded in `test/fixtures/replies`.
#[track_caller]
pub(crate) fn recorded(name: &str) -> Json {
    let text = match name {
        "chunks" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-gridfs-chunks.json"),
        "distinct-names" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-gridfs-distinct-names.json"),
        "empty-files-page" => {
            include_str!("../../../../test/fixtures/replies/mongodb-8.2-gridfs-empty-files-page.json")
        }
        "empty-totals" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-gridfs-empty-totals.json"),
        "files-page" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-gridfs-files-page.json"),
        "files-totals" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-gridfs-files-totals.json"),
        "findOne" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-gridfs-findOne.json"),
        "findOne-missing" => {
            include_str!("../../../../test/fixtures/replies/mongodb-8.2-gridfs-findOne-missing.json")
        }
        _ => panic!("no reply recorded as {name}"),
    };
    match serde_json::from_str(text) {
        Ok(reply) => reply,
        Err(error) => panic!("the reply {name} is not JSON: {error}"),
    }
}
