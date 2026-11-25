//! Ported from `src/features/window/open-data-folder.ts`
//! Feature: window.open-data-folder — shows, in the system's file manager, the folder where Datardo keeps its
//! settings, connections, undo history and tasks: the one in use, which `DATARDO_DATA` may name.

use super::text::folder_not_opened;
use super::types::{app_step, window_plan};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The code of the error the application raises when no file manager opens the folder.
pub const FOLDER_NOT_OPENED_CODE: &str = "window.open-data-folder/failed";

/// An error with its code.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CodedError {
    /// The code.
    pub code: String,
    /// The message.
    pub message: String,
}

/// The error the application raises when the folder cannot be opened, with the path in its message.
#[must_use]
pub fn folder_not_opened_error(path: &str) -> CodedError {
    CodedError { code: FOLDER_NOT_OPENED_CODE.to_owned(), message: folder_not_opened(path) }
}

/// Feature: window.open-data-folder — one app step, `open <the data folder> in the file manager`. Nothing in the
/// folder is created, changed or deleted.
///
/// # Errors
/// None: it always plans.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let folder = &context.state.app.data_folder;
    Ok(run(window_plan(
        "Open data folder",
        vec![app_step(
            &format!("open {folder} in the file manager"),
            "window.open-folder",
            json!({ "folder": folder }),
        )],
    )))
}

/// Feature: window.open-data-folder.
pub const OPEN_DATA_FOLDER: OperationFeature = OperationFeature { id: "window.open-data-folder", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_open_data_folder {
        use super::super::*;
        use crate::window::testing::{context_for, plan_of, started_with, step_texts};
        use datardo_shared::json::{Json, to_json};

        #[test]
        fn opens_the_data_folder_in_use_in_the_file_manager() {
            let data_folder = "C:\\Users\\me\\AppData\\Roaming\\Datardo";
            let context =
                context_for("window.open-data-folder", |state| state.app.data_folder = data_folder.to_owned());
            assert_eq!(
                step_texts(plan(&context, &started_with(Json::Null)).unwrap()),
                vec![format!("open {data_folder} in the file manager")]
            );
        }

        #[test]
        fn opens_the_folder_datardo_data_names_when_it_is_the_one_in_use() {
            let context =
                context_for("window.open-data-folder", |state| state.app.data_folder = "D:\\tmp\\datardo-test".into());
            let step = to_json(&plan_of(plan(&context, &started_with(Json::Null)).unwrap()).steps[0]);
            assert_eq!(step["action"], "window.open-folder");
            assert_eq!(step["args"], json!({ "folder": "D:\\tmp\\datardo-test" }));
        }

        #[test]
        fn says_the_path_when_the_folder_cannot_be_opened() {
            assert_eq!(
                to_json(&folder_not_opened_error("D:\\tmp\\datardo-test")),
                json!({
                    "code": "window.open-data-folder/failed",
                    "message": "The data folder could not be opened: D:\\tmp\\datardo-test.",
                })
            );
        }
    }
}
