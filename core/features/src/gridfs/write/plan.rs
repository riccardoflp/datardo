//! Ported from `src/features/gridfs/write/plan.ts`
//! What the plans of the GridFS area are made of: steps on the two collections of a bucket, never recorded in the undo
//! history nor published for redis-oplog (their confirmations say why), the page and the tree read again after them,
//! and the tabs of a bucket closed once it is dropped.

use crate::gridfs::types::{BucketPart, BucketRef, bucket_request, bucket_step};
use datardo_shared::feature::{After, Context, Danger, EngineStep, Level, NotificationAction, Plan, Step, Undo};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::state::tabs::TabShows;
use datardo_shared::target::Target;
use serde_json::json;

/// What a write of this area says besides its steps.
#[derive(Clone, PartialEq, Debug)]
pub struct WritePlan {
    /// The title of the plan.
    pub title: String,
    /// Its steps.
    pub steps: Vec<Step>,
    /// What the runner asks first.
    pub danger: Danger,
    /// Why it cannot be undone, as its card says: the confirmation says so.
    pub cannot_undo: String,
    /// What follows.
    pub after: Vec<After>,
}

/// The plan of a write: not recorded, not published.
#[must_use]
pub fn write_plan(write: WritePlan) -> Plan {
    Plan {
        title: write.title,
        steps: write.steps,
        danger: write.danger,
        touches: None,
        undo: Undo::Cannot { cannot: write.cannot_undo },
        publishes: false,
        after: write.after,
    }
}

/// Reads the page of the bucket and the tree again.
#[must_use]
pub fn refresh_after(place: &BucketRef) -> After {
    After::Refresh { connection: Some(place.connection.clone()) }
}

/// The notification of a write that ran, with its buttons (none when the list is empty).
#[must_use]
pub fn notify_success(message: String, actions: Vec<NotificationAction>) -> After {
    After::Notify {
        level: Level::Success,
        text: message,
        actions: (!actions.is_empty()).then_some(actions),
        details: None,
        element: None,
    }
}

/// `db.fs.files.deleteOne({ _id: … })` and `db.fs.chunks.deleteMany({ files_id: … })`: a file and its chunks.
#[must_use]
pub fn delete_file_steps(place: &BucketRef, id: &Json) -> Vec<EngineStep> {
    vec![
        bucket_step(place, bucket_request(place, BucketPart::Files, "deleteOne", vec![json!({ "_id": id })], None)),
        delete_chunks_step(place, id),
    ]
}

/// `db.fs.chunks.deleteMany({ files_id: … })`: the chunks of a file.
#[must_use]
pub fn delete_chunks_step(place: &BucketRef, id: &Json) -> EngineStep {
    bucket_step(place, bucket_request(place, BucketPart::Chunks, "deleteMany", vec![json!({ "files_id": id })], None))
}

/// The open tabs of the bucket, to close once it is dropped (`tab.close`).
#[must_use]
pub fn close_bucket_tabs(context: &Context, place: &BucketRef) -> Vec<After> {
    context
        .state
        .tabs
        .tabs
        .iter()
        .filter(|tab| match &tab.shows {
            TabShows::Page { connection, page, database, of, .. } => {
                page == "gridfs"
                    && *connection == place.connection
                    && database.as_deref() == Some(place.database.as_str())
                    && of.as_ref().and_then(|of| of.first()).map(String::as_str) == Some(place.bucket.as_str())
            }
            _ => false,
        })
        .map(|tab| After::Start {
            feature: FeatureId::from("tab.close"),
            target: Target::App,
            args: Some(json!({ "tab": tab.id })),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::gridfs::testing::{context, outcome};
    use crate::gridfs::{create_bucket, delete, download, open, rename, upload};
    use datardo_shared::feature::{Answers, Context, Decided, Outcome};
    use datardo_shared::json::Json;

    /// The answers and the outcome of each case, as TypeScript gives them (`scripts/fixtures/gridfs.ts`).
    const PLANS: &str = include_str!("../../../tests/fixtures/gridfs/plans.json");

    mod gridfs_plans {
        use super::*;

        #[test]
        fn plans_each_case_as_typescript_does() {
            let cases: Json = match serde_json::from_str(PLANS) {
                Ok(cases) => cases,
                Err(error) => panic!("the fixture is not JSON: {error}"),
            };
            let Json::Object(cases) = cases else {
                panic!("the fixture is not an object");
            };
            assert_eq!(cases.len(), 8);
            for (name, case) in cases {
                let Json::Object(answers) = case["answers"].clone() else {
                    panic!("{name} has no answers");
                };
                let answers: Answers = answers;
                let (feature, plan): (&str, fn(&Context, &Answers) -> Decided<Outcome>) = match name.as_str() {
                    "upload-replace" | "upload-question" => ("gridfs.upload", upload::plan),
                    "create-bucket-question" => ("gridfs.create-bucket", create_bucket::plan),
                    "rename-question" | "rename" => ("gridfs.rename", rename::plan),
                    "delete" => ("gridfs.delete", delete::plan),
                    "download" => ("gridfs.download", download::plan),
                    "open-long-id" => ("gridfs.open", open::plan),
                    _ => panic!("no feature for {name}"),
                };
                let actual = outcome(plan(&context(feature), &answers));
                assert_eq!(actual, case["outcome"], "{name}\nactual: {actual:#}\nexpected: {:#}", case["outcome"]);
            }
        }
    }
}
