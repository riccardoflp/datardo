//! Ported from `src/features/connection/remove-folder.ts`
//! Feature: connection.remove-folder — takes a folder away and leaves its connections with no folder. No connection
//! is removed, so nothing is confirmed.

use super::rename_folder::folder_of;
use super::text::organize_text;
use super::types::{app_step, folders_in_use, nothing_to_do, plan_that_cannot_undo};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Step};
use serde_json::json;

/// Feature: connection.remove-folder — `remove the folder <folder>`.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let folders = folders_in_use(&context.state);
    let Some(folder) = folder_of(answers).filter(|folder| folders.iter().any(|each| each == folder)) else {
        return Ok(nothing_to_do("Remove folder", organize_text::CANNOT_UNDO_REMOVE_FOLDER));
    };
    let step = app_step(
        "connection.rename-folder",
        json!({ "folder": folder, "name": null }),
        organize_text::remove_folder(folder),
    );
    Ok(plan_that_cannot_undo(
        organize_text::remove_folder_title(folder),
        vec![Step::App(step)],
        NO_DANGER,
        organize_text::CANNOT_UNDO_REMOVE_FOLDER,
    ))
}

/// Feature: connection.remove-folder.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.remove-folder", plan };

#[cfg(test)]
mod connection_remove_folder {
    use super::*;
    use crate::connection::testing::{answers, app_context, assert_json, decided, mongo_connection, plan_of, state_of};
    use serde_json::json;

    #[test]
    fn takes_the_connections_out_of_the_folder_keeping_them() {
        let state = state_of(&[mongo_connection(&json!({ "folder": "Work" }))]);
        let plan = plan_of(&decided(plan(
            &app_context("connection.remove-folder", state),
            &answers(json!({ "args": { "folder": "Work" } })),
        )));
        assert_json(
            &plan["steps"],
            &json!([{
                "kind": "app",
                "action": "connection.rename-folder",
                "args": { "folder": "Work", "name": null },
                "text": "remove the folder Work",
            }]),
        );
        assert_eq!(plan["danger"]["kind"], "none");
    }
}
