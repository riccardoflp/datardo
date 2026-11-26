//! Ported from `src/features/gridfs/download.ts`
//! Feature: gridfs.download
//!
//! Saves a file of a bucket to the disk: the files document is read first (`gridfs.list:file`), then where to save it
//! is asked in the system's save dialog titled *Download logo.png*, proposing the name after its last `/` or `\`, or
//! `download`; then one file step, `write C:\Users\ada\logo.png`, whose writer reads the chunks in order, `db.fs.chunks
//! .find({ files_id: … }).sort({ n: 1 })`, and writes them as they arrive. Closing the dialog reads no chunk and writes
//! nothing. Allowed on a read-only connection: it writes nothing to a deployment. Started with `{ connection, database,
//! bucket, id }`. Ported from Mongoster's `download`, `save` and `counter`.

use super::list::{FILE_READ_ID, file_read_args, read_file_of};
use super::size_text::size_text;
use super::text;
use super::types::{bucket_place, file_id_of};
use super::write::file::{CHOOSE_READ_ID, DownloadSaid, download_step, last_part};
use super::write::plan::{WritePlan, notify_success, write_plan};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, OperationFeature, Outcome, Step, need_read, refuse, run,
};
use datardo_shared::json::Json;
use serde_json::json;

/// The name the save dialog proposes: the file name after its last `/` or `\`, or `download` when that is empty.
#[must_use]
pub fn proposed_name(filename: &str) -> &str {
    let name = last_part(filename);
    if name.is_empty() { "download" } else { name }
}

/// Feature: gridfs.download — the file read, the save dialog, then `write <path>`.
///
/// # Errors
/// When the feature is started on no bucket, or without `id`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = bucket_place(context, answers)?;
    let id = file_id_of(context, answers)?;
    if !answers.contains_key("file") {
        return Ok(need_read("file", FILE_READ_ID, file_read_args(&place.at, &id)));
    }
    let Some(file) = read_file_of(answers.get("file")) else {
        return Ok(refuse("gridfs.download/gone", text::GONE));
    };
    let name = proposed_name(&file.filename);
    if !answers.contains_key("path") {
        return Ok(need_read(
            "path",
            CHOOSE_READ_ID,
            json!({ "mode": "save", "title": text::download::dialog(name), "name": name }),
        ));
    }
    let chosen = match answers.get("path") {
        Some(Json::String(path)) if !path.is_empty() => Some(path.as_str()),
        _ => None,
    };
    Ok(run(write_plan(WritePlan {
        title: text::download::plan(name),
        steps: chosen
            .map(|path| {
                Step::File(download_step(
                    &place.at,
                    &file.id,
                    path,
                    DownloadSaid {
                        title: text::download::progress(name),
                        length: file.length,
                        cancelled: Some(text::download::CANCELLED.to_owned()),
                    },
                ))
            })
            .into_iter()
            .collect(),
        danger: Danger::None,
        cannot_undo: text::download::UNDO.to_owned(),
        after: chosen
            .map(|path| notify_success(text::download::done(name, &size_text(file.length), path), Vec::new()))
            .into_iter()
            .collect(),
    })))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.download", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{
        assert_match, context, context_on, grid_file_json, local, logo_id, on_fs, on_fs_of, outcome, plan_of,
        production, refusal_of,
    };

    fn started(answers: Json) -> Answers {
        on_fs(json!({ "id": logo_id() }), answers)
    }

    mod gridfs_download {
        use super::*;

        #[test]
        fn asks_where_to_save_it_proposing_its_name_then_writes_it_there() {
            assert_eq!(
                outcome(plan(&context("gridfs.download"), &started(json!({ "file": grid_file_json(json!({})) })))),
                json!({
                    "kind": "read",
                    "need": {
                        "key": "path",
                        "read": "gridfs.download:file",
                        "args": { "mode": "save", "title": "Download logo.png", "name": "logo.png" },
                    },
                })
            );
            let answers = started(json!({ "file": grid_file_json(json!({})), "path": "C:\\Users\\ada\\logo.png" }));
            let plan = plan_of(plan(&context("gridfs.download"), &answers));
            assert_eq!(
                plan["steps"],
                json!([{
                    "kind": "file",
                    "action": "write",
                    "path": "C:\\Users\\ada\\logo.png",
                    "content": {
                        "writer": "gridfs.download",
                        "args": {
                            "connection": local().saved.id,
                            "database": "shop",
                            "bucket": "fs",
                            "id": logo_id(),
                            "title": "Downloading logo.png",
                            "length": 734_003,
                            "cancelled": "Download cancelled.",
                        },
                    },
                    "text": "write C:\\Users\\ada\\logo.png",
                }])
            );
            assert_match(
                &plan["after"][0],
                &json!({ "text": "Downloaded logo.png (717 KB) to C:\\Users\\ada\\logo.png." }),
            );
        }

        #[test]
        fn proposes_q1_pdf_for_reports_2026_q1_pdf_and_download_for_reports() {
            assert_eq!(proposed_name("reports/2026/q1.pdf"), "q1.pdf");
            assert_eq!(proposed_name("reports\\q1.pdf"), "q1.pdf");
            assert_eq!(proposed_name("reports/"), "download");
        }

        #[test]
        fn writes_nothing_when_the_save_dialog_is_closed() {
            let answers = started(json!({ "file": grid_file_json(json!({})), "path": null }));
            let plan = plan_of(plan(&context("gridfs.download"), &answers));
            assert_eq!(plan["steps"], json!([]));
            assert_eq!(plan["after"], json!([]));
        }

        #[test]
        fn works_on_a_read_only_connection_and_refuses_a_file_gone() {
            let production = production();
            let read_only = plan(
                &context_on("gridfs.download", &production, None),
                &on_fs_of(json!({ "id": logo_id() }), &production, json!({ "file": grid_file_json(json!({})) })),
            );
            assert_eq!(outcome(read_only)["kind"], json!("read"));
            assert_eq!(
                refusal_of(plan(&context("gridfs.download"), &started(json!({ "file": null }))))["code"],
                json!("gridfs.download/gone")
            );
        }
    }
}
