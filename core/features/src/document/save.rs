//! Ported from `src/features/document/save.ts`
//! Feature: document.save. Replaces the document in MongoDB with the text of its document tab:
//! `db.orders.replaceOne({ _id: ObjectId("…") }, { … })`. The document is read again first (`document.read`) and
//! compared byte for byte with the one the tab loaded: changed meanwhile asks **Overwrite**, deleted meanwhile asks
//! **Insert again**, which inserts it with the same `_id`. A number typed as digits alone keeps the type it had in the
//! document as it was opened (`document.keep-numeric-types`). The connection is read as it is when the save is asked
//! (D14).
//!
//! Started on a document tab (`args.tab`, or the active tab): its `_id` (`idJson`), and the text and the document as
//! loaded of its draft. The window may send them instead, as `{ id, text, original }`, the document as canonical
//! Extended JSON.

use super::keep_numeric_types::{edited_value_of, with_kept_types};
use super::read::{read_args, read_document};
use super::text;
use super::types::{DocumentPlace, JsonRecord, refresh_after, required_place, start_args, tab_of, text_arg};
use super::write::guard::refused_write;
use super::write::steps::{ONE_WRITE_TIME_LIMIT_MS, collection_request, id_filter, write_step};
use super::write::undo_note::{kept_ids, kept_inserted, undo_note_of, undo_of};
use super::write::values::{is_document_value, is_same_value, one_line_text, without_id};
use crate::aggregate::mongosh::parse::js_ordered;
use crate::aggregate::types::makers_of;
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, Failure, NO_DANGER, OperationFeature, Outcome, Plan, need_read, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::state::tabs::TabShows;

/// What a save works on: the `_id` of the tab's document, the text of its editor, and the document as loaded.
#[derive(Clone, PartialEq, Debug)]
pub struct SavedTab {
    /// The `_id` of the document.
    pub id: Json,
    /// The text of the editor.
    pub text: String,
    /// The document as loaded, when it is known.
    pub original: Option<Json>,
}

fn json_of(source: Option<&str>) -> Option<Json> {
    // A draft whose document as loaded is not JSON is saved without the comparison: it is known as unknown.
    serde_json::from_str(source?).ok()
}

/// A value of the arguments, unless it is absent or `null` (`??`).
fn present<'a>(args: &'a JsonRecord, name: &str) -> Option<&'a Json> {
    args.get(name).filter(|value| !value.is_null())
}

/// The document tab a save was started on, from the arguments or the tab and its draft.
///
/// # Errors
/// When the feature is started on no document tab and without `id` and `text`.
pub fn saved_tab(context: &Context, answers: &Answers) -> Decided<SavedTab> {
    let args = start_args(answers);
    let tab = tab_of(context, answers);
    let id_json = tab.and_then(|tab| match &tab.shows {
        TabShows::Document { id_json, .. } => id_json.as_deref(),
        _ => None,
    });
    let draft = tab.and_then(|tab| tab.draft.as_ref());
    let id = present(&args, "id").cloned().or_else(|| json_of(id_json));
    let source = text_arg(&args, "text").map(str::to_owned).or_else(|| draft.map(|draft| draft.text.clone()));
    let (Some(id), Some(text)) = (id, source) else {
        return Err(Failure::new(format!("{} is started on a document tab.", context.feature)));
    };
    let original =
        present(&args, "original").cloned().or_else(|| json_of(draft.and_then(|draft| draft.original.as_deref())));
    Ok(SavedTab { id, text, original })
}

/// The document of a text to save, or the refusal of the save.
pub type SavedDocument = Result<JsonRecord, Box<Outcome>>;

/// The document of the text, with its numbers restored against the document as loaded; or the refusal of the save.
///
/// # Errors
/// The refusal of the save, when the text is not a document or names another `_id`.
pub fn saved_document(context: &Context, saved: &SavedTab) -> SavedDocument {
    let edited = edited_value_of(&saved.text, makers_of(context))
        .map_err(|message| Box::new(refuse("document.save/invalid", text::refusals::invalid_document(&message))))?;
    if !is_document_value(&edited.value) {
        return Err(Box::new(refuse("document.save/not-a-document", text::refusals::NOT_A_DOCUMENT)));
    }
    let Json::Object(document) = with_kept_types(&edited, saved.original.as_ref()) else {
        return Err(Box::new(refuse("document.save/not-a-document", text::refusals::NOT_A_DOCUMENT)));
    };
    if let Some(id) = document.get("_id")
        && !is_same_value(Some(id), Some(&saved.id))
    {
        return Err(Box::new(refuse("document.save/id", text::save::ID)));
    }
    Ok(document)
}

/// Confirm when the document changed in the database after the tab loaded it; none when it is still as loaded.
#[must_use]
pub fn save_danger(saved: &SavedTab, current: &JsonRecord) -> Danger {
    match &saved.original {
        Some(original) if !is_same_value(Some(&Json::Object(current.clone())), Some(original)) => Danger::Confirm {
            text: format!("{}\n{}", text::save::CHANGED, text::save::CHANGED_DETAIL),
            button: text::save::OVERWRITE.to_owned(),
        },
        _ => NO_DANGER,
    }
}

fn insert_again_plan(
    context: &Context,
    place: &DocumentPlace,
    saved: &SavedTab,
    document: &JsonRecord,
) -> Decided<Outcome> {
    let kept = kept_inserted(place, vec![saved.id.clone()], 1.0);
    let mut inserted = JsonRecord::new();
    inserted.insert("_id".to_owned(), saved.id.clone());
    inserted.extend(without_id(document));
    // An object written `{ _id, ...fields }` lists the keys that are array indexes first, as JavaScript does.
    let inserted = js_ordered(inserted);
    let request = collection_request(place, "insertOne", vec![Json::Object(inserted)], ONE_WRITE_TIME_LIMIT_MS);
    Ok(run(Plan {
        title: text::save::title(&one_line_text(&saved.id)),
        steps: vec![write_step(place, request)],
        danger: Danger::Confirm { text: text::save::DELETED.to_owned(), button: text::save::INSERT_AGAIN.to_owned() },
        touches: None,
        undo: undo_of(&undo_note_of(place, &context.state.settings, &kept)?, &kept),
        publishes: true,
        after: vec![refresh_after(place)],
    }))
}

/// Reads the document as it is now, then replaces it with the text of the tab, or inserts it again.
///
/// # Errors
/// When the feature is started on no collection, or on no document tab.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.save/read-only", "document.save/view") {
        return Ok(refused);
    }
    let saved = saved_tab(context, answers)?;
    let document = match saved_document(context, &saved) {
        Ok(document) => document,
        Err(refusal) => return Ok(*refusal),
    };
    if !answers.contains_key("current") {
        return Ok(need_read("current", "document.read", read_args(&place, &saved.id, None)));
    }
    let Some(current) = read_document(answers, "current") else {
        return insert_again_plan(context, &place, &saved, &document);
    };
    let kept = kept_ids(&place, vec![saved.id.clone()], 1.0);
    let danger = save_danger(&saved, current);
    let request = collection_request(
        &place,
        "replaceOne",
        vec![id_filter(&saved.id), Json::Object(document)],
        ONE_WRITE_TIME_LIMIT_MS,
    );
    Ok(run(Plan {
        title: text::save::title(&one_line_text(&saved.id)),
        steps: vec![write_step(&place, request)],
        danger,
        touches: None,
        undo: undo_of(&undo_note_of(&place, &context.state.settings, &kept)?, &kept),
        publishes: true,
        after: vec![refresh_after(&place)],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.save", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::from_json;
    use crate::document::testing::{
        ContextOptions, assert_match, context_on, double, int, local, long, object_id, on_orders, outcome, plan_of,
        production, refusal_of, sent_arguments, started, step_texts,
    };
    use crate::js_like::json_text;
    use datardo_shared::ids::TabId;
    use serde_json::json;
    use std::sync::Arc;

    fn id() -> Json {
        object_id("65f1c0de9a7b4e00012f3a2c")
    }

    fn original() -> Json {
        json!({ "_id": id(), "status": "new", "qty": int(3), "price": double("5.5"), "big": long("7") })
    }

    fn saving_as(text: &str, current: Json) -> Answers {
        started(json!({ "id": id(), "text": text, "original": original() }), json!({ "current": current }))
    }

    fn saving(text: &str) -> Answers {
        saving_as(text, original())
    }

    fn orders() -> Context {
        on_orders("document.save")
    }

    mod document_save {
        use super::*;

        #[test]
        fn runs_replaceone_with_the_whole_document_when_status_is_changed_to_paid() {
            let text = "{ _id: ObjectId(\"65f1c0de9a7b4e00012f3a2c\"), status: \"paid\", qty: 3, price: 5.5, big: NumberLong(7) }";
            let plan = plan_of(plan(&orders(), &saving(text)));
            assert_eq!(
                step_texts(&plan),
                [
                    "db.orders.replaceOne({ _id: ObjectId(\"65f1c0de9a7b4e00012f3a2c\") }, { _id: ObjectId(\"65f1c0de9a7b4e00012f3a2c\"), status: \"paid\", qty: 3, price: 5.5, big: Long(\"7\") })"
                ]
            );
            assert_eq!(plan["danger"], json!({ "kind": "none" }));
            assert_eq!(plan["after"], json!([{ "kind": "refresh", "connection": local().saved.id }]));
        }

        #[test]
        fn keeps_a_long_and_a_double_whose_numbers_change_forces_a_long_with_numberlong_accepts_objectid_and_isodate() {
            let text = "{ status: \"new\", qty: NumberLong(4), price: 6, big: 8, at: ISODate(\"2024-01-01\"), ref: ObjectId(\"65f1c0de9a7b4e00012f3a2d\") }";
            assert_eq!(
                sent_arguments(&plan_of(plan(&orders(), &saving(text))))[1],
                json!({
                    "status": "new",
                    "qty": long("4"),
                    "price": double("6.0"),
                    "big": long("8"),
                    "at": { "$date": { "$numberLong": "1704067200000" } },
                    "ref": object_id("65f1c0de9a7b4e00012f3a2d"),
                })
            );
        }

        #[test]
        fn keeps_the_id_when_it_is_removed_from_the_text_and_refuses_a_changed_one() {
            let kept = plan_of(plan(&orders(), &saving("{ status: \"paid\" }")));
            assert_eq!(sent_arguments(&kept), json!([{ "_id": id() }, { "status": "paid" }]));
            assert_eq!(
                refusal_of(plan(&orders(), &saving("{ _id: 8, status: \"paid\" }"))),
                json!({
                    "code": "document.save/id",
                    "message": "_id cannot be changed. Use Duplicate to create a copy with a new _id.",
                })
            );
        }

        #[test]
        fn refuses_an_array_and_text_that_does_not_parse() {
            assert_eq!(
                refusal_of(plan(&orders(), &saving("[ { a: 1 } ]"))),
                json!({ "code": "document.save/not-a-document", "message": "A document must be an object { … }" })
            );
            assert_eq!(
                refusal_of(plan(&orders(), &saving("{ a: "))),
                json!({ "code": "document.save/invalid", "message": "Invalid document: JSON5: invalid end of input at 1:6" })
            );
        }

        #[test]
        fn asks_overwrite_when_another_client_changed_the_document_after_it_was_opened() {
            let mut changed = original();
            changed["status"] = json!("sent");
            let plan = plan_of(plan(&orders(), &saving_as("{ status: \"paid\" }", changed)));
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "confirm",
                    "text": "This document was changed in the database after you opened it.\nOverwrite replaces those changes with yours. Revert loads the latest version instead.",
                    "button": "Overwrite",
                })
            );
        }

        #[test]
        fn asks_insert_again_when_the_document_was_deleted_meanwhile_which_runs_insertone_with_the_same_id() {
            let plan = plan_of(plan(&orders(), &saving_as("{ status: \"paid\" }", Json::Null)));
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "confirm",
                    "text": "This document was deleted from the database after you opened it.",
                    "button": "Insert again",
                })
            );
            assert_eq!(
                step_texts(&plan),
                ["db.orders.insertOne({ _id: ObjectId(\"65f1c0de9a7b4e00012f3a2c\"), status: \"paid\" })"]
            );
            assert_match(&plan["undo"], &json!({ "keeps": { "kind": "inserted", "ids": [id()] } }));
        }

        #[test]
        fn is_refused_on_a_read_only_connection_as_the_connection_is_when_the_save_is_asked() {
            let read_only = context_on(
                "document.save",
                ContextOptions {
                    collection: Some("orders"),
                    connection: Some(production()),
                    ..ContextOptions::default()
                },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &saving("{ status: \"paid\" }"))),
                json!({ "code": "document.save/read-only", "message": "The connection Production is read-only." })
            );
            let view = started(json!({ "id": id(), "text": "{}", "view": true }), json!({}));
            assert_eq!(refusal_of(plan(&orders(), &view))["code"], json!("document.save/view"));
        }

        #[test]
        fn is_in_the_undo_history_as_edit_document_id_keeping_the_document_by_its_id_and_publishes() {
            let plan = plan_of(plan(&orders(), &saving("{ status: \"paid\" }")));
            assert_eq!(plan["title"], json!("Edit document ObjectId(\"65f1c0de9a7b4e00012f3a2c\")"));
            assert_match(&plan["undo"], &json!({ "keeps": { "kind": "ids", "ids": [id()], "count": 1 } }));
            assert_eq!(plan["publishes"], json!(true));
        }

        #[test]
        fn reads_the_tab_and_its_draft_when_the_window_sends_nothing_but_the_tab() {
            let context = orders();
            let mut state = (*context.state).clone();
            state.tabs.active = Some(TabId::from("t-doc"));
            state.tabs.tabs = vec![from_json(json!({
                "id": "t-doc",
                "shows": {
                    "kind": "document",
                    "connection": local().saved.id,
                    "database": "shop",
                    "collection": "orders",
                    "id": "ObjectId(\"…\")",
                    "idJson": json_text(&id()),
                },
                "lastActive": 0,
                "loaded": true,
                "draft": { "text": "{ status: \"paid\" }", "original": json_text(&original()) },
            }))];
            let with_tab = Context { state: Arc::new(state), ..context };
            assert_match(
                &outcome(plan(&with_tab, &started(json!({}), json!({})))),
                &json!({ "kind": "read", "need": { "args": { "id": id() } } }),
            );
            assert_eq!(
                sent_arguments(&plan_of(plan(&with_tab, &started(json!({}), json!({ "current": original() }))))),
                json!([{ "_id": id() }, { "status": "paid" }])
            );
        }
    }
}
