//! Ported from `src/features/document/insert.ts`
//! Feature: document.insert. Inserts the documents typed or pasted in the insert dialog **Insert into people**:
//! `db.people.insertOne({ name: "Ada" })` for one, `db.people.insertMany([ { … }, { … } ])` (ordered) for several. A
//! document without `_id` gets a new `ObjectId` from the driver, which the reply gives back. The text is read by
//! `document.parse-insert-text`; one that does not parse is not a refusal: the dialog is asked again with the message.
//!
//! Started with `{ text }`, the text the dialog opens with (the text left in it, or the copy of `document.duplicate`),
//! and, when the dialog opens again, `keepOpen`, the `result` of the insert before it, or the `failure` that stopped
//! it. The answer `documents` is the text of the dialog when **Insert** is pressed, and `keepOpen` whether it stays
//! open.

use super::parse_insert_text::documents_of_text;
use super::text::{self, documents_text};
use super::types::{
    DocumentPlace, JsonRecord, KeptDocuments, ReplyOutcome, collection_target, refresh_after, required_place,
    start_args, text_arg,
};
use super::write::guard::refused_write;
use super::write::steps::{MANY_WRITE_TIME_LIMIT_MS, ONE_WRITE_TIME_LIMIT_MS, collection_request, write_step};
use super::write::undo_note::{kept_inserted, undo_note_of, undo_of};
use super::write::values::{one_line_text, reply_count};
use crate::aggregate::types::makers_of;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, ask, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField};
use serde_json::json;

/// How the insert dialog opens: kept open after an insert, with its result, or with the error that stopped one.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct DialogOptions {
    /// Whether it stays open after an insert.
    pub keep_open: bool,
    /// The result of the insert before it.
    pub result: Option<String>,
    /// The error that stopped the insert before it, or the reader's message.
    pub problem: Option<String>,
}

/// The options of the dialog from the arguments it was started with.
#[must_use]
pub fn dialog_options(args: &JsonRecord) -> DialogOptions {
    DialogOptions {
        keep_open: args.get("keepOpen") == Some(&Json::Bool(true)),
        result: text_arg(args, "result").map(str::to_owned),
        problem: text_arg(args, "failure").map(|failure| insert_failure_text(1.0, 0.0, failure)),
    }
}

/// The insert dialog: its editor with the text, and the hint, or the reader's message when it is asked again. The
/// window draws it with its own view (`@dialog`), which reads the collection and the options from `about`.
#[must_use]
pub fn insert_dialog(place: &DocumentPlace, typed: &str, options: &DialogOptions) -> Question {
    Question {
        title: text::insert::title(&place.collection),
        text: Some(options.problem.clone().unwrap_or_else(|| text::insert::HINT.to_owned())),
        button: text::insert::button(1.0),
        fields: vec![Field::Text(TextField {
            key: "documents".to_owned(),
            label: text::insert::title(&place.collection),
            default: Some(typed.to_owned()),
            placeholder: None,
            secret: None,
            selection: None,
            rules: None,
        })],
        element: Some("document.insert@dialog".to_owned()),
        about: Some(json!({
            "connection": place.connection,
            "database": place.database,
            "collection": place.collection,
            "keepOpen": options.keep_open,
            "result": options.result,
            "problem": options.problem,
        })),
        key: None,
    }
}

#[allow(clippy::cast_precision_loss)]
fn count_of(documents: &[JsonRecord]) -> f64 {
    documents.len() as f64
}

/// The notification of an insert, known before it runs: the `_id` of one document that carries it, or the count.
#[must_use]
pub fn inserted_notice(place: &DocumentPlace, documents: &[JsonRecord]) -> String {
    match documents.first().and_then(|only| only.get("_id")) {
        Some(id) if documents.len() == 1 => text::insert::inserted_one(&one_line_text(id), &place.collection),
        _ => text::insert::inserted_count(count_of(documents), &place.collection),
    }
}

/// What the undo history keeps of an insert: the `_id`s the documents carry, the others coming from the replies.
#[must_use]
pub fn inserted_kept(place: &DocumentPlace, documents: &[JsonRecord]) -> KeptDocuments {
    let ids = documents.iter().filter_map(|document| document.get("_id").cloned()).collect();
    kept_inserted(place, ids, count_of(documents))
}

/// The plan that inserts the documents of the dialog; with **Keep open**, the dialog opens again after it, with the
/// text (`again`) and the result.
///
/// # Errors
/// When a setting of the undo history is not declared.
pub fn insert_plan(
    context: &Context,
    place: &DocumentPlace,
    documents: Vec<JsonRecord>,
    again: Option<&str>,
) -> Decided<Outcome> {
    let notice = inserted_notice(place, &documents);
    let keeps = inserted_kept(place, &documents);
    let count = count_of(&documents);
    let title = if documents.len() == 1 { text::insert::PLAN_ONE.to_owned() } else { text::insert::plan_many(count) };
    let request = match <[JsonRecord; 1]>::try_from(documents) {
        Ok([only]) => collection_request(place, "insertOne", vec![Json::Object(only)], ONE_WRITE_TIME_LIMIT_MS),
        Err(documents) => {
            let documents = documents.into_iter().map(Json::Object).collect();
            collection_request(place, "insertMany", vec![Json::Array(documents)], MANY_WRITE_TIME_LIMIT_MS)
        }
    };
    let mut after = vec![
        After::Notify { level: Level::Success, text: notice.clone(), actions: None, details: None, element: None },
        refresh_after(place),
    ];
    if let Some(again) = again {
        after.push(After::Start {
            feature: FeatureId::from("document.insert"),
            target: collection_target(place),
            args: Some(json!({
                "connection": place.connection,
                "database": place.database,
                "collection": place.collection,
                "text": again,
                "keepOpen": true,
                "result": notice,
            })),
        });
    }
    Ok(run(Plan {
        title,
        steps: vec![write_step(place, request)],
        danger: NO_DANGER,
        touches: Some(documents_text(count)),
        undo: undo_of(&undo_note_of(place, &context.state.settings, &keeps)?, &keeps),
        publishes: true,
        after,
    }))
}

/// Opens the insert dialog, then inserts what it holds.
///
/// # Errors
/// When the feature is started on no collection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    if let Some(refused) = refused_write(&place, "document.insert/read-only", "document.insert/view") {
        return Ok(refused);
    }
    let args = start_args(answers);
    let options = dialog_options(&args);
    let Some(typed) = answers.get("documents").and_then(Json::as_str) else {
        return Ok(ask(insert_dialog(&place, text_arg(&args, "text").unwrap_or_default(), &options)));
    };
    let keep_open = match answers.get("keepOpen") {
        None => options.keep_open,
        Some(keep_open) => keep_open == &Json::Bool(true),
    };
    match documents_of_text(typed, &mut makers_of(context)) {
        Ok(documents) => insert_plan(context, &place, documents, keep_open.then_some(typed)),
        Err(message) => {
            Ok(ask(insert_dialog(&place, typed, &DialogOptions { keep_open, result: None, problem: Some(message) })))
        }
    }
}

/// The `_id` of the document inserted by `insertOne`, from its reply.
#[must_use]
pub fn inserted_id(reply: Option<&Json>) -> Option<&Json> {
    reply.and_then(Json::as_object).and_then(|reply| reply.get("insertedId"))
}

/// What follows, from the reply of `insertOne` or `insertMany`: the notification with the `_id` or the count.
///
/// # Errors
/// When the feature is started on no collection.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<ReplyOutcome> {
    let place = required_place(context, answers)?;
    let reply = replies.first();
    let notice = match inserted_id(reply) {
        None => text::insert::inserted_many(reply_count(reply, "insertedCount"), &place.collection),
        Some(id) => text::insert::inserted_one(&one_line_text(id), &place.collection),
    };
    Ok(ReplyOutcome::After {
        after: vec![
            After::Notify { level: Level::Success, text: notice, actions: None, details: None, element: None },
            refresh_after(&place),
        ],
    })
}

/// Whether a server's error is a duplicate `_id`: E11000 on the index `_id_`.
#[must_use]
pub fn is_duplicate_id(error: &str) -> bool {
    error.contains("E11000 duplicate key error") && format!("{error} ").contains("index: _id_ ")
}

/// What the dialog says when the insert failed after `inserted` of `count` documents: the server's error, with *.
/// Remove _id to insert a copy with a new one.* for a duplicate `_id`, after *Inserted 1 of 3 documents, then:* when
/// some were inserted before it.
#[must_use]
pub fn insert_failure_text(count: f64, inserted: f64, error: &str) -> String {
    let message =
        if is_duplicate_id(error) { format!("{error}{}", text::insert::DUPLICATE_ID) } else { error.to_owned() };
    if inserted == 0.0 { message } else { text::insert::inserted_then(inserted, count, &message) }
}

/// The notification of an insert that stopped after `inserted` of `count` documents; none when nothing was inserted.
#[must_use]
pub fn insert_failure_notice(place: &DocumentPlace, count: f64, inserted: f64) -> Option<String> {
    (inserted != 0.0).then(|| text::insert::inserted_some(inserted, count, &place.collection))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.insert", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{
        ContextOptions, assert_json, assert_match, context, context_on, double, int, local, long, object_id, outcome,
        plan_of, production, question_of, recorded, refusal_of, sent_arguments, started, step_texts,
    };

    const OVER_LINE: &str = "This can't be undone: the undo history keeps operations of up to 10,000 documents.";

    fn insert() -> Context {
        context("document.insert")
    }

    fn typed(documents: &str) -> Answers {
        started(json!({}), json!({ "documents": documents }))
    }

    /// The place `document.insert` writes to in these tests.
    fn plan_place() -> DocumentPlace {
        DocumentPlace {
            connection: local().saved.id,
            connection_name: "Local".to_owned(),
            saved: true,
            read_only: false,
            keeps_undo: true,
            database: "shop".to_owned(),
            collection: "people".to_owned(),
            view: false,
            tab: None,
        }
    }

    mod document_insert {
        use super::*;

        #[test]
        fn runs_insertone_for_name_ada_and_says_inserted_document_objectid_into_people() {
            let plan = plan_of(plan(&insert(), &typed("{ name: \"Ada\" }")));
            assert_eq!(step_texts(&plan), ["db.people.insertOne({ name: \"Ada\" })"]);
            assert_eq!(plan["danger"], json!({ "kind": "none" }));
            assert_json(
                &outcome(after_replies(&insert(), &started(json!({}), json!({})), &[recorded("insertOne")])),
                &json!({
                    "kind": "after",
                    "after": [
                        {
                            "kind": "notify",
                            "level": "success",
                            "text": "Inserted document ObjectId(\"6afe48bc6ece4e0d19cc4293\") into people.",
                        },
                        { "kind": "refresh", "connection": local().saved.id },
                    ],
                }),
            );
        }

        #[test]
        fn inserts_a_1_a_2_with_one_insertmany_and_says_so_with_the_count() {
            let plan = plan_of(plan(&insert(), &typed("[ { a: 1 }, { a: 2 } ]")));
            assert_eq!(step_texts(&plan), ["db.people.insertMany([{ a: 1 }, { a: 2 }])"]);
            assert_eq!(plan["title"], json!("Insert 2 documents"));
            assert_eq!(text::insert::to_insert(2.0), "2 document(s) to insert");
            assert_eq!(text::insert::button(2.0), "Insert 2 documents");
            assert_match(
                &outcome(after_replies(&insert(), &started(json!({}), json!({})), &[recorded("insertMany")])),
                &json!({
                    "after": [{ "kind": "notify", "text": "Inserted 2 documents into people." }, { "kind": "refresh" }],
                }),
            );
        }

        #[test]
        fn inserts_what_copy_as_gives_with_the_same_types() {
            let copied = "[\n  { _id: 1, l: NumberLong(\"9007199254740993\"), d: Double(5) },\n  { \"_id\": { \"$oid\": \"65f1c0de9a7b4e00012f3a2c\" }, \"i\": { \"$numberInt\": \"2\" } }\n]";
            assert_eq!(
                sent_arguments(&plan_of(plan(&insert(), &typed(copied)))),
                json!([[
                    { "_id": int(1), "l": long("9007199254740993"), "d": double("5.0") },
                    { "_id": object_id("65f1c0de9a7b4e00012f3a2c"), "i": int(2) },
                ]])
            );
        }

        #[test]
        fn says_the_duplicate_key_error_with_the_advice_to_remove_id_and_inserted_1_of_3_documents_then() {
            let error = "E11000 duplicate key error collection: shop.people index: _id_ dup key: { _id: 1 }";
            assert_eq!(
                insert_failure_text(1.0, 0.0, error),
                format!("{error}. Remove _id to insert a copy with a new one.")
            );
            assert_eq!(
                insert_failure_text(3.0, 1.0, error),
                format!("Inserted 1 of 3 documents, then: {error}. Remove _id to insert a copy with a new one.")
            );
            assert_eq!(
                insert_failure_notice(&plan_place(), 3.0, 1.0).as_deref(),
                Some("Inserted 1 of 3 documents into people.")
            );
            assert_eq!(insert_failure_notice(&plan_place(), 1.0, 0.0), None);
            assert_eq!(
                insert_failure_text(
                    1.0,
                    0.0,
                    "E11000 duplicate key error collection: shop.people index: email_1 dup key"
                ),
                "E11000 duplicate key error collection: shop.people index: email_1 dup key"
            );
        }

        #[test]
        fn opens_the_dialog_with_the_text_left_in_it_and_asks_again_with_the_parser_s_message_keeping_the_text() {
            let first = question_of(plan(&insert(), &started(json!({ "text": "{ name: \"Gr" }), json!({}))));
            assert_eq!(first["title"], json!("Insert into people"));
            assert_match(&first["fields"][0], &json!({ "key": "documents", "default": "{ name: \"Gr" }));
            let again = question_of(plan(&insert(), &typed("[]")));
            assert_eq!(again["text"], json!("The array is empty: add the documents to insert"));
            assert_match(&again["fields"][0], &json!({ "default": "[]" }));
        }

        #[test]
        fn is_refused_on_a_read_only_connection_and_on_a_view_before_the_dialog_opens() {
            let read_only = context_on(
                "document.insert",
                ContextOptions { connection: Some(production()), ..ContextOptions::default() },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &started(json!({}), json!({})))),
                json!({ "code": "document.insert/read-only", "message": "The connection Production is read-only." })
            );
            assert_eq!(
                refusal_of(plan(&insert(), &started(json!({ "view": true }), json!({}))))["code"],
                json!("document.insert/view")
            );
        }

        #[test]
        fn is_in_the_undo_history_keeping_the_ids_the_documents_carry_and_publishes() {
            let plan = plan_of(plan(&insert(), &typed("[ { _id: 5 }, { a: 1 } ]")));
            assert_eq!(
                plan["undo"],
                json!({
                    "keeps": {
                        "kind": "inserted",
                        "connection": local().saved.id,
                        "database": "shop",
                        "collection": "people",
                        "ids": [int(5)],
                        "count": 2,
                    },
                })
            );
            assert_eq!(plan["publishes"], json!(true));
        }

        #[test]
        fn cannot_be_undone_with_10_001_documents_and_the_limit_at_10_000_and_says_so_before_inserting() {
            let many = format!("[{}]", vec!["{}"; 10_001].join(","));
            let limited = context_on(
                "document.insert",
                ContextOptions {
                    settings: Some(json!({ "datardo.undo.maxDocumentsPerOperation": 10_000 })),
                    ..ContextOptions::default()
                },
            );
            assert_eq!(plan_of(plan(&limited, &typed(&many)))["undo"], json!({ "cannot": OVER_LINE }));
        }

        #[test]
        fn carries_the_collection_and_keep_open_for_the_dialog_the_window_draws() {
            let dialog =
                question_of(plan(&insert(), &started(json!({ "text": "{ a: 1 }", "keepOpen": true }), json!({}))));
            assert_eq!(dialog["element"], json!("document.insert@dialog"));
            assert_match(
                &dialog["about"],
                &json!({ "connection": local().saved.id, "database": "shop", "collection": "people", "keepOpen": true }),
            );
        }

        #[test]
        fn says_inserted_1_document_into_people_for_a_document_without_id_whose_id_is_in_the_reply() {
            let plan = plan_of(plan(&insert(), &typed("{ name: \"Ada\" }")));
            assert_eq!(
                plan["after"][0],
                json!({ "kind": "notify", "level": "success", "text": "Inserted 1 document into people." })
            );
        }

        #[test]
        fn opens_the_dialog_again_after_the_insert_with_keep_open_with_the_text_and_the_result() {
            let plan =
                plan_of(plan(&insert(), &started(json!({}), json!({ "documents": "{ _id: 1 }", "keepOpen": true }))));
            assert_match(
                &plan["after"][2],
                &json!({
                    "kind": "start",
                    "feature": "document.insert",
                    "args": { "text": "{ _id: 1 }", "keepOpen": true, "result": "Inserted document 1 into people." },
                }),
            );
        }

        #[test]
        fn opens_the_dialog_again_with_the_failure_of_the_insert_before_it_and_the_text() {
            let args = json!({ "text": "{ _id: 1 }", "failure": "E11000 duplicate key" });
            let dialog = question_of(plan(&insert(), &started(args, json!({}))));
            assert_match(&dialog["about"], &json!({ "problem": "E11000 duplicate key" }));
            assert_match(&dialog["fields"][0], &json!({ "default": "{ _id: 1 }" }));
        }
    }
}
