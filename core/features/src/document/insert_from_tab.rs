//! Ported from `src/features/document/insert-from-tab.ts`
//! Feature: document.insert-from-tab. Inserts the document written in the document tab of a new document:
//! `db.people.insertOne({ name: "Ada" })`. A document tab inserts one document: an array is refused as *A document
//! must be an object { … }*. The connection is read as it is when the insert is asked (D14).
//!
//! Started on the new document's tab (`args.tab`, or the active tab), whose collection and draft it reads; the window
//! may send `{ connection, database, collection, text }` instead.

use super::insert::{inserted_id, inserted_kept};
use super::keep_numeric_types::edited_value_of;
use super::text;
use super::types::{JsonRecord, ReplyOutcome, refresh_after, required_place, start_args, tab_of, text_arg};
use super::write::guard::refused_write;
use super::write::steps::{ONE_WRITE_TIME_LIMIT_MS, collection_request, write_step};
use super::write::undo_note::{undo_note_of, undo_of};
use super::write::values::{document_value, one_line_text};
use crate::aggregate::types::makers_of;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, refuse, run,
};
use datardo_shared::json::Json;

fn notified(text: String) -> After {
    After::Notify { level: Level::Success, text, actions: None, details: None, element: None }
}

/// Inserts the document of the tab.
///
/// # Errors
/// When the feature is started on no collection, or on no tab of a new document and without `text`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.insert-from-tab/read-only", "document.insert-from-tab/view")
    {
        return Ok(refused);
    }
    let source = text_arg(&start_args(answers), "text")
        .map(str::to_owned)
        .or_else(|| tab_of(context, answers).and_then(|tab| tab.draft.as_ref()).map(|draft| draft.text.clone()))
        .ok_or_else(|| Failure::new("document.insert-from-tab is started on the tab of a new document."))?;
    let edited = match edited_value_of(&source, makers_of(context)) {
        Ok(edited) => edited,
        Err(message) => {
            return Ok(refuse("document.insert-from-tab/invalid", text::refusals::invalid_document(&message)));
        }
    };
    let Some(document) = document_value(&edited.value).cloned() else {
        return Ok(refuse("document.insert-from-tab/not-a-document", text::refusals::NOT_A_DOCUMENT));
    };
    let kept = inserted_kept(&place, std::slice::from_ref(&document));
    let notice = inserted_notice(&document, &place.collection);
    let request = collection_request(&place, "insertOne", vec![Json::Object(document)], ONE_WRITE_TIME_LIMIT_MS);
    Ok(run(Plan {
        title: text::insert::PLAN_ONE.to_owned(),
        steps: vec![write_step(&place, request)],
        danger: NO_DANGER,
        touches: None,
        undo: undo_of(&undo_note_of(&place, &context.state.settings, &kept)?, &kept),
        publishes: true,
        after: vec![notified(notice), refresh_after(&place)],
    }))
}

/// The notification of the insert, known before it runs: *Inserted document 7* when the document carries its `_id`,
/// else *Inserted 1 document into people.*, since the `_id` the server gives is in a reply (Q58, Q65).
#[must_use]
pub fn inserted_notice(document: &JsonRecord, collection: &str) -> String {
    match document.get("_id") {
        None => text::insert::inserted_count(1.0, collection),
        Some(id) => text::insert_from_tab::inserted(&one_line_text(id)),
    }
}

/// What follows, from the reply of `insertOne`: *Inserted document ObjectId("…")*.
///
/// # Errors
/// When the feature is started on no collection.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<ReplyOutcome> {
    let place = required_place(context, answers)?;
    let id = inserted_id(replies.first());
    let notice = text::insert_from_tab::inserted(&id.map(one_line_text).unwrap_or_default());
    Ok(ReplyOutcome::After { after: vec![notified(notice), refresh_after(&place)] })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.insert-from-tab", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{
        ContextOptions, assert_json, assert_match, context, context_on, int, local, outcome, plan_of, production,
        recorded, refusal_of, started, step_texts,
    };
    use serde_json::json;

    fn from_tab() -> Context {
        context("document.insert-from-tab")
    }

    fn with_text(text: &str) -> Answers {
        started(json!({ "text": text }), json!({}))
    }

    fn record(value: Json) -> JsonRecord {
        value.as_object().cloned().unwrap_or_default()
    }

    mod document_insert_from_tab {
        use super::*;

        #[test]
        fn runs_insertone_for_new_document_1_holding_name_ada_and_says_inserted_document_objectid() {
            let plan = plan_of(plan(&from_tab(), &with_text("{ name: \"Ada\" }")));
            assert_eq!(step_texts(&plan), ["db.people.insertOne({ name: \"Ada\" })"]);
            assert_eq!(plan["title"], json!("Insert document"));
            assert_match(&plan["undo"], &json!({ "keeps": { "kind": "inserted", "ids": [], "count": 1 } }));
            assert_json(
                &outcome(after_replies(&from_tab(), &with_text("{ name: \"Ada\" }"), &[recorded("insertOne")])),
                &json!({
                    "kind": "after",
                    "after": [
                        { "kind": "notify", "level": "success", "text": "Inserted document ObjectId(\"6afe48bc6ece4e0d19cc4293\")" },
                        { "kind": "refresh", "connection": local().saved.id },
                    ],
                }),
            );
        }

        #[test]
        fn refuses_an_array_with_a_document_must_be_an_object() {
            assert_eq!(
                refusal_of(plan(&from_tab(), &with_text("[ { a: 1 }, { a: 2 } ]"))),
                json!({ "code": "document.insert-from-tab/not-a-document", "message": "A document must be an object { … }" })
            );
        }

        #[test]
        fn refuses_text_that_does_not_parse_a_read_only_connection_and_a_view() {
            assert_eq!(
                refusal_of(plan(&from_tab(), &with_text("{ a: ")))["code"],
                json!("document.insert-from-tab/invalid")
            );
            let read_only = context_on(
                "document.insert-from-tab",
                ContextOptions { connection: Some(production()), ..ContextOptions::default() },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &with_text("{}")))["code"],
                json!("document.insert-from-tab/read-only")
            );
            assert_eq!(
                refusal_of(plan(&from_tab(), &started(json!({ "text": "{}", "view": true }), json!({}))))["code"],
                json!("document.insert-from-tab/view")
            );
        }

        #[test]
        fn is_in_the_undo_history_as_insert_document_and_publishes() {
            let plan = plan_of(plan(&from_tab(), &with_text("{ _id: 5, name: \"Ada\" }")));
            assert_match(&plan["undo"], &json!({ "keeps": { "kind": "inserted", "ids": [int(5)] } }));
            assert_eq!(plan["publishes"], json!(true));
        }

        #[test]
        fn says_inserted_document_7_when_the_document_carries_its_id_and_inserted_1_document_into_people_otherwise() {
            assert_eq!(inserted_notice(&record(json!({ "_id": int(7) })), "people"), "Inserted document 7");
            assert_eq!(
                inserted_notice(&record(json!({ "name": "Ada" })), "people"),
                "Inserted 1 document into people."
            );
            let plan = plan_of(plan(&from_tab(), &with_text("{ name: \"Ada\" }")));
            assert_eq!(
                plan["after"][0],
                json!({ "kind": "notify", "level": "success", "text": "Inserted 1 document into people." })
            );
        }
    }
}
