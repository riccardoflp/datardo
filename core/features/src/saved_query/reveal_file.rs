//! Ported from `src/features/saved-query/reveal-file.ts`
//! Feature: saved-query.reveal-file. Shows the file of a saved query in the system's file manager, with the file
//! selected: **Reveal file** in the **…** menu of a query in the folder, started with `{ connection, saved }`, and in
//! the warning about a file that was skipped, started with `{ connection, file }`. Datardo has no editor for these
//! files; once one is corrected in any editor, the folder is read again (`saved-query.read-folder`). The main process
//! says *Could not open the file:* and the system's reason when the file is no longer there.

use super::read_folder::queries_folder_of;
use super::text;
use super::types::{SavedQueryPlace, app_step, arguments_of, full_path, nothing_to_do, saved_ref_of};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run};
use datardo_shared::json::Json;
use serde_json::json;

fn is_safe_path(file: &str) -> bool {
    !file.is_empty() && !file.split('/').any(|part| part.is_empty() || part == "." || part == "..")
}

/// The file to reveal, inside the queries folder: `args.file`, or the file of the query in the folder `args.saved`.
#[must_use]
pub fn file_to_reveal(answers: &Answers) -> Option<String> {
    let file = match arguments_of(answers).get("file") {
        Some(Json::String(named)) => Some(named.clone()),
        _ => saved_ref_of(answers).filter(|saved| saved.place == SavedQueryPlace::Folder).and_then(|saved| saved.file),
    };
    file.filter(|file| is_safe_path(file))
}

/// Feature: saved-query.reveal-file — `reveal C:\repo\.mongoster\queries\shop\orders\paid.json in the file manager`.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let connection = match arguments_of(answers).get("connection") {
        Some(Json::String(named)) => Some(named.as_str()),
        _ => context.target.connection().map(|connection| connection.as_str()),
    };
    let folder = connection.and_then(|connection| queries_folder_of(context, connection));
    let (Some(folder), Some(file)) = (folder, file_to_reveal(answers)) else {
        return Ok(nothing_to_do(text::reveal::TITLE, text::reveal::CANNOT_UNDO));
    };
    let step_text = text::reveal::step(&full_path(&folder, &file, context.platform));
    Ok(run(Plan {
        title: text::reveal::TITLE.to_owned(),
        steps: vec![Step::App(app_step(
            "saved-query.reveal",
            json!({ "queriesFolder": folder, "file": file }),
            step_text,
        ))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::reveal::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.reveal-file", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_reveal_file {
        use super::super::*;
        use crate::connection::testing::state_of;
        use crate::saved_query::testing::saved_ref;
        use crate::saved_query::testing::{
            REPO_FOLDER, answers, answers_with, app_args, context_on, context_on_local, find, in_folder, local,
            plan_of, step_texts,
        };
        use crate::saved_query::types::SavedQuery;
        use datardo_shared::feature::Platform;
        use datardo_shared::target::Target;

        fn reveal(context: &Context, answers: &Answers) -> Outcome {
            plan(context, answers).unwrap()
        }

        #[test]
        fn reveals_the_file_of_a_query_in_the_folder_in_the_file_manager() {
            let saved = SavedQuery::Folder(in_folder("Paid", "paid.json", find("{ status: \"paid\" }", "", "")));
            let outcome = reveal(
                &context_on_local("saved-query.reveal-file"),
                &answers_with(&json!({ "saved": saved_ref(&saved) })),
            );
            assert_eq!(
                step_texts(&outcome),
                [format!("reveal {REPO_FOLDER}\\shop\\orders\\paid.json in the file manager")]
            );
            assert_eq!(
                app_args(&outcome, "saved-query.reveal"),
                json!({ "queriesFolder": REPO_FOLDER, "file": "shop/orders/paid.json" })
            );
        }

        #[test]
        fn reveals_shop_orders_broken_json_from_the_warning_about_it() {
            let context = Context {
                target: Target::Connection { connection: local().saved.id },
                ..context_on_local("saved-query.reveal-file")
            };
            let outcome = reveal(
                &context,
                &answers(json!({ "args": { "connection": "c-local", "file": "shop/orders/broken.json" } })),
            );
            assert_eq!(
                app_args(&outcome, "saved-query.reveal"),
                json!({ "queriesFolder": REPO_FOLDER, "file": "shop/orders/broken.json" })
            );
        }

        #[test]
        fn reveals_nothing_for_a_query_for_me_a_path_out_of_the_folder_or_a_connection_with_no_queries_folder() {
            let context = context_on_local("saved-query.reveal-file");
            let me = reveal(&context, &answers_with(&json!({ "saved": { "place": "me", "name": "Paid" } })));
            assert!(plan_of(&me).steps.is_empty());
            let outside = reveal(&context, &answers_with(&json!({ "file": "../secret.json" })));
            assert!(plan_of(&outside).steps.is_empty());
            let bare = reveal(&context, &answers_with(&json!({ "connection": "c-bare", "file": "a.json" })));
            assert!(plan_of(&bare).steps.is_empty());
        }

        #[test]
        fn works_on_a_macos_path_as_well() {
            let mut connection = local();
            connection.saved.queries_folder = Some("/Users/ada/repo/.mongoster/queries/".to_owned());
            let context = Context {
                platform: Platform::Macos,
                ..context_on("saved-query.reveal-file", "c-local", state_of(&[connection]))
            };
            assert_eq!(
                step_texts(&reveal(&context, &answers_with(&json!({ "file": "shop/orders/paid.json" })))),
                ["reveal /Users/ada/repo/.mongoster/queries/shop/orders/paid.json in the file manager"]
            );
        }
    }
}
