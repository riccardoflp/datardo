//! Ported from `src/features/gridfs/open.ts`
//! Feature: gridfs.open
//!
//! Opens a file with the application the system uses for its type, from a temporary copy: one file step, `write
//! <the folder of the copies>\<folder>\logo.png`, whose writer is that of `gridfs.download`, then one app step, `open
//! the copy with the system's application`. The folder of the copies is the main process's own, private to the user
//! (`datardo-gridfs-` and six random characters in the system's temporary folder, T20). Only the types of a list are
//! handed to the system (D42, T20): any other is refused before anything is read. Changes made to the copy are not
//! written back. Allowed on a read-only connection. Started with `{ connection, database, bucket, id, filename }`, the
//! name as the row shows it, which is checked again once the files document is read. Ported from Mongoster's `open`
//! and `save`.

use super::content_type::extension_of;
use super::list::{FILE_READ_ID, file_read_args, read_file_of};
use super::text;
use super::types::{BucketRef, bucket_place, file_id_of, start_args, text_of};
use super::write::file::{DownloadSaid, TEMPORARY_READ_ID, download_step};
use super::write::plan::{WritePlan, write_plan};
use datardo_shared::feature::{
    Answers, AppStep, Context, Danger, Decided, Failure, OperationFeature, Outcome, Platform, Step, need_read, refuse,
    run,
};
use datardo_shared::js::{base64_encode, json_text};
use datardo_shared::json::Json;
use serde_json::json;

/// The extensions of the files handed to the system (D42): documents, pictures, sound and archives.
pub const OPENED_EXTENSIONS: [&str; 22] = [
    "txt", "log", "md", "csv", "json", "xml", "yaml", "yml", "css", "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico",
    "pdf", "mp3", "mp4", "wav", "zip", "gz",
];

/// Whether a file of this name is handed to the system.
#[must_use]
pub fn is_opened(filename: &str) -> bool {
    extension_of(filename).is_some_and(|extension| OPENED_EXTENSIONS.contains(&extension.as_str()))
}

/// The name of the copy: each of `\ / : * ? " < > |` and each control character (codes 0 to 31) replaced by `_`, or
/// `file` when that leaves nothing or dots.
#[must_use]
pub fn copy_name(filename: &str) -> String {
    let name: String = filename
        .chars()
        .map(|character| if u32::from(character) < 32 || "\\/:*?\"<>|".contains(character) { '_' } else { character })
        .collect();
    if name.chars().all(|character| character == '.') { "file".to_owned() } else { name }
}

/// Base64url of bytes, without padding.
fn base64_url(bytes: &[u8]) -> String {
    base64_encode(bytes).replace('+', "-").replace('/', "_").trim_end_matches('=').to_owned()
}

/// 32 hexadecimal digits of a text, by FNV-1a with four seeds.
fn digits_of(value: &str) -> String {
    [0x811c_9dc5_u32, 0x0100_0193, 0x9e37_79b9, 0x85eb_ca6b]
        .iter()
        .map(|seed| {
            let hash = value.bytes().fold(*seed, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
            format!("{hash:08x}")
        })
        .collect()
}

/// The longest name of the folder of a copy.
pub const FOLDER_LENGTH: usize = 48;

/// The folder of a file's copy, the same each time the file is opened: the base64url of the connection's identifier,
/// the database, the bucket and the `_id`, when it has no more than 48 characters; else its first 16 followed by 32
/// hexadecimal digits of all of it, so that two files whose `_id` differ never share a folder.
#[must_use]
pub fn copy_folder(place: &BucketRef, id: &Json) -> String {
    let key = [place.connection.as_str(), &place.database, &place.bucket, &json_text(id)].join("\n");
    let whole = base64_url(key.as_bytes());
    if whole.len() <= FOLDER_LENGTH {
        whole
    } else {
        format!("{}{}", whole.get(..FOLDER_LENGTH - 32).unwrap_or_default(), digits_of(&key))
    }
}

/// The path of the copy in the folder of the copies, with the separator of the system: `folder` of the copy, then
/// `name`.
#[must_use]
pub fn copy_path(folder: &str, platform: Platform, copy_folder: &str, name: &str) -> String {
    let separator = if platform == Platform::Windows { "\\" } else { "/" };
    let base = folder.strip_suffix(separator).unwrap_or(folder);
    [base, copy_folder, name].join(separator)
}

/// Feature: gridfs.open — the type checked, the file read, the temporary folder, then the copy written and opened.
///
/// # Errors
/// When the feature is started on no bucket or without `id`, or the temporary folder read is not a path.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = bucket_place(context, answers)?;
    let id = file_id_of(context, answers)?;
    let args = start_args(answers);
    if let Some(shown_name) = text_of(&args, "filename")
        && !is_opened(shown_name)
    {
        return Ok(refuse("gridfs.open/type", text::open::TYPE));
    }
    if !answers.contains_key("file") {
        return Ok(need_read("file", FILE_READ_ID, file_read_args(&place.at, &id)));
    }
    let Some(file) = read_file_of(answers.get("file")) else {
        return Ok(refuse("gridfs.open/gone", text::GONE));
    };
    if !is_opened(&file.filename) {
        return Ok(refuse("gridfs.open/type", text::open::TYPE));
    }
    if !answers.contains_key("folder") {
        return Ok(need_read("folder", TEMPORARY_READ_ID, Json::Null));
    }
    let folder = match answers.get("folder") {
        Some(Json::String(folder)) if !folder.is_empty() => folder,
        _ => return Err(Failure::new("gridfs.open needs the temporary folder of the system.")),
    };
    let path = copy_path(folder, context.platform, &copy_folder(&place.at, &file.id), &copy_name(&file.filename));
    Ok(run(write_plan(WritePlan {
        title: text::open::plan(&file.filename),
        steps: vec![
            Step::File(download_step(
                &place.at,
                &file.id,
                &path,
                DownloadSaid { title: text::open::progress(&file.filename), length: file.length, cancelled: None },
            )),
            Step::App(AppStep {
                text: text::open::STEP.to_owned(),
                on_failure: None,
                group: None,
                action: "gridfs.open-copy".to_owned(),
                args: json!({ "path": path }),
            }),
        ],
        danger: Danger::None,
        cannot_undo: text::open::UNDO.to_owned(),
        after: Vec::new(),
    })))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.open", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{
        assert_match, context, context_on, fs, grid_file_json, local, logo_id, on_fs, on_fs_of, outcome, plan_of,
        production, refusal_of,
    };
    use datardo_shared::connection::ConnectionView;

    const TEMPORARY: &str = "C:\\Users\\ada\\AppData\\Local\\Temp\\datardo-gridfs-Ab12Cd";

    fn report() -> Json {
        grid_file_json(json!({ "filename": "report.pdf" }))
    }

    fn open_plan(file: &Json, connection: &ConnectionView) -> Json {
        let answers = on_fs_of(
            json!({ "id": file["id"], "filename": file["filename"] }),
            connection,
            json!({ "file": file, "folder": TEMPORARY }),
        );
        plan_of(plan(&context_on("gridfs.open", connection, None), &answers))
    }

    fn path_of(plan: &Json) -> String {
        let write = &plan["steps"][0];
        if write["kind"] == "file" { write["path"].as_str().unwrap_or_default().to_owned() } else { String::new() }
    }

    mod gridfs_open {
        use super::*;

        #[test]
        fn writes_a_copy_named_report_pdf_in_the_folder_of_the_copies_the_main_process_gives_and_opens_it() {
            let plan = open_plan(&report(), &local());
            assert_match(
                &plan["steps"][0],
                &json!({ "kind": "file", "action": "write", "content": { "writer": "gridfs.download" } }),
            );
            let path = path_of(&plan);
            let folder = path
                .strip_prefix(&format!("{TEMPORARY}\\"))
                .and_then(|rest| rest.strip_suffix("\\report.pdf"))
                .unwrap_or_default();
            assert!(
                (1..=48).contains(&folder.len())
                    && folder.chars().all(|character| character.is_ascii_alphanumeric() || "_-".contains(character)),
                "{path}"
            );
            assert_match(
                &plan["steps"][1],
                &json!({ "kind": "app", "action": "gridfs.open-copy", "text": "open the copy with the system's application" }),
            );
        }

        #[test]
        fn writes_the_same_file_to_the_same_path_and_two_files_with_one_name_to_different_folders() {
            let local = local();
            assert_eq!(path_of(&open_plan(&report(), &local)), path_of(&open_plan(&report(), &local)));
            let other =
                grid_file_json(json!({ "filename": "report.pdf", "_id": { "$oid": "65f1c0ffee0000000000a2c2" } }));
            assert_ne!(path_of(&open_plan(&other, &local)), path_of(&open_plan(&report(), &local)));
            assert_eq!(copy_folder(&fs().at, &logo_id()).len(), 48);
        }

        #[test]
        fn copies_reports_2026_q1_pdf_as_reports_2026_q1_pdf() {
            assert_eq!(copy_name("reports/2026/q1.pdf"), "reports_2026_q1.pdf");
            assert_eq!(copy_name("a\u{0007}b.pdf"), "a_b.pdf");
            assert_eq!(copy_name("tab\there\u{001f}.txt"), "tab_here_.txt");
            assert_eq!(copy_name(".."), "file");
            assert_eq!(copy_name(""), "file");
        }

        #[test]
        fn refuses_s_before_anything_is_read() {
            for filename in
                ["setup.exe", "run.bat", "page.html", "script.js", "picture.svg", "Makefile", "photo.PDF.lnk"]
            {
                let outcome =
                    plan(&context("gridfs.open"), &on_fs(json!({ "id": logo_id(), "filename": filename }), json!({})));
                assert_eq!(
                    refusal_of(outcome),
                    json!({
                        "code": "gridfs.open/type",
                        "message": "Datardo doesn't open files of this type: download it instead.",
                    }),
                    "{filename}"
                );
            }
        }

        #[test]
        fn opens_photo_png_and_works_on_a_read_only_connection() {
            assert!(is_opened("PHOTO.PNG"));
            let production = production();
            let read = plan(
                &context_on("gridfs.open", &production, None),
                &on_fs_of(json!({ "id": logo_id(), "filename": "PHOTO.PNG" }), &production, json!({})),
            );
            assert_eq!(outcome(read)["kind"], json!("read"));
            assert_eq!(open_plan(&report(), &production)["steps"].as_array().map(Vec::len), Some(2));
        }

        #[test]
        fn refuses_a_file_gone_and_a_file_renamed_meanwhile_to_a_type_it_does_not_open() {
            let started = |answers: Json| on_fs(json!({ "id": logo_id(), "filename": "report.pdf" }), answers);
            assert_eq!(
                refusal_of(plan(&context("gridfs.open"), &started(json!({ "file": null }))))["code"],
                json!("gridfs.open/gone")
            );
            let renamed = grid_file_json(json!({ "filename": "report.html" }));
            assert_eq!(
                refusal_of(plan(&context("gridfs.open"), &started(json!({ "file": renamed }))))["code"],
                json!("gridfs.open/type")
            );
        }
    }
}
