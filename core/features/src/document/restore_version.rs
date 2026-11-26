//! Ported from `src/features/document/restore-version.ts`
//! Feature: document.restore-version. Puts a document back as it was in one of its versions in the document history:
//! `db.orders.replaceOne({ _id: 7 }, { … })`, the version in full; or inserts it again, `db.orders.insertOne({ … })`,
//! when the document was deleted. The document is read as it is now (`document.read`) to count the fields that differ
//! from the version.
//!
//! Started from the document history page with `{ id, version, at, exact }`: the `_id` and the version as canonical
//! Extended JSON, the date and time of the version as the page writes it, and whether every field of the version is
//! known.

use super::read::{read_args, read_document};
use super::text;
use super::types::{
    DocumentPlace, JsonRecord, ReplyOutcome, namespace_text, refresh_after, required_arg, required_place, start_args,
    text_arg,
};
use super::write::differing_fields::differing_fields;
use super::write::steps::{ONE_WRITE_TIME_LIMIT_MS, collection_request, id_filter, write_step};
use super::write::undo_note::{kept_ids, kept_inserted, undo_note_of, undo_of};
use super::write::values::{one_line_text, reply_count, without_id};
use crate::aggregate::mongosh::parse::js_ordered;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, need_read, refuse, run,
};
use datardo_shared::json::Json;

fn notified(level: Level, text: String) -> After {
    After::Notify { level, text, actions: None, details: None, element: None }
}

/// The version a restore was started on: the `_id`, the version in full, and its date and time as the page writes it.
#[derive(Clone, PartialEq, Debug)]
pub struct RestoredVersion {
    /// The `_id`.
    pub id: Json,
    /// The version in full.
    pub version: JsonRecord,
    /// Its date and time, as the page writes it.
    pub at: String,
    /// Whether every field of the version is known.
    pub exact: bool,
}

/// The version of the arguments.
///
/// # Errors
/// When the feature is started without `version` or `id`.
pub fn restored_version(context: &Context, answers: &Answers) -> Decided<RestoredVersion> {
    let version = required_arg(context, answers, "version")?;
    let args = start_args(answers);
    Ok(RestoredVersion {
        id: required_arg(context, answers, "id")?,
        version: match version {
            Json::Object(version) => version,
            _ => JsonRecord::new(),
        },
        at: text_arg(&args, "at").unwrap_or_default().to_owned(),
        exact: args.get("exact") != Some(&Json::Bool(false)),
    })
}

fn refusal(place: &DocumentPlace, restored: &RestoredVersion) -> Option<Outcome> {
    if !place.saved {
        return Some(refuse("document.restore-version/not-connected", text::restore::NOT_CONNECTED));
    }
    if place.read_only {
        return Some(refuse("document.restore-version/read-only", text::restore::read_only(&place.connection_name)));
    }
    (!restored.exact).then(|| refuse("document.restore-version/partial", text::restore::PARTIAL))
}

fn insert_again(context: &Context, place: &DocumentPlace, restored: &RestoredVersion) -> Decided<Outcome> {
    let shown = one_line_text(&restored.id);
    let kept = kept_inserted(place, vec![restored.id.clone()], 1.0);
    let mut document = JsonRecord::new();
    document.insert("_id".to_owned(), restored.id.clone());
    document.extend(without_id(&restored.version));
    // An object written `{ _id, ...fields }` lists the keys that are array indexes first, as JavaScript does.
    let document = js_ordered(document);
    let question = text::restore::insert_question(&shown, &restored.at);
    let request = collection_request(place, "insertOne", vec![Json::Object(document)], ONE_WRITE_TIME_LIMIT_MS);
    Ok(run(Plan {
        title: text::restore::title(&shown, &restored.at),
        steps: vec![write_step(place, request)],
        danger: Danger::Confirm {
            text: format!("{question}\n{}", text::restore::insert_detail(&namespace_text(place))),
            button: text::restore::INSERT_BUTTON.to_owned(),
        },
        touches: None,
        undo: undo_of(&undo_note_of(place, &context.state.settings, &kept)?, &kept),
        publishes: true,
        after: vec![refresh_after(place)],
    }))
}

/// Reads the document as it is now, then replaces it with the version, or inserts the version again.
///
/// # Errors
/// When the feature is started on no collection, or without `version` or `id`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = required_place(context, answers)?;
    let restored = restored_version(context, answers)?;
    if let Some(refused) = refusal(&place, &restored) {
        return Ok(refused);
    }
    if !answers.contains_key("current") {
        return Ok(need_read("current", "document.read", read_args(&place, &restored.id, None)));
    }
    let Some(current) = read_document(answers, "current") else {
        return insert_again(context, &place, &restored);
    };
    let version = Json::Object(restored.version.clone());
    let differing = differing_fields(&Json::Object(current.clone()), &version);
    if differing == 0 {
        return Ok(refuse("document.restore-version/same", text::restore::SAME));
    }
    let shown = one_line_text(&restored.id);
    let kept = kept_ids(&place, vec![restored.id.clone()], 1.0);
    let request =
        collection_request(&place, "replaceOne", vec![id_filter(&restored.id), version], ONE_WRITE_TIME_LIMIT_MS);
    let question = text::restore::question(&shown, &restored.at);
    #[allow(clippy::cast_precision_loss)]
    let differing = differing as f64;
    Ok(run(Plan {
        title: text::restore::title(&shown, &restored.at),
        steps: vec![write_step(&place, request)],
        danger: Danger::Confirm {
            text: format!("{question}\n{}", text::restore::replaces(&namespace_text(&place), differing)),
            button: text::restore::BUTTON.to_owned(),
        },
        touches: None,
        undo: undo_of(&undo_note_of(&place, &context.state.settings, &kept)?, &kept),
        publishes: true,
        after: vec![refresh_after(&place)],
    }))
}

/// What follows, from the reply: restored, inserted again, or deleted between the confirmation and the step.
///
/// # Errors
/// When the feature is started on no collection, or without `version` or `id`.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<ReplyOutcome> {
    let place = required_place(context, answers)?;
    let restored = restored_version(context, answers)?;
    let shown = one_line_text(&restored.id);
    let reply = replies.first();
    let notice = if reply.and_then(Json::as_object).is_some_and(|reply| reply.contains_key("insertedId")) {
        notified(Level::Success, text::restore::inserted(&shown, &restored.at))
    } else if reply_count(reply, "matchedCount") == 0.0 {
        notified(Level::Error, text::restore::DELETED_MEANWHILE.to_owned())
    } else {
        notified(Level::Success, text::restore::restored(&shown, &restored.at))
    };
    Ok(ReplyOutcome::After { after: vec![notice, refresh_after(&place)] })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.restore-version", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{
        ContextOptions, assert_json, assert_match, context_on, double, int, local, long, on_orders, outcome, plan_of,
        production, recorded, refusal_of, sent_arguments, started, step_texts,
    };
    use serde_json::json;

    const AT: &str = "2026-11-17 10:00";

    fn version() -> Json {
        json!({ "_id": int(7), "status": "new", "qty": int(3), "price": double("5.5"), "big": long("7") })
    }

    fn restoring_from() -> Context {
        on_orders("document.restore-version")
    }

    /// The answers of a restore of the version, with the document as it is now (`null` once deleted).
    fn restoring(current: Json, more: Json) -> Answers {
        let mut args = json!({ "id": int(7), "version": version(), "at": AT, "exact": true });
        if let (Json::Object(args), Json::Object(more)) = (&mut args, more) {
            args.extend(more);
        }
        started(args, json!({ "current": current }))
    }

    mod document_restore_version {
        use super::*;

        #[test]
        fn asks_restore_7_as_of_with_2_fields_differ_replaceone_with_the_version_and_keeps_the_document() {
            let now =
                json!({ "_id": int(7), "status": "paid", "qty": int(4), "price": double("5.5"), "big": long("7") });
            let restored = plan_of(plan(&restoring_from(), &restoring(now, json!({}))));
            assert_eq!(
                restored["danger"],
                json!({
                    "kind": "confirm",
                    "text": format!("Restore 7 as of {AT}?\nIt replaces the document as it is now in shop.orders: 2 fields differ."),
                    "button": "Restore",
                })
            );
            assert_eq!(
                step_texts(&restored),
                ["db.orders.replaceOne({ _id: 7 }, { _id: 7, status: \"new\", qty: 3, price: 5.5, big: Long(\"7\") })"]
            );
            assert_eq!(sent_arguments(&restored)[1], version());
            assert_match(&restored["undo"], &json!({ "keeps": { "kind": "ids", "ids": [int(7)], "count": 1 } }));
            assert_eq!(restored["title"], json!(format!("Restore 7 as of {AT}")));
            assert_eq!(restored["publishes"], json!(true));
        }

        #[test]
        fn reads_the_document_as_it_is_now_before_the_confirmation() {
            let answers = started(json!({ "id": int(7), "version": version(), "at": AT, "exact": true }), json!({}));
            assert_match(
                &outcome(plan(&restoring_from(), &answers)),
                &json!({ "kind": "read", "need": { "key": "current", "read": "document.read", "args": { "id": int(7) } } }),
            );
        }

        #[test]
        fn runs_insertone_with_the_version_and_its_id_on_a_deleted_document() {
            let inserted = plan_of(plan(&restoring_from(), &restoring(Json::Null, json!({}))));
            assert_eq!(
                inserted["danger"],
                json!({
                    "kind": "confirm",
                    "text": format!("Insert 7 as of {AT} again?\nThe document was deleted: it is inserted again in shop.orders."),
                    "button": "Insert again",
                })
            );
            assert_eq!(sent_arguments(&inserted), json!([version()]));
            assert_match(&inserted["undo"], &json!({ "keeps": { "kind": "inserted", "ids": [int(7)] } }));
        }

        #[test]
        fn refuses_a_partial_version() {
            assert_eq!(
                refusal_of(plan(&restoring_from(), &restoring(version(), json!({ "exact": false })))),
                json!({
                    "code": "document.restore-version/partial",
                    "message": "Only a version whose fields are all known can be restored.",
                })
            );
        }

        #[test]
        fn says_the_document_is_already_as_it_was_when_it_differs_only_in_the_order_of_its_fields() {
            let reordered =
                json!({ "big": long("7"), "price": double("5.5"), "qty": int(3), "status": "new", "_id": int(7) });
            assert_eq!(
                refusal_of(plan(&restoring_from(), &restoring(reordered, json!({})))),
                json!({
                    "code": "document.restore-version/same",
                    "message": "The document is already as it was in this version.",
                })
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection_and_when_the_connection_no_longer_exists() {
            let read_only = context_on(
                "document.restore-version",
                ContextOptions {
                    collection: Some("orders"),
                    connection: Some(production()),
                    ..ContextOptions::default()
                },
            );
            assert_eq!(
                refusal_of(plan(&read_only, &restoring(version(), json!({})))),
                json!({
                    "code": "document.restore-version/read-only",
                    "message": "The connection Production is read-only: nothing can be restored through it.",
                })
            );
            let gone = started(
                json!({
                    "id": int(7),
                    "version": version(),
                    "at": AT,
                    "connection": "c-gone",
                    "database": "shop",
                    "collection": "orders",
                }),
                json!({}),
            );
            assert_eq!(
                refusal_of(plan(&restoring_from(), &gone)),
                json!({ "code": "document.restore-version/not-connected", "message": "The connection no longer exists." })
            );
        }

        #[test]
        fn says_restored_inserted_again_or_that_the_document_was_deleted_meanwhile_from_the_reply() {
            let answers = restoring(version(), json!({}));
            let after = |name: &str| outcome(after_replies(&restoring_from(), &answers, &[recorded(name)]));
            assert_json(
                &after("replaceOne"),
                &json!({
                    "kind": "after",
                    "after": [
                        { "kind": "notify", "level": "success", "text": format!("Restored 7 as of {AT}.") },
                        { "kind": "refresh", "connection": local().saved.id },
                    ],
                }),
            );
            assert_match(
                &after("insertOne"),
                &json!({ "after": [{ "text": format!("Inserted 7 as of {AT} again.") }, {}] }),
            );
            assert_match(
                &after("updateOne-changed-again"),
                &json!({
                    "after": [
                        { "level": "error", "text": "Restore failed: The document was deleted meanwhile: restore again to insert it." },
                        {},
                    ],
                }),
            );
        }
    }
}
