//! Ported from `src/features/document/inline-edit.ts`
//! Feature: document.inline-edit. Changes one value of one document from its cell or from the inspector's tree, in
//! mongosh syntax: `db.orders.updateOne({ _id: ObjectId("…"), qty: 3 }, { $set: { qty: 5 } })`. The filter carries the
//! value just read (`document.read`, the top-level field only), so that the write applies only if it is still there; a
//! field that was missing is `{ qty: { $exists: false } }`. A number typed as digits alone keeps the type the value had
//! (`document.keep-numeric-types`).
//!
//! Started with `{ id, path, value }`: the `_id`, the field path with the positions of arrays (`items.2.qty`), and the
//! value as the table showed it, as canonical Extended JSON; `value` is absent, with `missing: true`, for an empty
//! cell. The answer `value` is the text of the editor, or `args.text` when the window's editor over the cell sends it;
//! a text that does not parse asks again with the reader's message in place of the hint, and nothing is sent.

use super::keep_numeric_types::{edited_value_of, with_kept_types};
use super::read::{read_args, read_document, top_field};
use super::text;
use super::types::{ReplyOutcome, refresh_after, required_arg, required_place, start_args, text_arg};
use super::write::guard::refused_write;
use super::write::steps::{ONE_WRITE_TIME_LIMIT_MS, collection_request, write_step};
use super::write::undo_note::{UndoNote, kept_ids, undo_note_of, undo_of};
use super::write::values::{is_same_value, one_line_text, pretty_text, reply_count, value_at_path};
use crate::aggregate::types::makers_of;
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, Failure, NO_DANGER, OperationFeature, Outcome, Plan, ask, need_read, refuse, run,
};
use datardo_shared::ids::RefusalCode;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::question::{Field, Question, TextField};
use serde_json::json;

/// The cell edited: the document's `_id`, the field path, and the value the table showed (`None` when missing).
#[derive(Clone, PartialEq, Debug)]
pub struct EditedCell {
    /// The `_id` of the document.
    pub id: Json,
    /// The field path, with the positions of arrays.
    pub path: String,
    /// The value the table showed; `None` for an empty cell.
    pub shown: Option<Json>,
}

/// The cell a feature was started on.
///
/// # Errors
/// When the feature is started without `path` or `id`.
pub fn edited_cell(context: &Context, answers: &Answers) -> Decided<EditedCell> {
    let args = start_args(answers);
    let path = text_arg(&args, "path")
        .ok_or_else(|| Failure::new("document.inline-edit is started with the path of a field."))?
        .to_owned();
    let shown = if args.get("missing") == Some(&Json::Bool(true)) { None } else { args.get("value").cloned() };
    Ok(EditedCell { id: required_arg(context, answers, "id")?, path, shown })
}

/// Whether a field path is `_id` or inside it, which cannot be changed.
#[must_use]
pub fn is_id_path(path: &str) -> bool {
    path == "_id" || path.starts_with("_id.")
}

/// The editor over the cell: the value in mongosh syntax, and the hint, or the reader's message when it is asked
/// again.
#[must_use]
pub fn editor_question(cell: &EditedCell, note: &UndoNote, typed: Option<&str>, problem: Option<&str>) -> Question {
    let mut lines = vec![problem.unwrap_or(text::inline_edit::HINT)];
    if !note.recorded {
        lines.push(&note.line);
    }
    let default = match typed {
        Some(typed) => typed.to_owned(),
        None => cell.shown.as_ref().map_or_else(String::new, pretty_text),
    };
    Question {
        title: text::inline_edit::title(&cell.path, &one_line_text(&cell.id)),
        text: Some(lines.join("\n")),
        button: text::inline_edit::BUTTON.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "value".to_owned(),
            label: cell.path.clone(),
            default: Some(default),
            placeholder: None,
            secret: None,
            selection: None,
            rules: None,
        })],
        element: None,
        about: None,
        key: None,
    }
}

/// The filter that applies the write only while the value is still the one just read.
#[must_use]
pub fn guarded_filter(cell: &EditedCell, stored: Option<&Json>) -> Json {
    let mut filter = JsonObject::new();
    filter.insert("_id".to_owned(), cell.id.clone());
    let guard = match stored {
        None => json!({ "$exists": false }),
        Some(stored) if stored.as_object().is_some_and(|record| record.contains_key("$regularExpression")) => {
            json!({ "$eq": stored })
        }
        Some(stored) => stored.clone(),
    };
    filter.insert(cell.path.clone(), guard);
    Json::Object(filter)
}

/// Confirm when the value in the database is no longer the one the table showed; none otherwise.
#[must_use]
pub fn edit_danger(cell: &EditedCell, stored: Option<&Json>) -> Danger {
    if is_same_value(stored, cell.shown.as_ref()) || (stored.is_none() && cell.shown.is_none()) {
        return NO_DANGER;
    }
    let question = match stored {
        None => text::inline_edit::removed(&cell.path),
        Some(stored) => text::inline_edit::changed(&cell.path, &one_line_text(stored)),
    };
    Danger::Confirm { text: question, button: text::inline_edit::OVERWRITE.to_owned() }
}

/// Asks the new value, reads the field as it is now, and writes the value with the filter that guards it.
///
/// # Errors
/// When the feature is started on no collection, or without `id` or `path`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.inline-edit/read-only", "document.inline-edit/view") {
        return Ok(refused);
    }
    let cell = edited_cell(context, answers)?;
    if is_id_path(&cell.path) {
        return Ok(refuse("document.inline-edit/id", text::inline_edit::ID));
    }
    let kept = kept_ids(&place, vec![cell.id.clone()], 1.0);
    let note = undo_note_of(&place, &context.state.settings, &kept)?;
    let typed = match answers.get("value") {
        Some(value) if !value.is_null() => value.as_str().map(str::to_owned),
        _ => text_arg(&start_args(answers), "text").map(str::to_owned),
    };
    let Some(typed) = typed else {
        return Ok(ask(editor_question(&cell, &note, None, None)));
    };
    let edited = match edited_value_of(&typed, makers_of(context)) {
        Ok(edited) => edited,
        Err(message) => return Ok(ask(editor_question(&cell, &note, Some(&typed), Some(&message)))),
    };
    if !answers.contains_key("current") {
        return Ok(need_read("current", "document.read", read_args(&place, &cell.id, Some(top_field(&cell.path)))));
    }
    let Some(current) = read_document(answers, "current") else {
        return Ok(refuse("document.inline-edit/not-found", text::refusals::NOT_FOUND));
    };
    let current = Json::Object(current.clone());
    let segments: Vec<&str> = cell.path.split('.').collect();
    let stored = value_at_path(&current, &segments);
    let mut set = JsonObject::new();
    set.insert(cell.path.clone(), with_kept_types(&edited, stored));
    let request = collection_request(
        &place,
        "updateOne",
        vec![guarded_filter(&cell, stored), json!({ "$set": set })],
        ONE_WRITE_TIME_LIMIT_MS,
    );
    Ok(run(Plan {
        title: text::inline_edit::title(&cell.path, &one_line_text(&cell.id)),
        steps: vec![write_step(&place, request)],
        danger: edit_danger(&cell, stored),
        touches: None,
        undo: undo_of(&note, &kept),
        publishes: true,
        after: vec![refresh_after(&place)],
    }))
}

/// What follows, from the reply of `updateOne`: a refusal when the guarded filter matched nothing.
///
/// # Errors
/// When the feature is started on no collection, or without `id` or `path`.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<ReplyOutcome> {
    let place = required_place(context, answers)?;
    let cell = edited_cell(context, answers)?;
    if reply_count(replies.first(), "matchedCount") == 0.0 {
        return Ok(ReplyOutcome::Refuse {
            code: RefusalCode::from("document.inline-edit/changed-again"),
            message: text::inline_edit::changed_again(&cell.path),
        });
    }
    Ok(ReplyOutcome::After { after: vec![refresh_after(&place)] })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.inline-edit", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::read::document_of_reply;
    use crate::document::testing::{
        ContextOptions, assert_json, assert_match, context, context_on, double, int, local, long, on_orders, outcome,
        plan_of, production, question_of, recorded, refusal_of, sent_arguments, started, step_texts,
    };

    fn stored() -> Json {
        document_of_reply(Some(&recorded("find-types")))
    }

    /// The answers of an edit of `path`, shown as `value`, typed as `typed`, read back as `current`.
    fn edit(path: &str, value: Option<Json>, typed: &str, current: Json) -> Answers {
        let args = match value {
            None => json!({ "id": int(7), "path": path, "missing": true }),
            Some(value) => json!({ "id": int(7), "path": path, "value": value }),
        };
        started(args, json!({ "value": typed, "current": current }))
    }

    fn orders() -> Context {
        on_orders("document.inline-edit")
    }

    mod document_inline_edit {
        use super::*;

        #[test]
        fn runs_updateone_with_the_value_just_read_in_the_filter_and_the_new_value_in_set() {
            let plan = plan_of(plan(&orders(), &edit("qty", Some(int(3)), "5", stored())));
            assert_eq!(step_texts(&plan), ["db.orders.updateOne({ _id: 7, qty: 3 }, { $set: { qty: 5 } })"]);
            assert_eq!(plan["danger"], json!({ "kind": "none" }));
            assert_eq!(plan["publishes"], json!(true));
        }

        #[test]
        fn keeps_a_double_a_double_and_a_long_a_long_and_makes_an_int32_a_long_for_numberlong_8() {
            let sent = |answers: Answers| sent_arguments(&plan_of(plan(&orders(), &answers)))[1].clone();
            assert_eq!(
                sent(edit("price", Some(double("5.5")), "6", stored())),
                json!({ "$set": { "price": double("6.0") } })
            );
            assert_eq!(
                sent(edit("big", Some(long("9007199254740993")), "7", stored())),
                json!({ "$set": { "big": long("7") } })
            );
            assert_eq!(
                sent(edit("qty", Some(int(3)), "NumberLong(8)", stored())),
                json!({ "$set": { "qty": long("8") } })
            );
        }

        #[test]
        fn keeps_the_types_once_written_the_recorded_document_after_the_edits_has_a_double_a_long_and_the_other_items()
        {
            let after = document_of_reply(Some(&recorded("find-after-edit")));
            assert_eq!(after["price"], double("6.0"));
            assert_eq!(after["big"], long("7"));
            assert_eq!(after["items"], json!([{ "qty": int(1) }, { "qty": int(2) }, { "qty": int(30) }]));
        }

        #[test]
        fn adds_a_missing_field_to_that_document_only_with_qty_exists_false_in_the_filter() {
            let plan = plan_of(plan(&orders(), &edit("qty", None, "5", json!({ "_id": int(7) }))));
            assert_eq!(sent_arguments(&plan)[0], json!({ "_id": int(7), "qty": { "$exists": false } }));
            assert_eq!(plan["danger"], json!({ "kind": "none" }));
        }

        #[test]
        fn sets_items_2_qty_for_the_third_element_leaving_the_other_elements_as_they_were() {
            let plan = plan_of(plan(&orders(), &edit("items.2.qty", Some(int(3)), "30", stored())));
            assert_eq!(
                step_texts(&plan),
                ["db.orders.updateOne({ _id: 7, \"items.2.qty\": 3 }, { $set: { \"items.2.qty\": 30 } })"]
            );
        }

        #[test]
        fn asks_again_with_the_reader_s_message_and_sends_nothing_when_the_text_does_not_parse() {
            let question = question_of(plan(&orders(), &edit("qty", Some(int(3)), "{ qty: ", stored())));
            assert!(question["text"].as_str().unwrap_or_default().starts_with("JSON5: invalid end of input"));
            assert_match(&question["fields"][0], &json!({ "key": "value", "default": "{ qty: " }));
        }

        #[test]
        fn opens_the_editor_with_the_value_as_shown_and_the_hint_and_adds_the_undo_line_when_the_undo_history_is_off() {
            let args = json!({ "id": int(7), "path": "qty", "value": int(3) });
            let first = question_of(plan(&orders(), &started(args.clone(), json!({}))));
            assert_eq!(first["text"], json!("Enter to save · Shift+Enter new line · Esc to cancel"));
            assert_match(&first["fields"][0], &json!({ "default": "3" }));
            let off = context_on(
                "document.inline-edit",
                ContextOptions {
                    collection: Some("orders"),
                    settings: Some(json!({ "datardo.undo.enabled": false })),
                    ..ContextOptions::default()
                },
            );
            let second = question_of(plan(&off, &started(args, json!({}))));
            assert_eq!(
                second["text"],
                json!(
                    "Enter to save · Shift+Enter new line · Esc to cancel\nThe undo history is off for this connection: this can't be undone."
                )
            );
        }

        #[test]
        fn asks_overwrite_when_another_client_changed_the_value_after_the_table_was_loaded() {
            let mut current = stored();
            current["qty"] = int(9);
            let plan = plan_of(plan(&orders(), &edit("qty", Some(int(3)), "5", current)));
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "confirm",
                    "text": "qty was changed to 9 in the database after it was loaded. Overwrite it?",
                    "button": "Overwrite",
                })
            );
            assert_eq!(sent_arguments(&plan)[0], json!({ "_id": int(7), "qty": int(9) }));
        }

        #[test]
        fn asks_overwrite_when_the_value_was_removed_after_the_table_was_loaded() {
            let plan = plan_of(plan(&orders(), &edit("qty", Some(int(3)), "5", json!({ "_id": int(7) }))));
            assert_match(
                &plan["danger"],
                &json!({ "text": "qty was removed in the database after it was loaded. Overwrite it?" }),
            );
        }

        #[test]
        fn refuses_id_and_its_sub_fields_a_view_and_a_read_only_connection_before_asking_anything() {
            let refused = |context: &Context, args: Json| refusal_of(plan(context, &started(args, json!({}))));
            assert_eq!(
                refused(&orders(), json!({ "id": int(7), "path": "_id", "value": int(7) }))["code"],
                json!("document.inline-edit/id")
            );
            assert_eq!(
                refused(&orders(), json!({ "id": int(7), "path": "_id.a", "value": int(7) }))["code"],
                json!("document.inline-edit/id")
            );
            assert_eq!(
                refused(&orders(), json!({ "id": int(7), "path": "qty", "value": int(3), "view": true })),
                json!({ "code": "document.inline-edit/view", "message": "Views are read-only." })
            );
            let read_only = context_on(
                "document.inline-edit",
                ContextOptions {
                    collection: Some("orders"),
                    connection: Some(production()),
                    ..ContextOptions::default()
                },
            );
            assert_eq!(
                refused(&read_only, json!({ "id": int(7), "path": "qty", "value": int(3) })),
                json!({ "code": "document.inline-edit/read-only", "message": "The connection Production is read-only." })
            );
        }

        #[test]
        fn says_the_document_is_not_found_when_it_was_deleted() {
            assert_eq!(
                refusal_of(plan(&orders(), &edit("qty", Some(int(3)), "5", Json::Null))),
                json!({
                    "code": "document.inline-edit/not-found",
                    "message": "Document not found: it may have been deleted.",
                })
            );
        }

        #[test]
        fn is_in_the_undo_history_as_edit_qty_of_7_keeping_the_document_by_its_id() {
            let plan = plan_of(plan(&orders(), &edit("qty", Some(int(3)), "5", stored())));
            assert_eq!(plan["title"], json!("Edit qty of 7"));
            assert_match(&plan["undo"], &json!({ "keeps": { "kind": "ids", "ids": [int(7)], "count": 1 } }));
        }

        #[test]
        fn reads_the_top_level_field_of_the_path_only_before_writing() {
            let answers =
                started(json!({ "id": int(7), "path": "items.2.qty", "value": int(3) }), json!({ "value": "30" }));
            assert_match(
                &outcome(plan(&orders(), &answers)),
                &json!({ "kind": "read", "need": { "read": "document.read", "args": { "id": int(7), "field": "items" } } }),
            );
        }

        #[test]
        fn says_the_value_changed_again_when_the_guarded_update_matched_nothing() {
            let answers = edit("qty", Some(int(3)), "5", stored());
            assert_json(
                &outcome(after_replies(&orders(), &answers, &[recorded("updateOne-changed-again")])),
                &json!({
                    "kind": "refuse",
                    "code": "document.inline-edit/changed-again",
                    "message": "qty changed again in the database: refresh and retry.",
                }),
            );
            assert_json(
                &outcome(after_replies(&orders(), &answers, &[recorded("updateOne")])),
                &json!({ "kind": "after", "after": [{ "kind": "refresh", "connection": local().saved.id }] }),
            );
        }

        #[test]
        fn takes_the_text_the_window_sends_with_the_start_as_the_value_typed() {
            let answers = started(
                json!({ "id": int(7), "path": "qty", "value": int(3), "text": "5" }),
                json!({ "current": { "_id": int(7), "qty": int(3) } }),
            );
            let plan = plan_of(plan(&context("document.inline-edit"), &answers));
            assert_eq!(
                plan["steps"][0]["text"],
                json!("db.people.updateOne({ _id: 7, qty: 3 }, { $set: { qty: 5 } })")
            );
        }
    }
}
