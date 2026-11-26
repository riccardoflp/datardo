//! Ported from `src/features/gridfs/edit-metadata.ts`
//! Feature: gridfs.edit-metadata
//!
//! Opens the files document of a file in a document tab (`document.open`), where its metadata, or anything else of it,
//! is edited and saved as any document: one app step, `open the tab ObjectId("65f1c0ffee0000000000a2c1")`, the
//! document of `shop.fs.files` found by its `_id` with its type. It writes nothing itself, so it is allowed on a
//! read-only connection, where the button is **Show document** and the document tab does not save. Started with `{
//! connection, database, bucket, id }`. Ported from Mongoster's `receive` and `editMetadata`.

use super::types::{bucket_place, file_id_of, files_collection, one_line};
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome};
use datardo_shared::js::json_text;
use datardo_shared::state::tabs::TabShows;

/// Feature: gridfs.edit-metadata — the document tab of the files document.
///
/// # Errors
/// When the feature is started on no bucket, or without `id`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = bucket_place(context, answers)?;
    let id = file_id_of(context, answers)?;
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: TabShows::Document {
                connection: place.at.connection,
                database: place.at.database,
                collection: files_collection(&place.at.bucket),
                id: one_line(&id),
                id_json: Some(json_text(&id)),
                new_document: None,
                view: None,
            },
            background: false,
            section: None,
            memory: None,
            draft: None,
        },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.edit-metadata", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{assert_match, context, context_on, logo_id, on_fs, on_fs_of, plan_of, production};
    use serde_json::json;

    mod gridfs_edit_metadata {
        use super::*;

        #[test]
        fn opens_the_document_tab_of_its_document_in_shop_fs_files_found_by_its_id_with_its_type() {
            let plan = plan_of(plan(&context("gridfs.edit-metadata"), &on_fs(json!({ "id": logo_id() }), json!({}))));
            assert_match(
                &plan["steps"][0],
                &json!({
                    "kind": "app",
                    "action": "tab.open",
                    "args": {
                        "shows": {
                            "kind": "document",
                            "connection": "c-local",
                            "database": "shop",
                            "collection": "fs.files",
                            "id": "ObjectId(\"65f1c0ffee0000000000a2c1\")",
                            "idJson": json_text(&logo_id()),
                        },
                    },
                }),
            );
        }

        #[test]
        fn opens_it_on_a_read_only_connection_too() {
            let production = production();
            let outcome = plan(
                &context_on("gridfs.edit-metadata", &production, None),
                &on_fs_of(json!({ "id": logo_id() }), &production, json!({})),
            );
            assert_eq!(plan_of(outcome)["steps"].as_array().map(Vec::len), Some(1));
        }
    }
}
