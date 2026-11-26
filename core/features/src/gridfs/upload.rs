//! Ported from `src/features/gridfs/upload.ts`
//! Feature: gridfs.upload
//!
//! Stores files from the disk in a bucket. The files are chosen in the system's dialog titled *Upload files to Local ›
//! shop › fs*; `gridfs.upload:existing` reads which of their names the bucket has, and whether it is empty; only when
//! some names exist is it asked what to do with them: **Add a new revision**, **Replace** or **Skip**. With
//! **Replace**, `gridfs.upload:replaced` reads the files to delete once the new ones are in place (D50).
//!
//! The plan has, before the first chunk of an empty bucket, the driver's two indexes; then for each file, in the order
//! chosen and as one group (D31): its chunks of 261,120 bytes, written from the disk by the app step
//! `gridfs.write-chunks`; its files document, `db.fs.files.insertOne({ _id, length, chunkSize, uploadDate, filename,
//! metadata: { contentType } })`; and with **Replace** the deletes of the files of that name. It is confirmed only
//! with **Replace**. Started with `{ connection, database, bucket, from }`, `from: "page"` from the page's toolbar,
//! whose notification then has no **Open**. Ported from Mongoster's `uploadFiles` and `counter`.

use super::size_text::size_text;
use super::text;
use super::types::{
    BucketPlace, JsonRecord, bucket_args, bucket_place, bucket_target, refused_read_only, start_args, where_text,
};
use super::write::file::{CHOOSE_READ_ID, ChosenFile, chosen_files};
use super::write::plan::{WritePlan, notify_success, refresh_after, write_plan};
use super::write::upload::{
    EXISTING_READ_ID, REPLACED_READ_ID, Replaced, UploadAt, check_step, existing_of, file_steps, index_steps,
    replaced_answered,
};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, NotificationAction, OperationFeature, Outcome, Step, ask, need_read, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use serde_json::json;

/// What to do with the names the bucket already has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExistingChoice {
    /// **Add a new revision**.
    Revision,
    /// **Replace**.
    Replace,
    /// **Skip**.
    Skip,
}

fn choice(value: &str, label: &str, description: &str) -> Choice {
    Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description: Some(description.to_owned()),
        color: None,
        element: None,
    }
}

/// The question of the names that exist, under `a.png, b.png, c.png and 2 more already in Local › shop › fs`.
#[must_use]
pub fn existing_question(names: &[String], where_: &str) -> Outcome {
    ask(Question {
        title: text::upload::existing_title(names, where_),
        text: None,
        button: text::upload::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "existing-choice".to_owned(),
            label: text::upload::EXISTING.to_owned(),
            choices: vec![
                choice("revision", text::upload::REVISION, text::upload::REVISION_NOTE),
                choice("replace", text::upload::REPLACE, text::upload::REPLACE_NOTE),
                choice("skip", text::upload::SKIP, text::upload::SKIP_NOTE),
            ],
            default: Some("revision".to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

fn choice_of(value: Option<&Json>) -> ExistingChoice {
    match value.and_then(Json::as_str) {
        Some("replace") => ExistingChoice::Replace,
        Some("skip") => ExistingChoice::Skip,
        _ => ExistingChoice::Revision,
    }
}

fn total_size(files: &[ChosenFile]) -> f64 {
    files.iter().fold(0.0, |sum, file| sum + file.size)
}

/// The text of the notification: *Uploaded 2 files (4.5 MB) to Local › shop › fs, skipped 1 that already existed.*
/// The writer of the chunks says it with `cancelled` when the upload is cancelled.
#[must_use]
pub fn uploaded_text(uploaded: &[ChosenFile], where_: &str, skipped: usize, cancelled: bool) -> String {
    #[allow(clippy::cast_precision_loss)]
    let (count, skipped) = (uploaded.len() as f64, skipped as f64);
    text::upload::uploaded(count, &size_text(total_size(uploaded)), where_, skipped, cancelled)
}

/// The status line while a file is sent: `logo.png (1 of 3) · 1.2 MB of 4.5 MB`, `index` counting from 0.
#[must_use]
pub fn progress_text(files: &[ChosenFile], index: usize, done_bytes: f64) -> String {
    let file = files.get(index);
    #[allow(clippy::cast_precision_loss)]
    let (index, count) = ((index + 1) as f64, files.len() as f64);
    text::upload::progress(&text::upload::ProgressAt {
        name: file.map_or("", |file| file.name.as_str()),
        index,
        count,
        done: &size_text(done_bytes),
        total: &size_text(total_size(files)),
    })
}

/// **Open**, which opens the page of the bucket, when the upload was not started from it.
fn open_action(place: &BucketPlace, args: &JsonRecord) -> Vec<NotificationAction> {
    if args.get("from").and_then(Json::as_str) == Some("page") {
        return Vec::new();
    }
    vec![NotificationAction {
        label: text::upload::OPEN.to_owned(),
        element: Some("gridfs.show@notification".to_owned()),
        feature: FeatureId::from("gridfs.show"),
        target: bucket_target(&place.at),
        args: Some(Json::Object(bucket_args(&place.at))),
    }]
}

/// What the reads and the question before the plan answered.
struct Gathered {
    files: Vec<ChosenFile>,
    existing: Vec<String>,
    empty: bool,
    choice: ExistingChoice,
    replaced: Vec<Replaced>,
}

/// The reads and the question before the plan, or what they answered.
enum Before {
    /// A read or the question first.
    Outcome(Outcome),
    /// What they answered.
    Gathered(Gathered),
}

fn with_names(place: &BucketPlace, names: &[String]) -> Json {
    let mut args = bucket_args(&place.at);
    args.insert("names".to_owned(), json!(names));
    Json::Object(args)
}

/// The reads and the question before the plan, or what they answered.
fn gathered(place: &BucketPlace, answers: &Answers, files: Vec<ChosenFile>) -> Before {
    let mut names: Vec<String> = Vec::new();
    for file in &files {
        if !names.contains(&file.name) {
            names.push(file.name.clone());
        }
    }
    if !answers.contains_key("existing") {
        return Before::Outcome(need_read("existing", EXISTING_READ_ID, with_names(place, &names)));
    }
    let read = existing_of(answers.get("existing"));
    let existing: Vec<String> = names.into_iter().filter(|name| read.names.contains(name)).collect();
    if !existing.is_empty() && !answers.contains_key("existing-choice") {
        return Before::Outcome(existing_question(&existing, &where_text(place)));
    }
    let choice = if existing.is_empty() { ExistingChoice::Revision } else { choice_of(answers.get("existing-choice")) };
    if choice == ExistingChoice::Replace && !answers.contains_key("replaced") {
        return Before::Outcome(need_read("replaced", REPLACED_READ_ID, with_names(place, &existing)));
    }
    let replaced =
        if choice == ExistingChoice::Replace { replaced_answered(answers.get("replaced")) } else { Vec::new() };
    Before::Gathered(Gathered { files, existing, empty: read.empty, choice, replaced })
}

/// Feature: gridfs.upload — the files, the names that exist and what to do with them, then the plan.
///
/// # Errors
/// When the feature is started on no bucket.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = bucket_place(context, answers)?;
    if let Some(refused) = refused_read_only(&place, "gridfs.upload/read-only", None) {
        return Ok(refused);
    }
    let where_ = where_text(&place);
    if !answers.contains_key("files") {
        return Ok(need_read(
            "files",
            CHOOSE_READ_ID,
            json!({ "mode": "open", "title": text::upload::dialog(&where_), "button": text::upload::BUTTON, "many": true }),
        ));
    }
    let files = chosen_files(answers.get("files")).unwrap_or_default();
    if files.is_empty() {
        return Ok(run(write_plan(WritePlan {
            title: text::upload::plan(&where_),
            steps: Vec::new(),
            danger: Danger::None,
            cannot_undo: text::upload::UNDO.to_owned(),
            after: Vec::new(),
        })));
    }
    Ok(match gathered(&place, answers, files) {
        Before::Outcome(outcome) => outcome,
        Before::Gathered(before) => upload_plan(context, &place, &before, &start_args(answers)),
    })
}

fn upload_plan(context: &Context, place: &BucketPlace, before: &Gathered, args: &JsonRecord) -> Outcome {
    let where_ = where_text(place);
    let exists = |file: &ChosenFile| before.existing.contains(&file.name);
    let sent: Vec<ChosenFile> = if before.choice == ExistingChoice::Skip {
        before.files.iter().filter(|file| !exists(file)).cloned().collect()
    } else {
        before.files.clone()
    };
    let replacing = |file: &ChosenFile| before.choice == ExistingChoice::Replace && exists(file);
    let replacing_count = sent.iter().filter(|file| replacing(file)).count();
    let skipped = before.files.len() - sent.len();
    let mut steps: Vec<Step> = Vec::new();
    if !sent.is_empty() {
        steps.push(check_step(&sent));
        if before.empty {
            steps.extend(index_steps(&place.at).into_iter().map(Step::Engine));
        }
    }
    for (index, file) in sent.iter().enumerate() {
        let replaced: Vec<Replaced> =
            before.replaced.iter().filter(|old| replacing(file) && old.filename == file.name).cloned().collect();
        let at = UploadAt { where_: &where_, files: &sent, index, skipped };
        steps.extend(file_steps(&place.at, at, &replaced, context.now));
    }
    #[allow(clippy::cast_precision_loss)]
    let danger = if replacing_count == 0 {
        Danger::None
    } else {
        Danger::Confirm {
            text: format!(
                "{}\n{}",
                text::upload::replace_question(replacing_count as f64, &where_),
                text::upload::REPLACE_DETAIL
            ),
            button: text::upload::REPLACE.to_owned(),
        }
    };
    let done = notify_success(uploaded_text(&sent, &where_, skipped, false), open_action(place, args));
    run(write_plan(WritePlan {
        title: text::upload::plan(&where_),
        steps,
        danger,
        cannot_undo: text::upload::UNDO.to_owned(),
        after: vec![done, refresh_after(&place.at)],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.upload", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{
        NOW, assert_match, chosen, context, context_on, logo, mongo_requests, on_fs, on_fs_of, outcome, plan_of,
        production, question_of, recorded, refusal_of, sent_requests, step_texts,
    };
    use crate::gridfs::write::upload::{EXISTING_READ, chunk_count, chunk_length};
    use datardo_shared::feature::Reply;
    use datardo_shared::js::js_number_text;
    use std::collections::HashSet;

    fn upload_with(answers: Json, args: Json) -> Decided<Outcome> {
        plan(&context("gridfs.upload"), &on_fs(args, answers))
    }

    fn methods(plan: &Json) -> Vec<String> {
        sent_requests(plan).iter().map(|request| request["method"].as_str().unwrap_or_default().to_owned()).collect()
    }

    mod gridfs_upload {
        use super::*;

        #[test]
        fn asks_for_the_files_in_the_system_dialog_titled_upload_files_to_local_shop_fs() {
            assert_eq!(
                outcome(upload_with(json!({}), json!({}))),
                json!({
                    "kind": "read",
                    "need": {
                        "key": "files",
                        "read": "gridfs.download:file",
                        "args": { "mode": "open", "title": "Upload files to Local › shop › fs", "button": "Upload", "many": true },
                    },
                })
            );
        }

        #[test]
        fn reads_the_names_that_exist_among_those_chosen_and_whether_the_bucket_is_empty() {
            let outcome = outcome(upload_with(json!({ "files": [logo(), logo()] }), json!({})));
            assert_match(
                &outcome,
                &json!({ "kind": "read", "need": { "key": "existing", "read": "gridfs.upload:existing" } }),
            );
            let args = outcome["need"]["args"].clone();
            let requests = mongo_requests((EXISTING_READ.request)(&context("gridfs.upload"), &args));
            assert_match(
                &requests[0],
                &json!({ "method": "distinct", "arguments": ["filename", { "filename": { "$in": ["logo.png"] } }] }),
            );
            assert_match(
                &requests[1],
                &json!({ "method": "findOne", "arguments": [{}, { "projection": { "_id": { "$numberInt": "1" } } }] }),
            );
            let parsed = (EXISTING_READ.parse)(&[Reply::Mongo(json!(["logo.png"])), Reply::Mongo(Json::Null)], &args);
            assert_eq!(crate::gridfs::testing::outcome(parsed), json!({ "names": ["logo.png"], "empty": true }));
            let parsed = (EXISTING_READ.parse)(
                &[Reply::Mongo(recorded("distinct-names")), Reply::Mongo(recorded("findOne"))],
                &args,
            );
            assert_eq!(crate::gridfs::testing::outcome(parsed), json!({ "names": ["notes.txt"], "empty": false }));
        }

        #[test]
        fn creates_the_two_indexes_of_an_empty_bucket_writes_3_chunks_and_one_files_document_for_logo_png() {
            let plan = plan_of(upload_with(
                json!({ "files": [logo()], "existing": { "names": [], "empty": true } }),
                json!({}),
            ));
            assert_eq!(plan["danger"], json!({ "kind": "none" }));
            let texts = step_texts(&plan);
            assert_eq!(
                texts[..4],
                [
                    "check the files on the disk: logo.png",
                    "db.getCollection(\"fs.files\").createIndex({ filename: 1, uploadDate: 1 })",
                    "db.getCollection(\"fs.chunks\").createIndex({ files_id: 1, n: 1 }, { unique: true })",
                    "db.getCollection(\"fs.chunks\").insertOne({ files_id: ObjectId(\"65f1c0ffee0000000000b001\"), n: 0, data: BinData(0, \"…\") }) ×3",
                ]
            );
            assert_eq!(texts.len(), 5);
            assert!(
                texts[4].starts_with(
                    "db.getCollection(\"fs.files\").insertOne({ _id: ObjectId(\"65f1c0ffee0000000000b001\")"
                )
            );
            assert_eq!(
                sent_requests(&plan)[2]["arguments"][0],
                json!({
                    "_id": { "$oid": "65f1c0ffee0000000000b001" },
                    "length": { "$numberLong": "734003" },
                    "chunkSize": { "$numberInt": "261120" },
                    "uploadDate": { "$date": { "$numberLong": js_number_text(NOW) } },
                    "filename": "logo.png",
                    "metadata": { "contentType": "image/png" },
                })
            );
            assert_match(
                &plan["steps"][0],
                &json!({
                    "kind": "app",
                    "action": "gridfs.check-files",
                    "args": { "files": [{ "path": "C:\\Users\\ada\\logo.png", "size": 734_003 }] },
                }),
            );
            assert_match(
                &plan["steps"][3],
                &json!({
                    "kind": "app",
                    "action": "gridfs.write-chunks",
                    "args": {
                        "path": "C:\\Users\\ada\\logo.png",
                        "size": 734_003,
                        "chunkSize": 261_120,
                        "where": "Local › shop › fs",
                        "files": [{ "name": "logo.png", "size": 734_003 }],
                        "index": 0,
                        "skipped": 0,
                    },
                }),
            );
            assert_eq!((chunk_count(734_003.0), chunk_length(734_003.0, 2.0)), (3.0, 211_763.0));
            assert_eq!(plan["publishes"], json!(false));
        }

        #[test]
        fn uploads_makefile_with_metadata_and_a_file_of_0_bytes_with_no_chunk() {
            let files = json!([
                chosen("Makefile", 10, "65f1c0ffee0000000000b002"),
                chosen("empty", 0, "65f1c0ffee0000000000b003")
            ]);
            let plan =
                plan_of(upload_with(json!({ "files": files, "existing": { "names": [], "empty": false } }), json!({})));
            let kinds: Vec<&Json> = plan["steps"]
                .as_array()
                .map(|steps| steps.iter().map(|step| &step["kind"]).collect())
                .unwrap_or_default();
            assert_eq!(kinds, [&json!("app"), &json!("app"), &json!("engine"), &json!("engine")]);
            let sent = sent_requests(&plan);
            assert_eq!(sent[0]["arguments"][0]["metadata"], json!({}));
            assert_eq!(sent[1]["arguments"][0]["length"], json!({ "$numberLong": "0" }));
        }

        #[test]
        fn asks_nothing_and_confirms_nothing_when_no_name_is_in_the_bucket() {
            let plan = plan_of(upload_with(
                json!({ "files": [logo()], "existing": { "names": [], "empty": false } }),
                json!({}),
            ));
            assert_eq!(plan["danger"]["kind"], json!("none"));
        }

        #[test]
        fn titles_the_question_with_the_first_3_names_that_exist_and_the_number_of_the_others() {
            let names = ["a.png", "b.png", "c.png", "d.png", "e.png"];
            let files: Vec<Json> = names
                .iter()
                .enumerate()
                .map(|(index, name)| chosen(name, 10, &format!("65f1c0ffee0000000000b00{index}")))
                .collect();
            let question = question_of(upload_with(
                json!({ "files": files, "existing": { "names": names, "empty": false } }),
                json!({}),
            ));
            assert_eq!(question["title"], json!("a.png, b.png, c.png and 2 more already in Local › shop › fs"));
            assert_match(&question["fields"][0], &json!({ "kind": "pick-one", "default": "revision" }));
        }

        #[test]
        fn adds_a_new_revision_beside_the_old_file() {
            let answers = json!({
                "files": [logo()],
                "existing": { "names": ["logo.png"], "empty": false },
                "existing-choice": "revision",
            });
            assert_eq!(methods(&plan_of(upload_with(answers, json!({})))), ["insertOne"]);
        }

        #[test]
        fn skips_the_names_that_exist_and_says_so() {
            let files = json!([
                logo(),
                chosen("b.png", 3_670_016, "65f1c0ffee0000000000b004"),
                chosen("c.png", 1_000, "65f1c0ffee0000000000b005"),
            ]);
            let answers = json!({ "files": files, "existing": { "names": ["c.png"], "empty": false }, "existing-choice": "skip" });
            let plan = plan_of(upload_with(answers, json!({})));
            let names: Vec<Json> =
                sent_requests(&plan).iter().map(|request| request["arguments"][0]["filename"].clone()).collect();
            assert_eq!(names, [json!("logo.png"), json!("b.png")]);
            assert_match(
                &plan["after"][0],
                &json!({ "text": "Uploaded 2 files (4.2 MB) to Local › shop › fs, skipped 1 that already existed." }),
            );
        }

        #[test]
        fn with_replace_reads_the_old_revisions_confirms_and_deletes_them_after_the_new_file_in_its_group() {
            let answers = json!({
                "files": [logo()],
                "existing": { "names": ["logo.png"], "empty": false },
                "existing-choice": "replace",
            });
            assert_match(
                &outcome(upload_with(answers.clone(), json!({}))),
                &json!({ "kind": "read", "need": { "key": "replaced", "read": "gridfs.upload:replaced", "args": { "names": ["logo.png"] } } }),
            );
            let mut with_replaced = answers;
            with_replaced["replaced"] = json!([
                { "id": { "$oid": "65f1c0ffee0000000000a2c1" }, "filename": "logo.png" },
                { "id": { "$oid": "65f1c0ffee0000000000a2c2" }, "filename": "logo.png" },
            ]);
            let plan = plan_of(upload_with(with_replaced, json!({})));
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "confirm",
                    "text": "Replace 1 file in Local › shop › fs?\nThe files with these names are deleted, with all their revisions, once the new ones are uploaded. This can't be undone.",
                    "button": "Replace",
                })
            );
            let steps = plan["steps"].as_array().cloned().unwrap_or_default();
            let kinds: Vec<String> = steps
                .iter()
                .map(|step| {
                    if step["kind"] == "app" {
                        "app".to_owned()
                    } else {
                        step["request"]["method"].as_str().unwrap_or_default().to_owned()
                    }
                })
                .collect();
            assert_eq!(kinds, ["app", "app", "insertOne", "deleteOne", "deleteMany", "deleteOne", "deleteMany"]);
            let groups: HashSet<String> = steps.iter().skip(1).map(|step| step["group"].to_string()).collect();
            assert_eq!(groups.len(), 1);
            let deletes: Vec<Json> =
                sent_requests(&plan).into_iter().filter(|request| request["method"] == "deleteOne").collect();
            assert_match(
                &deletes,
                &json!([
                    { "arguments": [{ "_id": { "$oid": "65f1c0ffee0000000000a2c1" } }] },
                    { "arguments": [{ "_id": { "$oid": "65f1c0ffee0000000000a2c2" } }] },
                ]),
            );
        }

        #[test]
        fn has_open_in_the_notification_when_started_from_the_tree_and_not_from_the_page() {
            let answers = json!({ "files": [logo()], "existing": { "names": [], "empty": false } });
            let from_tree = plan_of(upload_with(answers.clone(), json!({})));
            assert_match(
                &from_tree["after"][0]["actions"],
                &json!([{ "label": "Open", "element": "gridfs.show@notification", "feature": "gridfs.show" }]),
            );
            let from_page = plan_of(upload_with(answers, json!({ "from": "page" })));
            assert!(from_page["after"][0].get("actions").is_none());
        }

        #[test]
        fn says_what_was_uploaded_when_cancelled_and_the_progress_of_a_file() {
            let file = |path: &str, name: &str, size: f64| ChosenFile {
                path: path.to_owned(),
                name: name.to_owned(),
                size,
                id: Json::Null,
            };
            let files = [file("a", "logo.png", 734_003.0), file("b", "b.png", 3_984_589.0), file("c", "c.png", 0.0)];
            assert_eq!(
                uploaded_text(&files[..1], "Local › shop › fs", 0, true),
                "Uploaded 1 file (717 KB) to Local › shop › fs, cancelled."
            );
            assert_eq!(progress_text(&files, 0, 1_258_291.0), "logo.png (1 of 3) · 1.2 MB of 4.5 MB");
        }

        #[test]
        fn sends_nothing_when_the_file_dialog_is_closed() {
            assert_eq!(plan_of(upload_with(json!({ "files": null }), json!({})))["steps"], json!([]));
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let production = production();
            let outcome =
                plan(&context_on("gridfs.upload", &production, None), &on_fs_of(json!({}), &production, json!({})));
            assert_eq!(
                refusal_of(outcome),
                json!({
                    "code": "gridfs.upload/read-only",
                    "message": "The connection Production is read-only: files can't be changed.",
                })
            );
        }
    }
}
