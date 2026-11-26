//! Ported from `src/features/gridfs/create-bucket.ts`
//! Feature: gridfs.create-bucket
//!
//! A bucket exists once it has a file: this asks for its name under *Upload files to GridFS in Local › shop*, starting
//! as `fs`, then is `gridfs.upload` for that bucket. Nothing is created before the first file is sent: with a new name,
//! the first chunk creates the two collections, after the indexes of an empty bucket. With the name of a bucket that
//! exists, the files are added to it and its existing names are asked about. Started with `{ connection, database }`.
//! Ported from Mongoster's upload command started on a database, and `uploadFiles`.

use super::text;
use super::types::{database_place, refused_read_only, start_args};
use super::upload::plan as upload_plan;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, ask, refuse};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};

/// A name of a bucket: no space, no `$` and no zero byte, the spaces around it left out (JavaScript syntax, flag `u`).
pub const BUCKET_NAME_PATTERN: &str = r"^\s*[^\s$\u0000]+\s*$";

/// Whether a name typed is accepted for a bucket.
#[must_use]
pub fn is_bucket_name(typed: &str) -> bool {
    regress::Regex::with_flags(BUCKET_NAME_PATTERN, "u").is_ok_and(|pattern| pattern.find(typed).is_some())
}

/// Feature: gridfs.create-bucket — the name of the bucket, then everything `gridfs.upload` asks and plans.
///
/// # Errors
/// When the feature is started on no database, or what `gridfs.upload` fails with.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = database_place(context, answers)?;
    if let Some(refused) = refused_read_only(
        &place,
        "gridfs.create-bucket/read-only",
        Some(text::read_only_bucket(&place.connection_name)),
    ) {
        return Ok(refused);
    }
    let Some(Json::String(typed)) = answers.get("bucket") else {
        return Ok(ask(Question {
            title: text::create_bucket::title(&format!("{} › {}", place.connection_name, place.at.database)),
            text: Some(text::create_bucket::note("<bucket>")),
            button: text::create_bucket::BUTTON.to_owned(),
            fields: vec![Field::Text(TextField {
                key: "bucket".to_owned(),
                label: text::create_bucket::NAME.to_owned(),
                default: Some("fs".to_owned()),
                placeholder: None,
                secret: None,
                selection: None,
                rules: Some(vec![TextRule::Pattern {
                    pattern: BUCKET_NAME_PATTERN.to_owned(),
                    message: text::create_bucket::BAD_NAME.to_owned(),
                }]),
            })],
            element: None,
            about: None,
            key: None,
        }));
    };
    if !is_bucket_name(typed) {
        return Ok(refuse("gridfs.create-bucket/bucket-name", text::create_bucket::BAD_NAME));
    }
    let mut args = start_args(answers).into_owned();
    args.insert("database".to_owned(), Json::from(place.at.database.as_str()));
    args.insert("bucket".to_owned(), Json::from(js_trim(typed)));
    let mut upload_answers = answers.clone();
    upload_answers.insert("args".to_owned(), Json::Object(args));
    upload_plan(context, &upload_answers)
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.create-bucket", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{
        assert_match, context, context_on, local, logo, outcome, plan_of, production, question_of, refusal_of,
        sent_requests,
    };
    use serde_json::json;

    fn on_shop(answers: Json) -> Answers {
        let mut all = Answers::new();
        all.insert("args".to_owned(), json!({ "connection": local().saved.id, "database": "shop" }));
        if let Json::Object(answers) = answers {
            all.extend(answers);
        }
        all
    }

    mod gridfs_create_bucket {
        use super::*;

        #[test]
        fn asks_the_name_of_the_bucket_starting_with_fs() {
            let question = question_of(plan(&context("gridfs.create-bucket"), &on_shop(json!({}))));
            assert_eq!(question["title"], json!("Upload files to GridFS in Local › shop"));
            assert_match(&question["fields"][0], &json!({ "key": "bucket", "default": "fs" }));
        }

        #[test]
        fn refuses_my_files_a_b_and_an_empty_name_and_takes_photos_as_photos() {
            for name in ["my files", "a$b", "", "a\u{0000}b"] {
                assert_eq!(
                    refusal_of(plan(&context("gridfs.create-bucket"), &on_shop(json!({ "bucket": name })))),
                    json!({ "code": "gridfs.create-bucket/bucket-name", "message": "Enter a name without spaces or $" }),
                    "{name:?}"
                );
            }
            assert_match(
                &outcome(plan(&context("gridfs.create-bucket"), &on_shop(json!({ "bucket": " photos " })))),
                &json!({ "kind": "read", "need": { "key": "files", "args": { "title": "Upload files to Local › shop › photos" } } }),
            );
        }

        #[test]
        fn uploads_to_the_bucket_named_creating_its_collections_with_the_first_chunk() {
            let answers =
                on_shop(json!({ "bucket": "photos", "files": [logo()], "existing": { "names": [], "empty": true } }));
            let plan = plan_of(plan(&context("gridfs.create-bucket"), &answers));
            let collections: Vec<Json> =
                sent_requests(&plan).iter().map(|request| request["collection"].clone()).collect();
            assert_eq!(collections, [json!("photos.files"), json!("photos.chunks"), json!("photos.files")]);
            assert!(
                plan["after"]
                    .as_array()
                    .is_some_and(|after| after.contains(&json!({ "kind": "refresh", "connection": local().saved.id })))
            );
        }

        #[test]
        fn creates_nothing_when_the_file_dialog_is_closed() {
            let answers = on_shop(json!({ "bucket": "photos", "files": null }));
            assert_eq!(plan_of(plan(&context("gridfs.create-bucket"), &answers))["steps"], json!([]));
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            let production = production();
            let mut answers = Answers::new();
            answers.insert("args".to_owned(), json!({ "connection": production.saved.id, "database": "shop" }));
            assert_eq!(
                refusal_of(plan(&context_on("gridfs.create-bucket", &production, None), &answers)),
                json!({ "code": "gridfs.create-bucket/read-only", "message": "The connection Production is read-only." })
            );
        }
    }
}
