//! Ported from `src/features/gridfs/delete.ts`
//! Feature: gridfs.delete
//!
//! Deletes one file of a bucket after a confirmation: the files document is read first (`gridfs.list:file`), for the
//! name and the size the confirmation shows, then two steps, `db.fs.files.deleteOne({ _id: … })` and
//! `db.fs.chunks.deleteMany({ files_id: … })`. Of two revisions of one name, only the one started on is deleted: it
//! is named by its `_id`, with its type. Started with `{ connection, database, bucket, id }`. Ported from Mongoster's
//! `receive` and `delete`.

use super::list::{FILE_READ_ID, file_read_args, read_file_of};
use super::size_text::size_text;
use super::text;
use super::types::{bucket_place, file_id_of, refused_read_only, where_text};
use super::write::plan::{WritePlan, delete_file_steps, notify_success, refresh_after, write_plan};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, OperationFeature, Outcome, Step, need_read, refuse, run,
};

/// Feature: gridfs.delete — the file read, then the confirmed plan of its two deletes.
///
/// # Errors
/// When the feature is started on no bucket, or without `id`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = bucket_place(context, answers)?;
    if let Some(refused) = refused_read_only(&place, "gridfs.delete/read-only", None) {
        return Ok(refused);
    }
    let id = file_id_of(context, answers)?;
    if !answers.contains_key("file") {
        return Ok(need_read("file", FILE_READ_ID, file_read_args(&place.at, &id)));
    }
    let Some(file) = read_file_of(answers.get("file")) else {
        return Ok(refuse("gridfs.delete/gone", text::GONE));
    };
    Ok(run(write_plan(WritePlan {
        title: text::delete_file::plan(&file.filename),
        steps: delete_file_steps(&place.at, &file.id).into_iter().map(Step::Engine).collect(),
        danger: Danger::Confirm {
            text: format!(
                "{}\n{}",
                text::delete_file::question(&file.filename, &size_text(file.length), &where_text(&place)),
                text::delete_file::DETAIL
            ),
            button: text::delete_file::BUTTON.to_owned(),
        },
        cannot_undo: text::delete_file::UNDO.to_owned(),
        after: vec![notify_success(text::delete_file::deleted(&file.filename), Vec::new()), refresh_after(&place.at)],
    })))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.delete", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{
        assert_match, context, context_on, grid_file_json, logo_id, on_fs, on_fs_of, plan_of, production, refusal_of,
        sent_requests, step_texts,
    };
    use datardo_shared::json::Json;
    use serde_json::json;

    fn started(answers: Json) -> Answers {
        on_fs(json!({ "id": logo_id() }), answers)
    }

    mod gridfs_delete {
        use super::*;

        #[test]
        fn asks_delete_logo_png_717_kb_from_local_shop_fs_and_deletes_its_files_document_and_its_chunks() {
            let plan = plan_of(plan(&context("gridfs.delete"), &started(json!({ "file": grid_file_json(json!({})) }))));
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "confirm",
                    "text": "Delete logo.png (717 KB) from Local › shop › fs?\nIts chunks are deleted too. This can't be undone.",
                    "button": "Delete",
                })
            );
            assert_eq!(
                step_texts(&plan),
                [
                    "db.getCollection(\"fs.files\").deleteOne({ _id: ObjectId(\"65f1c0ffee0000000000a2c1\") })",
                    "db.getCollection(\"fs.chunks\").deleteMany({ files_id: ObjectId(\"65f1c0ffee0000000000a2c1\") })",
                ]
            );
            assert_match(&plan["after"][0], &json!({ "text": "Deleted logo.png." }));
            assert!(
                plan["undo"]["cannot"]
                    .as_str()
                    .is_some_and(|cannot| cannot.starts_with("It cannot be undone from the undo history"))
            );
            assert_eq!(plan["publishes"], json!(false));
        }

        #[test]
        fn deletes_only_the_revision_started_on_by_its_id() {
            let other = grid_file_json(json!({ "_id": { "$numberInt": "7" } }));
            let answers = on_fs(json!({ "id": other["id"] }), json!({ "file": other }));
            let plan = plan_of(plan(&context("gridfs.delete"), &answers));
            let filters: Vec<Json> =
                sent_requests(&plan).iter().map(|request| request["arguments"][0].clone()).collect();
            assert_eq!(
                filters,
                [json!({ "_id": { "$numberInt": "7" } }), json!({ "files_id": { "$numberInt": "7" } })]
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection_and_for_a_file_gone() {
            let production = production();
            let read_only = plan(
                &context_on("gridfs.delete", &production, None),
                &on_fs_of(json!({ "id": logo_id() }), &production, json!({})),
            );
            assert_eq!(refusal_of(read_only)["code"], json!("gridfs.delete/read-only"));
            assert_eq!(
                refusal_of(plan(&context("gridfs.delete"), &started(json!({ "file": null }))))["code"],
                json!("gridfs.delete/gone")
            );
        }
    }
}
