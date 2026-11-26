//! Ported from `src/features/document/duplicate.ts`
//! Feature: document.duplicate. Opens the insert dialog with a copy of a document without its `_id`, to insert it as
//! a new one. The document is read in full and with its types (`document.read`), so the copy does not depend on the
//! projection of the query; it is written in mongosh syntax indented by two spaces, where a number whose type a plain
//! number would lose keeps it (`NumberLong(7)`, `Double(5)`). It writes nothing by itself: **Insert** in the dialog
//! does (`document.insert`).
//!
//! Started with `{ id }`, the `_id` as canonical Extended JSON.

use super::read::{read_args, read_document};
use super::text;
use super::types::{JsonRecord, collection_target, required_arg, required_place};
use super::write::guard::refused_write;
use super::write::values::{document_text, without_id};
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, need_read, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use serde_json::json;

/// The text the insert dialog opens with: the document without `_id`, in mongosh syntax.
#[must_use]
pub fn duplicate_text(document: &JsonRecord) -> String {
    document_text(&Json::Object(without_id(document)))
}

/// Reads the document, then opens the insert dialog with its copy.
///
/// # Errors
/// When the feature is started on no collection, or without `id`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.duplicate/read-only", "document.duplicate/view") {
        return Ok(refused);
    }
    let id = required_arg(context, answers, "id")?;
    if !answers.contains_key("document") {
        return Ok(need_read("document", "document.read", read_args(&place, &id, None)));
    }
    let Some(document) = read_document(answers, "document") else {
        return Ok(refuse("document.duplicate/not-found", text::refusals::NOT_FOUND));
    };
    let args = json!({
        "connection": place.connection,
        "database": place.database,
        "collection": place.collection,
        "text": duplicate_text(document),
    });
    Ok(run(Plan {
        title: text::duplicate::TITLE.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::undo::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: vec![After::Start {
            feature: FeatureId::from("document.insert"),
            target: collection_target(&place),
            args: Some(args),
        }],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.duplicate", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::mongosh::helpers::no_makers;
    use crate::document::parse_insert_text::documents_of_text;
    use crate::document::testing::{
        ContextOptions, assert_match, context, context_on, double, int, local, long, outcome, plan_of, production,
        refusal_of, started,
    };

    fn duplicating() -> Context {
        context("document.duplicate")
    }

    fn document() -> JsonRecord {
        let document = json!({ "_id": int(7), "name": "Ada", "price": double("5.0"), "big": long("7"), "tags": ["a"] });
        document.as_object().cloned().unwrap_or_default()
    }

    mod document_duplicate {
        use super::*;

        #[test]
        fn opens_insert_into_people_with_the_document_in_mongosh_syntax_indented_by_two_spaces_without_id() {
            let plan =
                plan_of(plan(&duplicating(), &started(json!({ "id": int(7) }), json!({ "document": document() }))));
            assert_eq!(plan["steps"], json!([]));
            assert_eq!(
                plan["after"],
                json!([{
                    "kind": "start",
                    "feature": "document.insert",
                    "target": { "kind": "collection", "connection": local().saved.id, "database": "shop", "collection": "people" },
                    "args": {
                        "connection": local().saved.id,
                        "database": "shop",
                        "collection": "people",
                        "text": duplicate_text(&document()),
                    },
                }])
            );
            assert_eq!(
                duplicate_text(&document()),
                "{\n  name: \"Ada\",\n  price: Double(5),\n  big: NumberLong(7),\n  tags: [\n    \"a\"\n  ]\n}"
            );
        }

        #[test]
        fn keeps_a_double_of_5_0_and_a_long_of_7_in_the_copy_which_inserts_with_the_same_fields_and_a_new_id() {
            let read = documents_of_text(&duplicate_text(&document()), &mut no_makers());
            assert_eq!(
                read.map(|documents| documents.into_iter().map(Json::Object).collect::<Vec<_>>()),
                Ok(vec![json!({ "name": "Ada", "price": double("5.0"), "big": long("7"), "tags": ["a"] })])
            );
        }

        #[test]
        fn reads_the_whole_document_whatever_the_projection_of_the_query_bar() {
            let answers = started(json!({ "id": int(7), "projection": "{ name: 1 }" }), json!({}));
            assert_match(
                &outcome(plan(&duplicating(), &answers)),
                &json!({ "kind": "read", "need": { "read": "document.read", "args": { "id": int(7) } } }),
            );
            let read = outcome(plan(&duplicating(), &started(json!({ "id": int(7) }), json!({}))));
            assert_eq!(read["kind"], json!("read"));
            assert!(read["need"]["args"].get("field").is_none());
        }

        #[test]
        fn says_document_not_found_it_may_have_been_deleted_and_opens_nothing_for_a_document_deleted_meanwhile() {
            assert_eq!(
                refusal_of(plan(&duplicating(), &started(json!({ "id": int(7) }), json!({ "document": null })))),
                json!({ "code": "document.duplicate/not-found", "message": "Document not found: it may have been deleted." })
            );
        }

        #[test]
        fn is_refused_on_a_view_and_on_a_read_only_connection() {
            assert_eq!(
                refusal_of(plan(&duplicating(), &started(json!({ "id": int(7), "view": true }), json!({}))))["code"],
                json!("document.duplicate/view")
            );
            let read_only = context_on(
                "document.duplicate",
                ContextOptions { connection: Some(production()), ..ContextOptions::default() },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &started(json!({ "id": int(7) }), json!({}))))["code"],
                json!("document.duplicate/read-only")
            );
        }
    }
}
