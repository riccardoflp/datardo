//! Ported from `src/features/document/delete-many.ts`
//! Feature: document.delete-many. Deletes every document matching the filter of the query bar:
//! `db.orders.deleteMany({ status: "draft" })`. Started with `{ filter }`, the text of **Filter** as written. It
//! counts the matching documents (`query.count`) and confirms with the count; with an empty filter whose delete will
//! not be recorded in the undo history, the confirmation asks the collection's name (D39).

use super::text::{self, documents_text};
use super::types::{DocumentPlace, ReplyOutcome, refresh_after, required_place, start_args, text_arg};
use super::write::guard::refused_write;
use super::write::many::{WrittenFilter, count_need, count_of, cut_title, filter_line, filter_of_text, one_line};
use super::write::steps::{MANY_WRITE_TIME_LIMIT_MS, collection_request, write_step};
use super::write::undo_note::{UndoNote, kept_filter, undo_note_of, undo_of};
use super::write::values::reply_count;
use crate::aggregate::types::makers_of;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, refuse, run,
};
use datardo_shared::json::Json;

fn notified(text: String) -> After {
    After::Notify { level: Level::Success, text, actions: None, details: None, element: None }
}

/// The danger of the delete: the form with the count, or every document of the collection; destructive as D39 says.
#[must_use]
pub fn delete_danger(place: &DocumentPlace, filter: &WrittenFilter, count: f64, note: &UndoNote) -> Danger {
    if !filter.empty {
        let lines = [text::delete_many::form(&place.collection), filter_line(filter), text::many::match_(count)];
        return Danger::Confirm { text: lines.join("\n"), button: text::delete_many::button(count) };
    }
    let question = format!("{}\n{}", text::delete_many::all(count, &place.collection), text::many::EMPTY_FILTER_DETAIL);
    let button = text::delete_many::ALL_BUTTON.to_owned();
    if note.recorded {
        Danger::Confirm { text: question, button }
    } else {
        Danger::Destructive { text: question, button, name: place.collection.clone() }
    }
}

/// Counts the documents matching the filter of the query bar and deletes them after the confirmation.
///
/// # Errors
/// When the feature is started on no collection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.delete-many/read-only", "document.delete-many/view") {
        return Ok(refused);
    }
    let source = text_arg(&start_args(answers), "filter").unwrap_or_default().to_owned();
    let Ok(filter) = filter_of_text(&source, &mut makers_of(context)) else {
        return Ok(refuse("document.delete-many/invalid-filter", text::many::INVALID_FILTER));
    };
    let Some(count) = count_of(answers) else {
        return Ok(count_need(&place, &filter, context.now));
    };
    if count == 0.0 {
        return Ok(refuse("document.delete-many/no-match", text::many::match_(0.0)));
    }
    let kept = kept_filter(&place, Json::Object(filter.value.clone()), count);
    let note = undo_note_of(&place, &context.state.settings, &kept)?;
    let request =
        collection_request(&place, "deleteMany", vec![Json::Object(filter.value.clone())], MANY_WRITE_TIME_LIMIT_MS);
    let written = one_line(&filter.written);
    Ok(run(Plan {
        title: cut_title(&text::delete_many::title(if written.is_empty() { "{}" } else { &written })),
        steps: vec![write_step(&place, request)],
        danger: delete_danger(&place, &filter, count, &note),
        touches: Some(documents_text(count)),
        undo: undo_of(&note, &kept),
        publishes: true,
        after: vec![notified(text::delete_many::deleted(count, &place.collection)), refresh_after(&place)],
    }))
}

/// What follows, from the reply of `deleteMany`: how many documents were deleted.
///
/// # Errors
/// When the feature is started on no collection.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<ReplyOutcome> {
    let place = required_place(context, answers)?;
    let notice = text::delete_many::deleted(reply_count(replies.first(), "deletedCount"), &place.collection);
    Ok(ReplyOutcome::After { after: vec![notified(notice), refresh_after(&place)] })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.delete-many", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{
        ContextOptions, assert_json, assert_match, context_on, local, on_orders, outcome, plan_of, production,
        recorded, refusal_of, started, step_texts,
    };
    use serde_json::json;

    const OFF_LINE: &str = "The undo history is off for this connection: this can't be undone.";
    const EMPTY_DETAIL: &str = "The filter is empty, so every document of the collection is affected.";

    fn orders_with(settings: Json) -> Context {
        context_on(
            "document.delete-many",
            ContextOptions { collection: Some("orders"), settings: Some(settings), ..ContextOptions::default() },
        )
    }

    fn undo_off() -> Context {
        orders_with(json!({ "datardo.undo.enabled": false }))
    }

    fn limited() -> Context {
        orders_with(json!({ "datardo.undo.maxDocumentsPerOperation": 1_000 }))
    }

    fn orders() -> Context {
        on_orders("document.delete-many")
    }

    /// The answers of a delete of the documents of `filter`, `count` of them.
    fn deleting(filter: &str, count: u32) -> Answers {
        started(json!({ "filter": filter }), json!({ "count": count }))
    }

    mod document_delete_many {
        use super::*;

        #[test]
        fn confirms_db_orders_deletemany_status_draft_with_4_documents_match_the_filter_and_delete_4_documents() {
            let plan = plan_of(plan(&orders(), &deleting("{ status: \"draft\" }", 4)));
            assert_eq!(step_texts(&plan), ["db.orders.deleteMany({ status: \"draft\" })"]);
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "confirm",
                    "text": "Delete many · orders\n{ status: \"draft\" }\n4 documents match the filter.",
                    "button": "Delete 4 documents",
                })
            );
            assert_match(
                &plan["undo"],
                &json!({ "keeps": { "kind": "filter", "filter": { "status": "draft" }, "count": 4 } }),
            );
            assert_json(
                &outcome(after_replies(
                    &orders(),
                    &deleting("{ status: \"draft\" }", 2),
                    &[recorded("deleteMany-selected")],
                )),
                &json!({
                    "kind": "after",
                    "after": [
                        { "kind": "notify", "level": "success", "text": "Deleted 2 documents from orders." },
                        { "kind": "refresh", "connection": local().saved.id },
                    ],
                }),
            );
        }

        #[test]
        fn counts_the_documents_of_the_filter_exactly_before_the_confirmation() {
            assert_match(
                &outcome(plan(&orders(), &started(json!({ "filter": "{ status: \"draft\" }" }), json!({})))),
                &json!({
                    "kind": "read",
                    "need": { "key": "count", "read": "query.count", "args": { "filter": "{ status: \"draft\" }", "exact": true } },
                }),
            );
        }

        #[test]
        fn asks_delete_all_1_204_documents_of_orders_with_no_field_to_type_when_the_undo_history_keeps_it() {
            assert_eq!(
                plan_of(plan(&orders(), &deleting("{}", 1_204)))["danger"],
                json!({
                    "kind": "confirm",
                    "text": format!("Delete all 1,204 documents of orders?\n{EMPTY_DETAIL}"),
                    "button": "Delete all",
                })
            );
        }

        #[test]
        fn asks_type_orders_to_confirm_with_an_empty_filter_and_the_undo_history_off_a_blank_filter_being() {
            for filter in ["", "{}"] {
                let plan = plan_of(plan(&undo_off(), &deleting(filter, 1_204)));
                assert_eq!(
                    plan["danger"],
                    json!({
                        "kind": "destructive",
                        "text": format!("Delete all 1,204 documents of orders?\n{EMPTY_DETAIL}"),
                        "button": "Delete all",
                        "name": "orders",
                    })
                );
                assert_eq!(plan["undo"], json!({ "cannot": OFF_LINE }));
            }
        }

        #[test]
        fn asks_type_orders_to_confirm_too_with_the_limit_at_1_000_and_1_204_documents() {
            assert_match(
                &plan_of(plan(&limited(), &deleting("", 1_204)))["danger"],
                &json!({ "kind": "destructive", "name": "orders" }),
            );
        }

        #[test]
        fn has_no_field_to_type_for_id_exists_true_with_the_undo_history_off() {
            let plan = plan_of(plan(&undo_off(), &deleting("{ _id: { $exists: true } }", 1_204)));
            assert_match(&plan["danger"], &json!({ "kind": "confirm", "button": "Delete 1,204 documents" }));
            assert_eq!(plan["undo"], json!({ "cannot": OFF_LINE }));
        }

        #[test]
        fn says_no_documents_match_the_filter_and_asks_nothing_when_the_filter_matches_nothing() {
            assert_eq!(
                refusal_of(plan(&orders(), &deleting("{ status: \"gone\" }", 0))),
                json!({ "code": "document.delete-many/no-match", "message": "No documents match the filter." })
            );
        }

        #[test]
        fn is_refused_on_a_view_on_a_read_only_connection_and_for_a_filter_that_is_not_a_document() {
            assert_eq!(
                refusal_of(plan(&orders(), &started(json!({ "filter": "{}", "view": true }), json!({}))))["code"],
                json!("document.delete-many/view")
            );
            let read_only = context_on(
                "document.delete-many",
                ContextOptions {
                    collection: Some("orders"),
                    connection: Some(production()),
                    ..ContextOptions::default()
                },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &started(json!({ "filter": "{}" }), json!({}))))["code"],
                json!("document.delete-many/read-only")
            );
            assert_eq!(
                refusal_of(plan(&orders(), &started(json!({ "filter": "[1]" }), json!({})))),
                json!({
                    "code": "document.delete-many/invalid-filter",
                    "message": "Invalid query syntax — check the highlighted field.",
                })
            );
        }

        #[test]
        fn keeps_the_deleted_documents_by_the_filter_and_publishes_each_removal() {
            let plan = plan_of(plan(&orders(), &deleting("{ status: \"draft\" }", 4)));
            assert_eq!(plan["publishes"], json!(true));
            assert_eq!(plan["touches"], json!("4 documents"));
        }

        #[test]
        fn says_deleted_4_documents_from_orders_with_the_count_confirmed() {
            let plan = plan_of(plan(&orders(), &deleting("{ status: \"draft\" }", 4)));
            assert_eq!(
                plan["after"][0],
                json!({ "kind": "notify", "level": "success", "text": "Deleted 4 documents from orders." })
            );
        }
    }
}
