//! Ported from `src/features/document/delete-selected.ts`
//! Feature: document.delete-selected. Deletes the documents of the rows selected in the table after one confirmation:
//! `db.people.deleteMany({ _id: { $in: [1, 2, 3] } })`. Started with `{ ids }`, the `_id` of each selected row as
//! canonical Extended JSON; two sub-rows of one document name it once. A selection of one row is `document.delete`.

use super::delete;
use super::text::{self, documents_text};
use super::types::{ReplyOutcome, refresh_after, required_arg, required_place, start_args};
use super::write::guard::refused_write;
use super::write::many::cut_title;
use super::write::steps::{MANY_WRITE_TIME_LIMIT_MS, collection_request, distinct_ids, ids_filter, write_step};
use super::write::undo_note::{kept_ids, undo_note_of, undo_of};
use super::write::values::{one_line_text, reply_count};
use datardo_shared::feature::{After, Answers, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, run};
use datardo_shared::json::Json;

fn notified(text: String) -> After {
    After::Notify { level: Level::Success, text, actions: None, details: None, element: None }
}

/// The `_id`s of the selected rows, each once.
///
/// # Errors
/// When the feature is started without `ids`.
pub fn selected_ids(context: &Context, answers: &Answers) -> Decided<Vec<Json>> {
    let ids = required_arg(context, answers, "ids")?;
    Ok(match &ids {
        Json::Array(ids) => distinct_ids(ids),
        _ => Vec::new(),
    })
}

/// The answers of `document.delete` for the only row selected: these answers, with `args.id` the row's `_id`.
fn one_row(answers: &Answers, only: &Json) -> Answers {
    let mut args = start_args(answers).into_owned();
    args.insert("id".to_owned(), only.clone());
    let mut answers = answers.clone();
    answers.insert("args".to_owned(), Json::Object(args));
    answers
}

/// Deletes the selected documents after their confirmation.
///
/// # Errors
/// When the feature is started on no collection, or without `ids`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.delete-selected/read-only", "document.delete-selected/view")
    {
        return Ok(refused);
    }
    let ids = selected_ids(context, answers)?;
    if let [only] = ids.as_slice() {
        return delete::plan(context, &one_row(answers, only));
    }
    #[allow(clippy::cast_precision_loss)]
    let count = ids.len() as f64;
    let shown = ids.iter().map(one_line_text).collect::<Vec<_>>().join(", ");
    let question = text::delete_selected::question(count, &place.collection);
    let request = collection_request(&place, "deleteMany", vec![ids_filter(&ids)], MANY_WRITE_TIME_LIMIT_MS);
    let kept = kept_ids(&place, ids, count);
    Ok(run(Plan {
        title: cut_title(&text::delete_selected::title(count, &shown)),
        steps: vec![write_step(&place, request)],
        danger: Danger::Confirm {
            text: format!("{question}\n{}", text::delete_selected::selected(count)),
            button: text::delete::BUTTON.to_owned(),
        },
        touches: Some(documents_text(count)),
        undo: undo_of(&undo_note_of(&place, &context.state.settings, &kept)?, &kept),
        publishes: true,
        after: vec![notified(text::delete_selected::deleted(count, &place.collection)), refresh_after(&place)],
    }))
}

/// What follows, from the reply of `deleteMany`: how many were deleted, and that the others were already gone.
///
/// # Errors
/// When the feature is started on no collection, or without `ids`.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<ReplyOutcome> {
    let place = required_place(context, answers)?;
    let ids = selected_ids(context, answers)?;
    if let [only] = ids.as_slice() {
        return delete::after_replies(context, &one_row(answers, only), replies);
    }
    #[allow(clippy::cast_precision_loss)]
    let count = ids.len() as f64;
    let deleted = reply_count(replies.first(), "deletedCount");
    let notice = if deleted == count {
        text::delete_selected::deleted(count, &place.collection)
    } else {
        text::delete_selected::deleted_some(deleted, count, &place.collection)
    };
    Ok(ReplyOutcome::After { after: vec![notified(notice), refresh_after(&place)] })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.delete-selected", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{
        ContextOptions, assert_match, context, context_on, int, outcome, plan_of, production, recorded, refusal_of,
        sent_arguments, started, step_texts,
    };
    use serde_json::json;

    const OVER_LINE: &str = "This can't be undone: the undo history keeps operations of up to 10,000 documents.";

    fn selected() -> Context {
        context("document.delete-selected")
    }

    fn three() -> Json {
        json!([int(1), int(2), int(3)])
    }

    mod document_delete_selected {
        use super::*;

        #[test]
        fn asks_delete_3_documents_from_people_with_the_3_documents_selected_in_the_table_and_deletemany() {
            let plan = plan_of(plan(&selected(), &started(json!({ "ids": three() }), json!({}))));
            assert_eq!(step_texts(&plan), ["db.people.deleteMany({ _id: { $in: [1, 2, 3] } })"]);
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "confirm",
                    "text": "Delete 3 documents from people?\nThe 3 documents selected in the table.",
                    "button": "Delete",
                })
            );
            assert_match(&plan["undo"], &json!({ "keeps": { "kind": "ids", "ids": three(), "count": 3 } }));
        }

        #[test]
        fn deletes_a_document_once_when_a_sub_row_of_its_expanded_array_is_selected_too() {
            let answers = started(json!({ "ids": [int(1), int(2), int(2), int(3)] }), json!({}));
            assert_eq!(sent_arguments(&plan_of(plan(&selected(), &answers))), json!([{ "_id": { "$in": three() } }]));
        }

        #[test]
        fn says_deleted_2_of_3_documents_from_people_the_others_were_already_gone() {
            let answers = started(json!({ "ids": [int(2), int(3), int(404)] }), json!({}));
            assert_match(
                &outcome(after_replies(&selected(), &answers, &[recorded("deleteMany-selected")])),
                &json!({
                    "after": [{ "kind": "notify", "text": "Deleted 2 of 3 documents from people: the others were already gone." }, {}],
                }),
            );
            let answers = started(json!({ "ids": [int(2), int(3)] }), json!({}));
            assert_match(
                &outcome(after_replies(&selected(), &answers, &[recorded("deleteMany-selected")])),
                &json!({ "after": [{ "kind": "notify", "text": "Deleted 2 documents from people." }, {}] }),
            );
        }

        #[test]
        fn cannot_be_undone_with_10_001_documents_selected_and_the_default_limits() {
            let ids: Vec<Json> = (0..10_001).map(int).collect();
            assert_eq!(
                plan_of(plan(&selected(), &started(json!({ "ids": ids }), json!({}))))["undo"],
                json!({ "cannot": OVER_LINE })
            );
        }

        #[test]
        fn is_document_delete_for_one_row_its_result_included() {
            let one = started(json!({ "ids": [int(7)] }), json!({ "document": { "_id": int(7) } }));
            assert_eq!(step_texts(&plan_of(plan(&selected(), &one))), ["db.people.deleteOne({ _id: 7 })"]);
            assert_match(
                &outcome(after_replies(&selected(), &one, &[recorded("deleteOne")])),
                &json!({ "after": [{ "kind": "notify", "text": "Deleted document 7 from people." }, {}] }),
            );
        }

        #[test]
        fn is_refused_on_a_view_and_on_a_read_only_connection() {
            assert_eq!(
                refusal_of(plan(&selected(), &started(json!({ "ids": three(), "view": true }), json!({}))))["code"],
                json!("document.delete-selected/view")
            );
            let read_only = context_on(
                "document.delete-selected",
                ContextOptions { connection: Some(production()), ..ContextOptions::default() },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &started(json!({ "ids": three() }), json!({}))))["code"],
                json!("document.delete-selected/read-only")
            );
        }

        #[test]
        fn says_deleted_3_documents_from_people_once_the_delete_has_run() {
            let plan = plan_of(plan(&selected(), &started(json!({ "ids": three() }), json!({}))));
            assert_eq!(
                plan["after"][0],
                json!({ "kind": "notify", "level": "success", "text": "Deleted 3 documents from people." })
            );
        }
    }
}
