//! Ported from `src/features/document/update-many.ts`
//! Feature: document.update-many. Applies update operators, or an update pipeline, to every document matching the
//! filter of the query bar: `db.orders.updateMany({ status: "new" }, { $set: { status: "archived" } })`. Started with
//! `{ filter }`, the text of **Filter** as written. It counts the matching documents (`query.count`), asks the update
//! in the form **Update many · orders**, and confirms with the count. With an empty filter whose update will not be
//! recorded in the undo history, the confirmation asks the collection's name (D39).
//!
//! The answer `update` is the text of **Update**; a text the form refuses asks the form again, with the reason.

use super::text::{self, documents_text};
use super::types::{DocumentPlace, KeptDocuments, ReplyOutcome, refresh_after, required_place, start_args, text_arg};
use super::write::guard::refused_write;
use super::write::many::{WrittenFilter, count_need, count_of, cut_title, filter_line, filter_of_text, one_line};
use super::write::steps::{MANY_WRITE_TIME_LIMIT_MS, collection_request, write_step};
use super::write::undo_note::{UndoNote, kept_filter, undo_note_of, undo_of};
use super::write::values::{document_value, reply_count};
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::mongosh::parse::value_of;
use crate::aggregate::types::makers_of;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, ask, refuse, run,
};
use datardo_shared::json::{Json, js_number};
use datardo_shared::question::{Field, Question, TextField, TextRule};
use datardo_shared::text_units::js_trim;
use serde_json::json;

fn notified(text: String) -> After {
    After::Notify { level: Level::Success, text, actions: None, details: None, element: None }
}

/// The update read from the text of **Update**: operators or a pipeline; or the message the form shows.
pub type ReadUpdate = Result<Json, String>;

fn is_operators(value: &Json) -> bool {
    document_value(value).is_some_and(|value| !value.is_empty() && value.keys().all(|key| key.starts_with('$')))
}

/// The update of a text, checked as the form checks it before it goes on.
///
/// # Errors
/// The message the form shows.
pub fn update_of_text(source: &str, makers: &mut Makers<'_>) -> ReadUpdate {
    if js_trim(source).is_empty() {
        return Err(text::update_many::EMPTY.to_owned());
    }
    let value = value_of(source, makers).map_err(|error| text::update_many::problem(&error.message))?;
    if let Json::Array(stages) = &value {
        return if !stages.is_empty() && stages.iter().all(is_operators) {
            Ok(value)
        } else {
            Err(text::update_many::PIPELINE.to_owned())
        };
    }
    if is_operators(&value) { Ok(value) } else { Err(text::update_many::OPERATORS.to_owned()) }
}

/// What the form and the plan of an update need: the collection, the filter, its count, and the note on undo.
#[derive(Clone, PartialEq, Debug)]
pub struct UpdateInput {
    /// The collection.
    pub place: DocumentPlace,
    /// The filter.
    pub filter: WrittenFilter,
    /// How many documents match it.
    pub count: f64,
    /// Whether the update will be recorded in the undo history.
    pub note: UndoNote,
    /// What the undo history keeps.
    pub kept: KeptDocuments,
}

/// A text rule that no text keeps: **Continue** stays disabled while nothing matches the filter.
fn nothing_matches() -> TextRule {
    TextRule::Pattern { pattern: "(?!)".to_owned(), message: text::many::match_(0.0) }
}

/// The form **Update many · orders**: the filter, its count, and **Update**; `problem` says why it is asked again.
#[must_use]
pub fn update_form(input: &UpdateInput, typed: &str, problem: Option<&str>) -> Question {
    let mut lines = vec![filter_line(&input.filter), text::many::match_(input.count)];
    lines.extend(problem.map(str::to_owned));
    Question {
        title: text::update_many::form(&input.place.collection),
        text: Some(lines.join("\n")),
        button: text::update_many::CONTINUE.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "update".to_owned(),
            label: text::update_many::FIELD.to_owned(),
            default: Some(typed.to_owned()),
            placeholder: Some(text::update_many::PLACEHOLDER.to_owned()),
            secret: None,
            selection: None,
            rules: Some(if input.count == 0.0 { vec![nothing_matches()] } else { Vec::new() }),
        })],
        element: Some("document.update-many@form".to_owned()),
        about: Some(json!({
            "filter": filter_line(&input.filter),
            "count": js_number(input.count),
            "problem": problem,
        })),
        key: None,
    }
}

/// The danger of the update: the count, or every document of the collection; destructive as D39 says.
#[must_use]
pub fn update_danger(input: &UpdateInput) -> Danger {
    if !input.filter.empty {
        return Danger::Confirm {
            text: text::many::match_(input.count),
            button: text::update_many::button(input.count),
        };
    }
    let question = format!(
        "{}\n{}",
        text::update_many::all(input.count, &input.place.collection),
        text::many::EMPTY_FILTER_DETAIL
    );
    let button = text::update_many::ALL_BUTTON.to_owned();
    if input.note.recorded {
        Danger::Confirm { text: question, button }
    } else {
        Danger::Destructive { text: question, button, name: input.place.collection.clone() }
    }
}

/// The form, then the plan of an update of the documents of `filter`, once they are counted.
#[must_use]
pub fn plan_update(context: &Context, answers: &Answers, input: &UpdateInput) -> Outcome {
    let Some(typed) = answers.get("update").and_then(Json::as_str) else {
        return ask(update_form(input, "", None));
    };
    let update = match update_of_text(typed, &mut makers_of(context)) {
        Ok(update) => update,
        Err(message) => return ask(update_form(input, typed, Some(&message))),
    };
    if input.count == 0.0 {
        return ask(update_form(input, typed, None));
    }
    let request = collection_request(
        &input.place,
        "updateMany",
        vec![Json::Object(input.filter.value.clone()), update],
        MANY_WRITE_TIME_LIMIT_MS,
    );
    let written = one_line(&input.filter.written);
    run(Plan {
        title: cut_title(&text::update_many::title(if written.is_empty() { "{}" } else { &written }, &one_line(typed))),
        steps: vec![write_step(&input.place, request)],
        danger: update_danger(input),
        touches: Some(documents_text(input.count)),
        undo: undo_of(&input.note, &input.kept),
        publishes: true,
        after: vec![
            notified(text::update_many::matched(&input.place.collection, input.count)),
            refresh_after(&input.place),
        ],
    })
}

/// The input of an update once the filter is read and counted; `None` while the count is not known.
///
/// # Errors
/// When a setting of the undo history is not declared.
pub fn update_input(
    context: &Context,
    answers: &Answers,
    place: &DocumentPlace,
    filter: &WrittenFilter,
) -> Decided<Option<UpdateInput>> {
    let Some(count) = count_of(answers) else {
        return Ok(None);
    };
    let kept = kept_filter(place, Json::Object(filter.value.clone()), count);
    let note = undo_note_of(place, &context.state.settings, &kept)?;
    Ok(Some(UpdateInput { place: place.clone(), filter: filter.clone(), count, note, kept }))
}

/// Counts the documents matching the filter of the query bar, asks the update, and updates them.
///
/// # Errors
/// When the feature is started on no collection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.update-many/read-only", "document.update-many/view") {
        return Ok(refused);
    }
    let source = text_arg(&start_args(answers), "filter").unwrap_or_default().to_owned();
    let Ok(filter) = filter_of_text(&source, &mut makers_of(context)) else {
        return Ok(refuse("document.update-many/invalid-filter", text::many::INVALID_FILTER));
    };
    Ok(match update_input(context, answers, &place, &filter)? {
        None => count_need(&place, &filter, context.now),
        Some(input) => plan_update(context, answers, &input),
    })
}

/// What follows, from the reply of `updateMany`: how many documents matched and how many were modified.
///
/// # Errors
/// When the feature is started on no collection.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<ReplyOutcome> {
    let place = required_place(context, answers)?;
    let reply = replies.first();
    let notice = text::update_many::updated(
        &place.collection,
        reply_count(reply, "matchedCount"),
        reply_count(reply, "modifiedCount"),
    );
    Ok(ReplyOutcome::After { after: vec![notified(notice), refresh_after(&place)] })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.update-many", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{
        ContextOptions, NOW, assert_json, assert_match, context_on, local, on_orders, outcome, plan_of, production,
        question_of, recorded, refusal_of, sent_arguments, started, step_texts,
    };

    const RECORDED_LINE: &str = "It can be undone from the Undo history.";
    const OFF_LINE: &str = "The undo history is off for this connection: this can't be undone.";
    const OVER_LINE: &str = "This can't be undone: the undo history keeps operations of up to 10,000 documents.";
    const EMPTY_DETAIL: &str = "The filter is empty, so every document of the collection is affected.";
    const ARCHIVE: &str = "{ $set: { status: \"archived\" } }";

    fn orders_with(settings: Json) -> Context {
        context_on(
            "document.update-many",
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
        on_orders("document.update-many")
    }

    /// The answers of an update of the documents of `filter`, `count` of them, with `update` typed in the form.
    fn updating(filter: &str, count: Json, update: Option<&str>) -> Answers {
        let mut more = json!({ "count": count });
        if let Some(update) = update {
            more["update"] = json!(update);
        }
        started(json!({ "filter": filter }), more)
    }

    mod document_update_many {
        use super::*;

        #[test]
        fn counts_the_documents_of_the_filter_exactly_before_the_form_opens() {
            assert_json(
                &outcome(plan(&orders(), &started(json!({ "filter": "{ status: \"new\" }" }), json!({})))),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "count",
                        "read": "query.count",
                        "args": {
                            "connection": local().saved.id,
                            "database": "shop",
                            "collection": "orders",
                            "filter": "{ status: \"new\" }",
                            "at": js_number(NOW),
                            "kind": "collection",
                            "exact": true,
                        },
                    },
                }),
            );
        }

        #[test]
        fn says_12_documents_match_the_filter_in_the_form_update_many_orders() {
            let form = question_of(plan(&orders(), &updating("{ status: \"new\" }", json!(12), None)));
            assert_eq!(form["title"], json!("Update many · orders"));
            assert_eq!(form["text"], json!("{ status: \"new\" }\n12 documents match the filter."));
            assert_eq!(form["button"], json!("Continue"));
            assert_match(&form["fields"][0], &json!({ "key": "update", "label": "Update", "rules": [] }));
        }

        #[test]
        fn confirms_updatemany_with_update_12_documents_then_says_updated_orders_m_matched_k_modified() {
            let plan =
                plan_of(plan(&orders(), &updating("{ status: \"new\" }", json!({ "count": 12 }), Some(ARCHIVE))));
            assert_eq!(
                step_texts(&plan),
                ["db.orders.updateMany({ status: \"new\" }, { $set: { status: \"archived\" } })"]
            );
            assert_eq!(
                plan["danger"],
                json!({ "kind": "confirm", "text": "12 documents match the filter.", "button": "Update 12 documents" })
            );
            assert_eq!(plan["title"], json!("Update many { status: \"new\" } with { $set: { status: \"archived\" } }"));
            assert_match(
                &plan["undo"],
                &json!({ "keeps": { "kind": "filter", "filter": { "status": "new" }, "count": 12 } }),
            );
            let answers = updating("{ status: \"new\" }", json!(12), Some(ARCHIVE));
            assert_json(
                &outcome(after_replies(&orders(), &answers, &[recorded("updateMany")])),
                &json!({
                    "kind": "after",
                    "after": [
                        { "kind": "notify", "level": "success", "text": "Updated orders: 2 matched, 2 modified." },
                        { "kind": "refresh", "connection": local().saved.id },
                    ],
                }),
            );
        }

        #[test]
        fn applies_set_total_add_a_b_as_an_update_pipeline() {
            let pipeline = "[ { $set: { total: { $add: [\"$a\", \"$b\"] } } } ]";
            let plan = plan_of(plan(&orders(), &updating("{ status: \"new\" }", json!(12), Some(pipeline))));
            assert_eq!(sent_arguments(&plan)[1], json!([{ "$set": { "total": { "$add": ["$a", "$b"] } } }]));
        }

        #[test]
        fn asks_the_form_again_with_the_reason_for_a_plain_document_and_writes_nothing() {
            let form = question_of(plan(
                &orders(),
                &updating("{ status: \"new\" }", json!(12), Some("{ status: \"archived\" }")),
            ));
            assert_eq!(
                form["text"].as_str().unwrap_or_default().split('\n').next_back(),
                Some(
                    "Update: use update operators like { $set: { field: \"value\" } } (a plain document would replace whole documents)"
                )
            );
            assert_match(&form["fields"][0], &json!({ "default": "{ status: \"archived\" }" }));
            let again = question_of(plan(&orders(), &updating("{}", json!(12), Some("[ { a: 1 } ]"))));
            assert!(
                again["text"]
                    .as_str()
                    .unwrap_or_default()
                    .ends_with("Update: a pipeline is a list of stages like { $set: { … } }")
            );
        }

        #[test]
        fn asks_update_all_1_204_documents_of_orders_with_no_field_to_type_when_the_undo_history_keeps_it() {
            let plan = plan_of(plan(&orders(), &updating("{}", json!(1_204), Some(ARCHIVE))));
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "confirm",
                    "text": format!("Update all 1,204 documents of orders?\n{EMPTY_DETAIL}"),
                    "button": "Update all",
                })
            );
            assert!(plan["undo"].get("keeps").is_some());
            assert_eq!(RECORDED_LINE, "It can be undone from the Undo history.");
        }

        #[test]
        fn asks_type_orders_to_confirm_with_an_empty_filter_and_the_undo_history_off_a_blank_filter_being() {
            for filter in ["", "  ", "{}", "{ }"] {
                let plan = plan_of(plan(&undo_off(), &updating(filter, json!(1_204), Some(ARCHIVE))));
                assert_eq!(
                    plan["danger"],
                    json!({
                        "kind": "destructive",
                        "text": format!("Update all 1,204 documents of orders?\n{EMPTY_DETAIL}"),
                        "button": "Update all",
                        "name": "orders",
                    })
                );
                assert_eq!(plan["undo"], json!({ "cannot": OFF_LINE }));
                assert_eq!(sent_arguments(&plan)[0], json!({}));
            }
        }

        #[test]
        fn asks_type_orders_to_confirm_too_with_the_limit_at_1_000_and_1_204_documents() {
            let plan = plan_of(plan(&limited(), &updating("", json!(1_204), Some(ARCHIVE))));
            assert_match(&plan["danger"], &json!({ "kind": "destructive", "name": "orders" }));
            assert_eq!(
                plan["undo"],
                json!({ "cannot": "This can't be undone: the undo history keeps operations of up to 1,000 documents." })
            );
        }

        #[test]
        fn has_no_field_to_type_for_id_exists_true_with_the_undo_history_off_the_filter_is_not_empty() {
            let plan = plan_of(plan(&undo_off(), &updating("{ _id: { $exists: true } }", json!(1_204), Some(ARCHIVE))));
            assert_eq!(
                plan["danger"],
                json!({ "kind": "confirm", "text": "1,204 documents match the filter.", "button": "Update 1,204 documents" })
            );
        }

        #[test]
        fn keeps_continue_disabled_with_no_matching_document_and_writes_nothing() {
            let form = question_of(plan(&orders(), &updating("{ status: \"gone\" }", json!(0), Some(ARCHIVE))));
            assert_eq!(form["text"], json!("{ status: \"gone\" }\nNo documents match the filter."));
            assert_match(
                &form["fields"][0],
                &json!({ "rules": [{ "kind": "pattern", "pattern": "(?!)", "message": "No documents match the filter." }] }),
            );
        }

        #[test]
        fn says_the_undo_history_is_off_with_no_field_to_type_for_status_new() {
            let plan = plan_of(plan(&undo_off(), &updating("{ status: \"new\" }", json!(12), Some(ARCHIVE))));
            assert_match(&plan["danger"], &json!({ "kind": "confirm" }));
            assert_eq!(plan["undo"], json!({ "cannot": OFF_LINE }));
        }

        #[test]
        fn cannot_be_undone_above_10_000_documents_and_still_updates() {
            let plan = plan_of(plan(&orders(), &updating("{ status: \"new\" }", json!(10_001), Some(ARCHIVE))));
            assert_eq!(plan["undo"], json!({ "cannot": OVER_LINE }));
            assert_eq!(plan["steps"].as_array().map(Vec::len), Some(1));
        }

        #[test]
        fn is_refused_on_a_view_on_a_read_only_connection_and_for_a_filter_that_is_not_a_document() {
            assert_eq!(
                refusal_of(plan(&orders(), &started(json!({ "filter": "{}", "view": true }), json!({}))))["code"],
                json!("document.update-many/view")
            );
            let read_only = context_on(
                "document.update-many",
                ContextOptions {
                    collection: Some("orders"),
                    connection: Some(production()),
                    ..ContextOptions::default()
                },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &started(json!({ "filter": "{}" }), json!({})))),
                json!({ "code": "document.update-many/read-only", "message": "The connection Production is read-only." })
            );
            assert_eq!(
                refusal_of(plan(&orders(), &started(json!({ "filter": "{ status: " }), json!({}))))["code"],
                json!("document.update-many/invalid-filter")
            );
        }

        #[test]
        fn publishes_each_modified_document() {
            let plan = plan_of(plan(&orders(), &updating("{ status: \"new\" }", json!(12), Some(ARCHIVE))));
            assert_eq!(plan["publishes"], json!(true));
        }

        #[test]
        fn says_updated_orders_12_matched_with_the_count_confirmed_modified_comes_from_the_reply_q58() {
            let answers = started(
                json!({ "filter": "{ status: \"new\" }" }),
                json!({ "count": 12, "update": "{ $set: { status: \"paid\" } }" }),
            );
            assert_eq!(
                plan_of(plan(&orders(), &answers))["after"][0],
                json!({ "kind": "notify", "level": "success", "text": "Updated orders: 12 matched." })
            );
        }

        #[test]
        fn carries_the_filter_the_count_and_the_problem_for_the_form_the_window_draws() {
            let answers = started(json!({ "filter": "{ status: \"new\" }" }), json!({ "count": 12 }));
            let form = question_of(plan(&orders(), &answers));
            assert_eq!(form["element"], json!("document.update-many@form"));
            assert_eq!(form["about"], json!({ "filter": "{ status: \"new\" }", "count": 12, "problem": null }));
        }
    }
}
