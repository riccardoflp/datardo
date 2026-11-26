//! Ported from `src/features/history/copy-version.ts`
//! Feature: history.copy-version
//!
//! Copies the document as it was in an exact version, in mongosh syntax on several lines (`query.format`), ready for the
//! insert dialog: `ObjectId("…")`, `ISODate("…")` and `NumberLong(…)` as its types need. A partial version cannot be
//! copied, since its unknown values have no text, nor a version without a document. It writes nothing.
//!
//! Started with `{ document, state }`: the version's document as canonical Extended JSON, and its state.

use super::text::copy_text;
use super::types::{is_record, object_of};
use crate::aggregate::mongosh::format::{Layout, PRETTY_WIDTH, formatted_value};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Undo, args_of, run,
};
use datardo_shared::json::Json;

/// The text a version is copied as: its document in mongosh syntax on several lines.
#[must_use]
pub fn version_text(document: &Json) -> String {
    formatted_value(document, Layout::Pretty { width: PRETTY_WIDTH, level: None })
}

/// Feature: history.copy-version — no step; what follows copies the document of an exact version.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = object_of(Some(args_of(answers)));
    let document = args.get("document");
    let copies = args.get("state").and_then(Json::as_str) == Some("exact") && is_record(document);
    let after = match document {
        Some(document) if copies => vec![
            After::Copy { text: version_text(document) },
            After::Notify {
                level: Level::Success,
                text: copy_text::COPIED.to_owned(),
                actions: None,
                details: None,
                element: None,
            },
        ],
        _ => Vec::new(),
    };
    Ok(run(Plan {
        title: copy_text::TITLE.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: copy_text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    }))
}

/// The feature, as the runner starts it.
#[must_use]
pub fn feature() -> OperationFeature {
    OperationFeature { id: "history.copy-version", plan }
}

#[cfg(test)]
mod tests {
    mod history_copy_version {
        use super::super::*;
        use crate::connection::testing::{answers, app_context, plan_of};
        use crate::history::testing::mongo_state;
        use datardo_shared::json::to_json;
        use serde_json::json;

        #[test]
        fn copies_an_exact_version_in_mongosh_syntax_and_says_so() {
            let document = json!({ "_id": { "$oid": "65f1c0de9a7b4e00012f3a2c" }, "total": { "$numberLong": "250" } });
            let context = app_context("history.copy-version", mongo_state("replica-set"));
            let outcome = plan(&context, &answers(json!({ "args": { "document": document, "state": "exact" } })));
            let copied = plan_of(&to_json(&outcome.ok()));
            assert_eq!(copied["steps"], json!([]));
            assert_eq!(
                copied["after"],
                json!([
                    { "kind": "copy", "text": "{ _id: ObjectId(\"65f1c0de9a7b4e00012f3a2c\"), total: NumberLong(250) }" },
                    { "kind": "notify", "level": "success", "text": "Copied to the clipboard" },
                ])
            );
        }

        #[test]
        fn copies_nothing_of_a_partial_version() {
            let context = app_context("history.copy-version", mongo_state("replica-set"));
            let outcome = plan(&context, &answers(json!({ "args": { "document": {}, "state": "partial" } })));
            assert_eq!(plan_of(&to_json(&outcome.ok()))["after"], json!([]));
        }
    }
}
