//! Ported from `src/features/gridfs/rename.ts`
//! Feature: gridfs.rename
//!
//! Renames a file: the files document is read first (`gridfs.list:file`), the new name is asked under **Rename
//! logo.png**, then one step, `db.fs.files.updateOne({ _id: ObjectId("65f1c0ffee0000000000a2c1") }, { $set: {
//! filename: "brand.png" } })`. The chunks, the metadata and the content type do not change; the name of another file
//! of the bucket is accepted, the two becoming revisions of one name. With the name unchanged nothing is sent and
//! nothing is said. Started with `{ connection, database, bucket, id }`. Ported from Mongoster's `receive` and
//! `rename`.

use super::list::{FILE_READ_ID, file_read_args, read_file_of};
use super::text;
use super::types::{BucketPart, bucket_place, bucket_request, bucket_step, file_id_of, refused_read_only};
use super::write::plan::{WritePlan, notify_success, refresh_after, write_plan};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, OperationFeature, Outcome, Step, ask, need_read, refuse, run,
};
use datardo_shared::js::{js_trim, utf16_last_index_of, utf16_length};
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, Selection, TextField, TextRule};
use serde_json::json;

/// The part of the name the field selects as it opens: the name up to its extension, `logo` of `logo.png`, in UTF-16
/// code units.
#[must_use]
pub fn selected_part(filename: &str) -> Selection {
    let end = match utf16_last_index_of(filename, '.', usize::MAX) {
        Some(dot) if dot > 0 => dot,
        _ => utf16_length(filename),
    };
    Selection { start: 0, end: u32::try_from(end).unwrap_or(u32::MAX) }
}

/// Feature: gridfs.rename — the file read, the new name, then the plan of `updateOne`.
///
/// # Errors
/// When the feature is started on no bucket, or without `id`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = bucket_place(context, answers)?;
    if let Some(refused) = refused_read_only(&place, "gridfs.rename/read-only", None) {
        return Ok(refused);
    }
    let id = file_id_of(context, answers)?;
    if !answers.contains_key("file") {
        return Ok(need_read("file", FILE_READ_ID, file_read_args(&place.at, &id)));
    }
    let Some(file) = read_file_of(answers.get("file")) else {
        return Ok(refuse("gridfs.rename/gone", text::GONE));
    };
    let Some(Json::String(typed)) = answers.get("name") else {
        return Ok(ask(Question {
            title: text::rename::title(&file.filename),
            text: None,
            button: text::rename::BUTTON.to_owned(),
            fields: vec![Field::Text(TextField {
                key: "name".to_owned(),
                label: text::rename::NAME.to_owned(),
                default: Some(file.filename.clone()),
                placeholder: None,
                secret: None,
                selection: Some(selected_part(&file.filename)),
                rules: Some(vec![TextRule::NotEmpty { message: text::rename::EMPTY.to_owned() }]),
            })],
            element: None,
            about: None,
            key: None,
        }));
    };
    let name = js_trim(typed);
    if name.is_empty() {
        return Ok(refuse("gridfs.rename/no-name", text::rename::EMPTY));
    }
    if name == file.filename {
        return Ok(run(write_plan(WritePlan {
            title: text::rename::plan(&file.filename, name),
            steps: Vec::new(),
            danger: Danger::None,
            cannot_undo: text::rename::UNDO.to_owned(),
            after: Vec::new(),
        })));
    }
    let update = bucket_request(
        &place.at,
        BucketPart::Files,
        "updateOne",
        vec![json!({ "_id": file.id }), json!({ "$set": { "filename": name } })],
        None,
    );
    Ok(run(write_plan(WritePlan {
        title: text::rename::plan(&file.filename, name),
        steps: vec![Step::Engine(bucket_step(&place.at, update))],
        danger: Danger::None,
        cannot_undo: text::rename::UNDO.to_owned(),
        after: vec![notify_success(text::rename::renamed(&file.filename, name), Vec::new()), refresh_after(&place.at)],
    })))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.rename", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{
        assert_match, context, context_on, grid_file_json, logo_id, on_fs, on_fs_of, outcome, plan_of, production,
        question_of, refusal_of, sent_requests,
    };
    use datardo_shared::json::to_json;

    fn started(answers: Json) -> Answers {
        on_fs(json!({ "id": logo_id() }), answers)
    }

    mod gridfs_rename {
        use super::*;

        #[test]
        fn reads_the_file_then_opens_the_field_with_its_name_logo_selected() {
            assert_match(
                &outcome(plan(&context("gridfs.rename"), &started(json!({})))),
                &json!({
                    "kind": "read",
                    "need": { "key": "file", "read": "gridfs.list:file", "args": { "bucket": "fs", "id": logo_id() } },
                }),
            );
            let question =
                question_of(plan(&context("gridfs.rename"), &started(json!({ "file": grid_file_json(json!({})) }))));
            assert_eq!(question["title"], json!("Rename logo.png"));
            assert_match(
                &question["fields"][0],
                &json!({ "key": "name", "default": "logo.png", "selection": { "start": 0, "end": 4 } }),
            );
            assert_eq!(to_json(&selected_part("logo.png")), json!({ "start": 0, "end": 4 }));
        }

        #[test]
        fn sends_the_updateone_of_the_new_name_by_the_id_with_its_type() {
            let answers = started(json!({ "file": grid_file_json(json!({})), "name": " brand.png " }));
            let plan = plan_of(plan(&context("gridfs.rename"), &answers));
            let update = &sent_requests(&plan)[0];
            assert_eq!((&update["collection"], &update["method"]), (&json!("fs.files"), &json!("updateOne")));
            assert_eq!(update["arguments"], json!([{ "_id": logo_id() }, { "$set": { "filename": "brand.png" } }]));
            assert_match(&plan["after"][0], &json!({ "text": "Renamed logo.png to brand.png." }));
            assert_eq!(plan["publishes"], json!(false));
            assert!(plan["undo"].get("cannot").is_some());
        }

        #[test]
        fn refuses_an_empty_name_and_sends_nothing_and_says_nothing_for_the_same_name() {
            let empty = started(json!({ "file": grid_file_json(json!({})), "name": "  " }));
            assert_eq!(refusal_of(plan(&context("gridfs.rename"), &empty))["code"], json!("gridfs.rename/no-name"));
            let same = started(json!({ "file": grid_file_json(json!({})), "name": "logo.png" }));
            let same = plan_of(plan(&context("gridfs.rename"), &same));
            assert_eq!(same["steps"], json!([]));
            assert_eq!(same["after"], json!([]));
        }

        #[test]
        fn refuses_a_file_deleted_meanwhile() {
            assert_eq!(
                refusal_of(plan(&context("gridfs.rename"), &started(json!({ "file": null })))),
                json!({ "code": "gridfs.rename/gone", "message": "The file no longer exists." })
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let production = production();
            let outcome = plan(
                &context_on("gridfs.rename", &production, None),
                &on_fs_of(json!({ "id": logo_id() }), &production, json!({})),
            );
            assert_eq!(
                refusal_of(outcome),
                json!({
                    "code": "gridfs.rename/read-only",
                    "message": "The connection Production is read-only: files can't be changed.",
                })
            );
        }
    }
}
