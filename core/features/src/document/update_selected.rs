//! Ported from `src/features/document/update-selected.ts`
//! Feature: document.update-selected. Runs **Update many** on exactly the documents selected in the table, whatever
//! the filter of the query bar is: its filter is `{ _id: { $in: [2, 3, 5] } }` of the selected rows, each document
//! once. Started with `{ ids }`, the `_id` of each selected row as canonical Extended JSON. It asks, confirms and
//! refuses as `document.update-many`, whose codes its refusals carry.

use super::delete_selected::selected_ids;
use super::text;
use super::types::{ReplyOutcome, required_place};
use super::update_many::{self, plan_update, update_input};
use super::write::guard::refused_write;
use super::write::many::{WrittenFilter, count_need};
use super::write::steps::ids_filter;
use super::write::values::one_line_text;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse};
use datardo_shared::json::{Json, JsonObject};

/// The filter of the selected documents, written as the form shows it; `None` when no row is selected.
///
/// # Errors
/// When the feature is started without `ids`.
pub fn selected_filter(context: &Context, answers: &Answers) -> Decided<Option<WrittenFilter>> {
    let ids = selected_ids(context, answers)?;
    if ids.is_empty() {
        return Ok(None);
    }
    let filter = ids_filter(&ids);
    let written = one_line_text(&filter);
    let value = match filter {
        Json::Object(value) => value,
        _ => JsonObject::new(),
    };
    Ok(Some(WrittenFilter { written, value, empty: false }))
}

/// Counts the selected documents, asks the update, and updates them.
///
/// # Errors
/// When the feature is started on no collection, or without `ids`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.update-many/read-only", "document.update-many/view") {
        return Ok(refused);
    }
    let Some(filter) = selected_filter(context, answers)? else {
        return Ok(refuse("document.update-many/invalid-filter", text::many::INVALID_FILTER));
    };
    Ok(match update_input(context, answers, &place, &filter)? {
        None => count_need(&place, &filter, context.now),
        Some(input) => plan_update(context, answers, &input),
    })
}

/// What follows, from the reply of `updateMany`, as `document.update-many` says it.
///
/// # Errors
/// When the feature is started on no collection.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<ReplyOutcome> {
    update_many::after_replies(context, answers, replies)
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.update-selected", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{
        ContextOptions, assert_match, context, context_on, int, outcome, plan_of, production, question_of, refusal_of,
        sent_arguments, started, step_texts,
    };
    use serde_json::json;

    fn selected() -> Context {
        context("document.update-selected")
    }

    fn ids() -> Json {
        json!([int(2), int(3), int(5)])
    }

    mod document_update_selected {
        use super::*;

        #[test]
        fn opens_update_many_people_showing_id_in_2_3_5_and_3_documents_match_the_filter() {
            let answers = started(json!({ "ids": ids(), "filter": "{ status: \"new\" }" }), json!({}));
            assert_match(
                &outcome(plan(&selected(), &answers)),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "count",
                        "read": "query.count",
                        "args": { "filter": "{ _id: { $in: [2, 3, 5] } }", "exact": true },
                    },
                }),
            );
            let form = question_of(plan(&selected(), &started(json!({ "ids": ids() }), json!({ "count": 3 }))));
            assert_eq!(form["title"], json!("Update many · people"));
            assert_eq!(form["text"], json!("{ _id: { $in: [2, 3, 5] } }\n3 documents match the filter."));
        }

        #[test]
        fn changes_those_three_documents_only_whatever_the_filter_of_the_query_bar_is() {
            let answers = started(
                json!({ "ids": ids(), "filter": "{ status: \"new\" }" }),
                json!({ "count": 3, "update": "{ $set: { status: \"archived\" } }" }),
            );
            let plan = plan_of(plan(&selected(), &answers));
            assert_eq!(
                step_texts(&plan),
                ["db.people.updateMany({ _id: { $in: [2, 3, 5] } }, { $set: { status: \"archived\" } })"]
            );
            assert_match(&plan["danger"], &json!({ "button": "Update 3 documents" }));
        }

        #[test]
        fn counts_a_document_once_when_a_sub_row_of_its_expanded_array_is_selected_too() {
            let answers = started(
                json!({ "ids": [int(2), int(2), int(3)] }),
                json!({ "count": 2, "update": "{ $inc: { n: 1 } }" }),
            );
            let plan = plan_of(plan(&selected(), &answers));
            assert_eq!(sent_arguments(&plan)[0], json!({ "_id": { "$in": [int(2), int(3)] } }));
        }

        #[test]
        fn is_refused_as_update_many_is_on_a_view_and_on_a_read_only_connection() {
            assert_eq!(
                refusal_of(plan(&selected(), &started(json!({ "ids": ids(), "view": true }), json!({}))))["code"],
                json!("document.update-many/view")
            );
            let read_only = context_on(
                "document.update-selected",
                ContextOptions { connection: Some(production()), ..ContextOptions::default() },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &started(json!({ "ids": ids() }), json!({}))))["code"],
                json!("document.update-many/read-only")
            );
        }
    }
}
