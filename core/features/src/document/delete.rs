//! Ported from `src/features/document/delete.ts`
//! Feature: document.delete. Deletes one document after a confirmation: `db.people.deleteOne({ _id: 7 })`. The
//! document is read first (`document.read`), to know that it is still there; the undo history keeps it by its `_id`.
//! Started with `{ id }`, the `_id` as canonical Extended JSON, on the collection of the row or of the inspector.

use super::read::{read_args, read_document};
use super::text::{self, documents_text};
use super::types::{ReplyOutcome, refresh_after, required_arg, required_place};
use super::write::guard::refused_write;
use super::write::steps::{ONE_WRITE_TIME_LIMIT_MS, collection_request, id_filter, write_step};
use super::write::undo_note::{kept_ids, undo_note_of, undo_of};
use super::write::values::{one_line_text, reply_count};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, need_read, refuse, run,
};
use datardo_shared::json::Json;

fn notified(level: Level, text: String) -> After {
    After::Notify { level, text, actions: None, details: None, element: None }
}

/// Deletes the document after its confirmation.
///
/// # Errors
/// When the feature is started on no collection, or without `id`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.delete/read-only", "document.delete/view") {
        return Ok(refused);
    }
    let id = required_arg(context, answers, "id")?;
    if !answers.contains_key("document") {
        return Ok(need_read("document", "document.read", read_args(&place, &id, None)));
    }
    if read_document(answers, "document").is_none() {
        return Ok(refuse("document.delete/not-found", text::refusals::NOT_FOUND_ALREADY));
    }
    let kept = kept_ids(&place, vec![id.clone()], 1.0);
    let shown = one_line_text(&id);
    let request = collection_request(&place, "deleteOne", vec![id_filter(&id)], ONE_WRITE_TIME_LIMIT_MS);
    Ok(run(Plan {
        title: text::delete::title(&shown),
        steps: vec![write_step(&place, request)],
        danger: Danger::Confirm {
            text: text::delete::question(&shown, &place.collection),
            button: text::delete::BUTTON.to_owned(),
        },
        touches: Some(documents_text(1.0)),
        undo: undo_of(&undo_note_of(&place, &context.state.settings, &kept)?, &kept),
        publishes: true,
        after: vec![notified(Level::Success, text::delete::deleted(&shown, &place.collection)), refresh_after(&place)],
    }))
}

/// What follows the delete, from the reply of `deleteOne`: the notification, or the warning when nothing was gone.
///
/// # Errors
/// When the feature is started on no collection, or without `id`.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<ReplyOutcome> {
    let place = required_place(context, answers)?;
    let shown = one_line_text(&required_arg(context, answers, "id")?);
    let deleted = reply_count(replies.first(), "deletedCount");
    let notice = if deleted == 0.0 {
        notified(Level::Warning, text::refusals::NOT_FOUND_ALREADY.to_owned())
    } else {
        notified(Level::Success, text::delete::deleted(&shown, &place.collection))
    };
    Ok(ReplyOutcome::After { after: vec![notice, refresh_after(&place)] })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.delete", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{
        ContextOptions, assert_json, assert_match, context, context_on, int, local, outcome, plan_of, production,
        recorded, refusal_of, started, step_texts,
    };
    use serde_json::json;

    const RECORDED_LINE: &str = "It can be undone from the Undo history.";
    const OFF_LINE: &str = "The undo history is off for this connection: this can't be undone.";

    fn deleting() -> Answers {
        started(json!({ "id": int(7) }), json!({ "document": { "_id": int(7), "name": "Ada" } }))
    }

    fn undo_off() -> Context {
        context_on(
            "document.delete",
            ContextOptions { settings: Some(json!({ "datardo.undo.enabled": false })), ..ContextOptions::default() },
        )
    }

    mod document_delete {
        use super::*;

        #[test]
        fn asks_delete_document_7_from_people_and_shows_db_people_deleteone_id_7() {
            let plan = plan_of(plan(&context("document.delete"), &deleting()));
            assert_eq!(step_texts(&plan), ["db.people.deleteOne({ _id: 7 })"]);
            assert_eq!(
                plan["danger"],
                json!({ "kind": "confirm", "text": "Delete document 7 from people?", "button": "Delete" })
            );
            assert_eq!(plan["title"], json!("Delete document 7"));
        }

        #[test]
        fn reads_the_document_first_to_know_it_is_still_there() {
            assert_match(
                &outcome(plan(&context("document.delete"), &started(json!({ "id": int(7) }), json!({})))),
                &json!({ "kind": "read", "need": { "key": "document", "read": "document.read", "args": { "id": int(7) } } }),
            );
        }

        #[test]
        fn is_in_the_undo_history_by_its_id_or_says_the_undo_history_is_off_when_it_is() {
            assert_eq!(
                plan_of(plan(&context("document.delete"), &deleting()))["undo"],
                json!({
                    "keeps": {
                        "kind": "ids",
                        "connection": local().saved.id,
                        "database": "shop",
                        "collection": "people",
                        "ids": [int(7)],
                        "count": 1,
                    },
                })
            );
            assert_eq!(plan_of(plan(&undo_off(), &deleting()))["undo"], json!({ "cannot": OFF_LINE }));
            assert_eq!(RECORDED_LINE, text::undo::RECORDED);
        }

        #[test]
        fn says_deleted_document_7_from_people_after_the_delete_recorded_or_not() {
            assert_json(
                &outcome(after_replies(&undo_off(), &deleting(), &[recorded("deleteOne")])),
                &json!({
                    "kind": "after",
                    "after": [
                        { "kind": "notify", "level": "success", "text": "Deleted document 7 from people." },
                        { "kind": "refresh", "connection": local().saved.id },
                    ],
                }),
            );
        }

        #[test]
        fn says_document_not_found_it_may_have_been_deleted_already_when_another_client_deleted_it() {
            let context = context("document.delete");
            assert_eq!(
                refusal_of(plan(&context, &started(json!({ "id": int(7) }), json!({ "document": null })))),
                json!({
                    "code": "document.delete/not-found",
                    "message": "Document not found: it may have been deleted already.",
                })
            );
            assert_match(
                &outcome(after_replies(&context, &deleting(), &[recorded("deleteOne-none")])),
                &json!({
                    "after": [
                        { "kind": "notify", "level": "warning", "text": "Document not found: it may have been deleted already." },
                        {},
                    ],
                }),
            );
        }

        #[test]
        fn is_refused_on_a_view_and_on_a_read_only_connection_and_publishes_the_removal() {
            let context = context("document.delete");
            assert_eq!(
                refusal_of(plan(&context, &started(json!({ "id": int(7), "view": true }), json!({}))))["code"],
                json!("document.delete/view")
            );
            let read_only = context_on(
                "document.delete",
                ContextOptions { connection: Some(production()), ..ContextOptions::default() },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &deleting())),
                json!({ "code": "document.delete/read-only", "message": "The connection Production is read-only." })
            );
            assert_eq!(plan_of(plan(&context, &deleting()))["publishes"], json!(true));
        }

        #[test]
        fn says_deleted_document_7_from_people_once_the_delete_has_run() {
            let answers = started(json!({ "id": int(7) }), json!({ "document": { "_id": int(7) } }));
            assert_eq!(
                plan_of(plan(&context("document.delete"), &answers))["after"],
                json!([
                    { "kind": "notify", "level": "success", "text": "Deleted document 7 from people." },
                    { "kind": "refresh", "connection": local().saved.id },
                ])
            );
        }
    }
}
