//! Ported from `src/features/search/copy-id.ts`
//! Feature: search.copy-id
//!
//! Copies the `_id` of a result as the page shows it, in mongosh syntax (`ObjectId("65f1c0a2b3d4e5f6a7b8c9d0")`,
//! `"A-17"` with its quotes), to paste it in a filter or in another search, where **Contains** finds the same document
//! by its `_id`. It changes only the clipboard: it neither selects the item nor opens the document.
//!
//! Started with `{ id }`, the `_id` as canonical Extended JSON.

use super::text;
use crate::nav::types::{app_plan, app_step, start_args};
use crate::query::format::{Layout, formatted_value};
use datardo_shared::feature::{After, Answers, Context, Decided, Level, OperationFeature, Outcome, Undo, run};
use datardo_shared::json::Json;
use serde_json::json;

/// The app action that puts a text on the clipboard.
pub const COPY_ACTION: &str = "nav.copy";

/// The `_id` as it is copied: in mongosh syntax, on one line.
#[must_use]
pub fn copied_id(id: &Json) -> String {
    formatted_value(id, Layout::OneLine, None)
}

/// Feature: search.copy-id — the `_id` to the clipboard, and *Copied to the clipboard*.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let mut empty = app_plan(text::copy::TITLE, Vec::new(), Vec::new());
    empty.undo = Undo::Cannot { cannot: text::copy::NOTHING_WRITTEN.to_owned() };
    let Some(id) = start_args(answers).get("id").cloned() else {
        return Ok(run(empty));
    };
    let copied = copied_id(&id);
    empty.steps = vec![app_step(&text::copy::step(&copied), COPY_ACTION, json!({ "text": copied }))];
    empty.after = vec![After::Notify {
        level: Level::Info,
        text: text::copy::COPIED.to_owned(),
        actions: None,
        details: None,
        element: None,
    }];
    Ok(run(empty))
}

/// The feature, as the runner starts it.
pub const COPY_ID: OperationFeature = OperationFeature { id: "search.copy-id", plan };

#[cfg(test)]
mod tests {
    mod search_copy_id {
        use super::super::*;
        use crate::connection::testing::{answers, assert_json, assert_match, plan_of};
        use crate::search::match_::matches;
        use crate::search::testing::{context_on, document, object_id};
        use crate::search::text::wanted;
        use crate::search::types::SearchMode;
        use datardo_shared::json::to_json;

        fn first() -> Json {
            object_id("65f1c0a2b3d4e5f6a7b8c9d0")
        }

        fn copied(id: Json) -> Json {
            plan_of(&to_json(&plan(&context_on("search.copy-id"), &answers(json!({ "args": { "id": id } }))).unwrap()))
        }

        fn step_of(plan: &Json) -> Json {
            let step = plan["steps"][0].clone();
            assert_eq!(step["kind"], "app", "Expected an app step");
            step
        }

        #[test]
        fn copies_exactly_object_id_65f1c0a2b3d4e5f6a7b8c9d0_and_says_copied_to_the_clipboard() {
            let plan = copied(first());
            assert_match(
                &step_of(&plan),
                &json!({
                    "text": "copy ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d0\") to the clipboard",
                    "action": "nav.copy",
                    "args": { "text": "ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d0\")" },
                }),
            );
            assert_json(
                &plan["after"],
                &json!([{ "kind": "notify", "level": "info", "text": "Copied to the clipboard" }]),
            );
        }

        #[test]
        fn copies_a_string_id_with_its_quotes() {
            assert_json(&step_of(&copied(json!("A-17")))["args"], &json!({ "text": "\"A-17\"" }));
        }

        #[test]
        fn copies_what_finds_the_same_document_again_when_pasted_in_the_text_of_the_page() {
            let step = step_of(&copied(first()));
            let text = step["args"]["text"].as_str().unwrap();
            let found = matches(
                &document(json!({ "_id": first(), "name": "x" })),
                &wanted(text, SearchMode::Contains, false),
                false,
            );
            assert_eq!(to_json(&found)["matches"][0]["path"], json!("_id"));
        }

        #[test]
        fn neither_selects_the_item_nor_opens_the_document() {
            let plan = copied(first());
            assert_eq!(plan["steps"].as_array().unwrap().len(), 1);
            assert!(
                !plan["after"].as_array().unwrap().iter().any(|each| each["kind"] == "start" || each["kind"] == "open")
            );
        }
    }
}
