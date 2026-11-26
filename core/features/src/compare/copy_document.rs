//! Ported from `src/features/compare/copy-document.ts`
//! Feature: compare.copy-document
//!
//! On a row of the list, makes the two sides agree on one `_id`: the document is inserted or replaced on the other
//! side, whole as it is on its side (its BSON types, its field order, ignored fields included), or deleted from the
//! side where the other side lacks it. The source document is read by `_id` before the confirmation, so that the plan
//! shown is the plan run (Q36). Nothing is published for redis-oplog.
//!
//! Started with `{ left, right, to, difference, comparing }`: the two sides, the side written (`to`), the row's
//! difference `{ id, kind }` as the page's last comparison has it (absent when it no longer has it, as after **⇄**),
//! and whether a comparison runs.

use super::read_details::documents_args;
use super::text::{self, documents_text};
use super::types::{DifferenceKind, Side, only_on, other_side, read_difference, side_text};
use super::writes::steps::{
    WriteStart, copy_steps, delete_steps, documents_in_order, kept_of, planned_after, refused_target, target_place,
    write_sides, write_start,
};
use crate::document::write::undo_note::{undo_note_of, undo_of};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Step, need_read, refuse, run,
};
use datardo_shared::json::Json;

pub use super::writes::steps::after_replies;

/// What making the side written agree on one `_id` takes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[allow(missing_docs)]
pub enum CopyAction {
    Insert,
    Replace,
    Delete,
}

impl CopyAction {
    /// The verb, as the question writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Insert => "insert",
            Self::Replace => "replace",
            Self::Delete => "delete",
        }
    }
}

/// The action for a difference when `to` is written. (The TypeScript's type also allows none, which it never gives.)
#[must_use]
pub fn copy_action(kind: DifferenceKind, to: Side) -> CopyAction {
    if kind == DifferenceKind::Different {
        return CopyAction::Replace;
    }
    if kind == only_on(other_side(to)) { CopyAction::Insert } else { CopyAction::Delete }
}

/// The step of the action, once the source document is read; or the read it needs, or the refusal when it is gone.
fn steps_of(start: &WriteStart, action: CopyAction, id: &Json, answers: &Answers) -> Result<Vec<Step>, Box<Outcome>> {
    let target = match start.to {
        Side::Left => &start.left,
        Side::Right => &start.right,
    };
    if action == CopyAction::Delete {
        return Ok(delete_steps(target, std::slice::from_ref(id)));
    }
    let Some(source) = answers.get("source") else {
        let read = documents_args(&start.left, &start.right, other_side(start.to), std::slice::from_ref(id));
        return Err(Box::new(need_read("source", "compare.read-details", read)));
    };
    let documents = documents_in_order(Some(source), std::slice::from_ref(id));
    if documents.is_empty() {
        return Err(Box::new(refuse("compare.copy-document/stale", text::refusals::STALE)));
    }
    Ok(copy_steps(target, &documents))
}

/// Feature: compare.copy-document — the guard, the read of the source document, then the plan of one step.
///
/// # Errors
/// When it is started without the two sides and the side to write, and when a setting of the undo history is not
/// declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let start = write_start(context, answers)?;
    let sides = write_sides(context, &start);
    let (target, source) = (&sides.target, &sides.source);
    if let Some(refused) = refused_target(target, "compare.copy-document/read-only", "compare.copy-document/view") {
        return Ok(refused);
    }
    if start.comparing {
        return Ok(refuse("compare.copy-document/comparing", text::refusals::COMPARING));
    }
    let Some(difference) = start.args.get("difference").and_then(read_difference) else {
        return Ok(refuse("compare.copy-document/stale", text::refusals::STALE));
    };
    let action = copy_action(difference.kind, start.to);
    let steps = match steps_of(&start, action, &difference.id, answers) {
        Ok(steps) => steps,
        Err(outcome) => return Ok(*outcome),
    };
    let kept = kept_of(&target.side, std::slice::from_ref(&difference.id));
    let question = text::writes::one_question(start.to, action.as_str(), 1, &side_text(target));
    let deleting = action == CopyAction::Delete;
    Ok(run(Plan {
        title: text::writes::title(&side_text(source)),
        steps,
        danger: Danger::Confirm {
            text: format!("{question}\n{}", text::writes::AS_WRITTEN),
            button: text::writes::APPLY.to_owned(),
        },
        touches: Some(documents_text(1)),
        undo: undo_of(&undo_note_of(&target_place(context, target), &context.state.settings, &kept)?, &kept),
        publishes: false,
        after: planned_after(target, if deleting { 0 } else { 1 }, if deleting { 1 } else { 0 }),
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "compare.copy-document", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::testing::{
        context_on, context_with, int, left_side, local, production, production_read_only, right_side,
    };
    use crate::connection::testing::{assert_match, decided, plan_of};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::JsonObject;
    use serde_json::json;

    fn args(to: &str, difference: Option<Json>, more: Json) -> Answers {
        let mut fields = json!({ "left": left_side(), "right": right_side(), "to": to });
        if let (Some(object), Some(difference)) = (fields.as_object_mut(), difference) {
            object.insert("difference".to_owned(), difference);
        }
        if let (Some(object), Json::Object(more)) = (fields.as_object_mut(), more) {
            object.extend(more);
        }
        first_answers(fields)
    }

    fn with(mut answers: Answers, key: &str, value: Json) -> Answers {
        answers.insert(key.to_owned(), value);
        answers
    }

    fn source() -> Json {
        json!({ "_id": int(4), "qty": int(2), "price": { "$numberDecimal": "9.90" }, "name": "pen" })
    }

    fn only_left_4() -> Answers {
        args("right", Some(json!({ "id": int(4), "kind": "only-left" })), json!({}))
    }

    fn only_right_7() -> Answers {
        args("right", Some(json!({ "id": int(7), "kind": "only-right" })), json!({}))
    }

    fn texts_of(plan: &Json) -> Vec<String> {
        plan["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|step| step["text"].as_str().unwrap_or("").to_owned())
            .collect()
    }

    fn refusal(outcome: Decided<Outcome>) -> Json {
        let outcome = decided(outcome);
        assert_eq!(outcome["kind"], "refuse", "expected a refusal, got {outcome}");
        json!({ "code": outcome["code"], "message": outcome["message"] })
    }

    mod compare_copy_document {
        use super::*;

        #[test]
        fn reads_the_source_document_by_id_before_the_confirmation() {
            assert_eq!(
                decided(plan(&context_with("compare.copy-document"), &only_left_4())),
                json!({
                    "kind": "read",
                    "need": {
                        "key": "source",
                        "read": "compare.read-details",
                        "args": { "mode": "documents", "left": left_side(), "right": right_side(), "side": "left", "ids": [int(4)] },
                    },
                })
            );
        }

        #[test]
        fn inserts_a_document_only_on_the_left_into_the_right_side_after_asking() {
            let context = context_with("compare.copy-document");
            let done = plan_of(&decided(plan(&context, &with(only_left_4(), "source", json!([source()])))));
            assert_eq!(
                done["danger"],
                json!({
                    "kind": "confirm",
                    "text": "Make right like left: insert 1 document in Production › shop.orders?\nDocuments are written as they are now on the other side.",
                    "button": "Apply",
                })
            );
            assert_eq!(done["title"], "Make like Local › shop.orders");
            assert_eq!(
                texts_of(&done),
                [
                    "db.orders.bulkWrite([{ replaceOne: { filter: { _id: 4 }, replacement: { _id: 4, qty: 2, price: Decimal128(\"9.90\"), name: \"pen\" }, upsert: true } }], { ordered: false })"
                ]
            );
            assert_eq!(done["steps"][0]["connection"], json!(production().saved.id));
        }

        #[test]
        fn writes_the_document_with_every_bson_type_and_the_order_of_its_fields() {
            let context = context_with("compare.copy-document");
            let done = plan_of(&decided(plan(&context, &with(only_left_4(), "source", json!([source()])))));
            let arguments = &done["steps"][0]["request"]["arguments"];
            assert_eq!(
                arguments,
                &json!([
                    [{ "replaceOne": { "filter": { "_id": int(4) }, "replacement": source(), "upsert": true } }],
                    { "ordered": false },
                ])
            );
            let replacement: Option<&JsonObject> = arguments[0][0]["replaceOne"]["replacement"].as_object();
            assert_eq!(
                replacement.map(|fields| fields.keys().cloned().collect::<Vec<_>>()),
                Some(vec!["_id".to_owned(), "qty".to_owned(), "price".to_owned(), "name".to_owned()])
            );
        }

        #[test]
        fn replaces_the_left_document_with_the_right_one_ignored_fields_included() {
            let right = json!({ "_id": int(1), "status": "paid", "updatedAt": int(2) });
            let answers = with(
                args("left", Some(json!({ "id": int(1), "kind": "different" })), json!({})),
                "source",
                json!([right.clone()]),
            );
            let done = plan_of(&decided(plan(&context_with("compare.copy-document"), &answers)));
            let text = done["danger"]["text"].as_str().unwrap_or_default();
            assert!(text.starts_with("Make left like right: replace 1 document in Local › shop.orders?"), "{text}");
            assert_match(&done["steps"][0], &json!({ "kind": "engine", "connection": local().saved.id }));
            assert_eq!(
                done["steps"][0]["request"]["arguments"][0],
                json!([{ "replaceOne": { "filter": { "_id": int(1) }, "replacement": right, "upsert": true } }])
            );
        }

        #[test]
        fn deletes_a_document_only_on_the_right_with_deletemany_and_reads_nothing() {
            let done = plan_of(&decided(plan(&context_with("compare.copy-document"), &only_right_7())));
            let text = done["danger"]["text"].as_str().unwrap_or_default();
            assert!(text.starts_with("Make right like left: delete 1 document in Production › shop.orders?"), "{text}");
            assert_eq!(texts_of(&done), ["db.orders.deleteMany({ _id: { $in: [7] } })"]);
        }

        #[test]
        fn refuses_a_read_only_connection_or_a_view_on_the_side_written_and_writes_nothing() {
            let read_only = context_on("compare.copy-document", &[local(), production_read_only()], json!({}));
            assert_eq!(
                refusal(plan(&read_only, &only_right_7())),
                json!({
                    "code": "compare.copy-document/read-only",
                    "message": "The connection Production is read-only. Its documents can't be changed.",
                })
            );
            let view = first_answers(json!({
                "left": left_side(),
                "right": { "connection": "c-prod", "database": "shop", "collection": "recent", "view": true },
                "to": "right",
                "difference": { "id": int(7), "kind": "only-right" },
            }));
            assert_eq!(
                refusal(plan(&context_with("compare.copy-document"), &view)),
                json!({ "code": "compare.copy-document/view", "message": "recent is a view. Its documents can't be changed." })
            );
        }

        #[test]
        fn is_recorded_in_the_undo_history_under_its_title_keeping_the_target_document_by_id_and_publishes_nothing() {
            let done = plan_of(&decided(plan(&context_with("compare.copy-document"), &only_right_7())));
            assert_eq!(
                done["undo"],
                json!({
                    "keeps": { "kind": "ids", "connection": "c-prod", "database": "shop", "collection": "orders", "ids": [int(7)], "count": 1 },
                })
            );
            assert_eq!(done["publishes"], false);
            let off =
                context_on("compare.copy-document", &[local(), production()], json!({ "datardo.undo.enabled": false }));
            assert!(plan_of(&decided(plan(&off, &only_right_7())))["undo"].get("cannot").is_some());
        }

        #[test]
        fn says_what_was_written_and_reads_the_pages_of_the_side_written_again() {
            let context = context_with("compare.copy-document");
            let answers = only_left_4();
            assert_eq!(
                decided(after_replies(
                    &context,
                    &answers,
                    &[json!({ "upsertedCount": int(1), "matchedCount": int(0) })]
                )),
                json!([
                    { "kind": "notify", "level": "success", "text": "Wrote 1 document in Production › shop.orders." },
                    { "kind": "refresh", "connection": production().saved.id },
                ])
            );
            assert_eq!(
                decided(after_replies(&context, &answers, &[json!({ "deletedCount": int(1) })]))[0]["text"],
                "Deleted 1 in Production › shop.orders."
            );
            assert_eq!(
                decided(after_replies(&context, &answers, &[json!({ "deletedCount": int(0) })]))[0]["text"],
                "Nothing changed in Production › shop.orders."
            );
        }

        // From `test/unit/compare/memory.test.ts`.
        #[test]
        fn says_what_it_wrote_once_it_has_run_and_reads_the_side_again() {
            let context = context_with("compare.copy-document");
            let answers = args("right", Some(json!({ "id": int(4), "kind": "only-right" })), json!({}));
            let planned = plan_of(&decided(plan(&context, &answers)));
            assert_eq!(
                planned["after"],
                json!([
                    { "kind": "notify", "level": "success", "text": "Deleted 1 in Production › shop.orders." },
                    { "kind": "refresh", "connection": "c-prod" },
                ])
            );
            assert_eq!(
                decided(after_replies(&context, &answers, &[json!({ "deletedCount": int(1) })])),
                planned["after"]
            );
        }

        #[test]
        fn refuses_a_source_document_deleted_since_the_comparison_and_an_id_no_longer_among_the_differences() {
            let context = context_with("compare.copy-document");
            assert_eq!(
                refusal(plan(&context, &with(only_left_4(), "source", json!([])))),
                json!({ "code": "compare.copy-document/stale", "message": "Nothing to change: compare again." })
            );
            assert_eq!(refusal(plan(&context, &args("right", None, json!({}))))["code"], "compare.copy-document/stale");
        }

        #[test]
        fn refuses_while_a_comparison_runs() {
            let answers =
                args("right", Some(json!({ "id": int(7), "kind": "only-right" })), json!({ "comparing": true }));
            assert_eq!(
                refusal(plan(&context_with("compare.copy-document"), &answers)),
                json!({ "code": "compare.copy-document/comparing", "message": "Wait for the comparison to finish." })
            );
        }
    }
}
