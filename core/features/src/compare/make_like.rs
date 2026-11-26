//! Ported from `src/features/compare/make-like.ts`
//! Feature: compare.make-like
//!
//! Makes one side like the other for every difference of the comparison, not only those the list shows: the documents
//! missing on that side are inserted and the different ones replaced, whole as they are on the other side, 500 a
//! `bulkWrite`; then, when the user chose so, the documents found only on that side are deleted, 500 a `deleteMany`.
//! The source documents are read by `_id` before the confirmation (Q36). Nothing is published for redis-oplog.
//!
//! Started with `{ left, right, to, differences, comparing }`: the two sides, the side made like the other (`to`),
//! every difference of the page's last comparison (`compare.read`, in its order; none after **⇄**), and whether a
//! comparison runs.

use super::read_details::documents_args;
use super::text::{self, documents_text};
use super::types::{
    Difference, DifferenceKind, Side, id_key, id_of_document, only_on, other_side, read_differences, side_text,
};
use super::writes::steps::{
    WriteStart, copy_steps, delete_steps, documents_in_order, kept_of, planned_after, refused_target, target_place,
    write_sides, write_start,
};
use crate::document::write::undo_note::{undo_note_of, undo_of};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, ask, need_read, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::text_units::group_thousands;
use std::collections::HashSet;

pub use super::writes::steps::after_replies;

/// The `_id`s each part of the write takes: missing on the side written, different, only on the side written.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct MakeLikeIds {
    /// Inserted: missing on the side written.
    pub inserts: Vec<Json>,
    /// Replaced: different.
    pub replaces: Vec<Json>,
    /// Deleted when the user chooses so: only on the side written.
    pub deletes: Vec<Json>,
}

/// The `_id`s of the differences, by what writing `to` does with them, in the order of the comparison.
#[must_use]
pub fn make_like_ids(differences: &[Difference], to: Side) -> MakeLikeIds {
    let of = |kind: DifferenceKind| -> Vec<Json> {
        differences.iter().filter(|each| each.kind == kind).map(|each| each.id.clone()).collect()
    };
    MakeLikeIds {
        inserts: of(only_on(other_side(to))),
        replaces: of(DifferenceKind::Different),
        deletes: of(only_on(to)),
    }
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

/// The question whether the documents only on the side written are deleted too.
fn deletes_question(to: Side, count: u64) -> Question {
    Question {
        title: if to == Side::Right { text::bulk::RIGHT_LIKE_LEFT } else { text::bulk::LEFT_LIKE_RIGHT }.to_owned(),
        text: None,
        button: text::writes::NEXT.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "deletes".to_owned(),
            label: text::writes::can_also_delete(count, to),
            choices: vec![choice("keep", text::writes::KEEP_THEM), choice("delete", text::writes::DELETE_THEM)],
            default: Some("keep".to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    }
}

fn count_of(items: &[Json]) -> u64 {
    items.len() as u64
}

/// `insert 3, replace 2`: the parts of the copy that are not zero.
fn copy_parts(inserts: u64, replaces: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let thousands = |count: u64| group_thousands(count as f64);
    let parts = [
        if inserts > 0 { format!("insert {}", thousands(inserts)) } else { String::new() },
        if replaces > 0 { format!("replace {}", thousands(replaces)) } else { String::new() },
    ];
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
}

/// What is written, once the source documents are read.
struct Written {
    inserted: Vec<Json>,
    replaced: Vec<Json>,
    deleted: Vec<Json>,
}

fn danger_of(start: &WriteStart, place: &str, written: &Written) -> Danger {
    let (inserted, replaced, deleted) =
        (count_of(&written.inserted), count_of(&written.replaced), count_of(&written.deleted));
    let copies = inserted + replaced;
    let lines = [
        text::writes::many_question(start.to, place),
        if copies > 0 {
            text::writes::copies(&copy_parts(inserted, replaced), copies, other_side(start.to))
        } else {
            String::new()
        },
        if deleted > 0 { text::writes::deletes(deleted, start.to) } else { String::new() },
    ];
    Danger::Confirm {
        text: lines.into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n"),
        button: if copies > 0 { text::writes::APPLY } else { text::writes::DELETE }.to_owned(),
    }
}

/// What is written, once the source documents are read: those no longer there are left out.
fn written_of(ids: &MakeLikeIds, source: Option<&Json>, deleting: bool) -> (Written, Vec<Json>) {
    let copied: Vec<Json> = ids.inserts.iter().chain(&ids.replaces).cloned().collect();
    let documents = documents_in_order(source, &copied);
    let found: HashSet<String> = documents.iter().map(|document| id_key(&id_of_document(document))).collect();
    let kept = |list: &[Json]| -> Vec<Json> { list.iter().filter(|id| found.contains(&id_key(id))).cloned().collect() };
    let written = Written {
        inserted: kept(&ids.inserts),
        replaced: kept(&ids.replaces),
        deleted: if deleting { ids.deletes.clone() } else { Vec::new() },
    };
    (written, documents)
}

/// Feature: compare.make-like — the guard, the question on the deletes, the read of the sources, then the plan.
///
/// # Errors
/// When it is started without the two sides and the side to write, and when a setting of the undo history is not
/// declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let start = write_start(context, answers)?;
    let sides = write_sides(context, &start);
    let (target, source) = (&sides.target, &sides.source);
    if let Some(refused) = refused_target(target, "compare.make-like/read-only", "compare.make-like/view") {
        return Ok(refused);
    }
    if start.comparing {
        return Ok(refuse("compare.make-like/comparing", text::refusals::COMPARING));
    }
    let differences = read_differences(start.args.get("differences").unwrap_or(&Json::Null));
    let ids = make_like_ids(&differences, start.to);
    let copies = ids.inserts.len() + ids.replaces.len();
    if copies + ids.deletes.len() == 0 {
        return Ok(refuse("compare.make-like/stale", text::refusals::STALE));
    }
    if copies > 0 && !ids.deletes.is_empty() && !answers.contains_key("deletes") {
        return Ok(ask(deletes_question(start.to, count_of(&ids.deletes))));
    }
    if copies > 0 && !answers.contains_key("source") {
        let copied: Vec<Json> = ids.inserts.iter().chain(&ids.replaces).cloned().collect();
        let read = documents_args(&start.left, &start.right, other_side(start.to), &copied);
        return Ok(need_read("source", "compare.read-details", read));
    }
    let deleting = copies == 0 || answers.get("deletes").and_then(Json::as_str) == Some("delete");
    let (written, documents) = written_of(&ids, answers.get("source"), deleting);
    let touched: Vec<Json> =
        written.inserted.iter().chain(&written.replaced).chain(&written.deleted).cloned().collect();
    if touched.is_empty() {
        return Ok(refuse("compare.make-like/stale", text::refusals::STALE));
    }
    let kept = kept_of(&target.side, &touched);
    let mut steps = copy_steps(&target.side, &documents);
    steps.extend(delete_steps(&target.side, &written.deleted));
    Ok(run(Plan {
        title: text::writes::title(&side_text(source)),
        steps,
        danger: danger_of(&start, &side_text(target), &written),
        touches: Some(documents_text(count_of(&touched))),
        undo: undo_of(&undo_note_of(&target_place(context, target), &context.state.settings, &kept)?, &kept),
        publishes: false,
        after: planned_after(
            target,
            count_of(&written.inserted) + count_of(&written.replaced),
            count_of(&written.deleted),
        ),
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "compare.make-like", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::testing::{
        context_on, context_with, int, left_side, local, production, production_read_only, right_side,
    };
    use crate::connection::testing::{assert_match, decided, plan_of};
    use datardo_shared::feature::{Reply, first_answers};
    use datardo_shared::json::to_json;
    use serde_json::json;

    fn differences(kind: DifferenceKind, count: i64, from: i64) -> Vec<Difference> {
        (0..count).map(|index| Difference { id: int(from + index), kind }).collect()
    }

    fn mixed() -> Vec<Difference> {
        let mut all = differences(DifferenceKind::OnlyLeft, 3, 1);
        all.extend(differences(DifferenceKind::Different, 2, 10));
        all.extend(differences(DifferenceKind::OnlyRight, 4, 20));
        all
    }

    fn args_to(given: &[Difference], more: Json, to: &str) -> Answers {
        let mut answers = first_answers(json!({
            "left": left_side(), "right": right_side(), "to": to, "differences": to_json(given),
        }));
        if let Json::Object(more) = more {
            answers.extend(more);
        }
        answers
    }

    fn args(given: &[Difference], more: Json) -> Answers {
        args_to(given, more, "right")
    }

    /// The documents of the left side for these differences, as `compare.read-details` reads them.
    fn sources(given: &[Difference]) -> Json {
        given
            .iter()
            .filter(|each| each.kind != DifferenceKind::OnlyRight)
            .map(|each| json!({ "_id": each.id, "from": "left" }))
            .collect()
    }

    fn methods_in(answers: &Answers, context: &Context) -> Vec<(String, usize)> {
        let plan = plan_of(&decided(plan(context, answers)));
        plan["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|step| {
                let request = &step["request"];
                let first = &request["arguments"][0];
                let count =
                    first.as_array().map_or_else(|| first["_id"]["$in"].as_array().map_or(0, Vec::len), Vec::len);
                (request["method"].as_str().unwrap_or_default().to_owned(), count)
            })
            .collect()
    }

    fn methods(answers: &Answers) -> Vec<(String, usize)> {
        methods_in(answers, &context_with("compare.make-like"))
    }

    fn method(name: &str, count: usize) -> (String, usize) {
        (name.to_owned(), count)
    }

    fn outcome(answers: &Answers) -> Json {
        decided(plan(&context_with("compare.make-like"), answers))
    }

    fn refusal(outcome: Json) -> Json {
        assert_eq!(outcome["kind"], "refuse", "expected a refusal, got {outcome}");
        json!({ "code": outcome["code"], "message": outcome["message"] })
    }

    mod compare_make_like {
        use super::*;

        #[test]
        fn asks_whether_the_4_documents_only_on_the_right_side_are_deleted_too() {
            let outcome = outcome(&args(&mixed(), json!({})));
            assert_eq!(outcome["kind"], "ask");
            assert_eq!(
                outcome["question"]["fields"],
                json!([{
                    "kind": "pick-one",
                    "key": "deletes",
                    "label": "4 documents only on the right side can also be deleted.",
                    "choices": [{ "value": "keep", "label": "Keep them" }, { "value": "delete", "label": "Delete them" }],
                    "default": "keep",
                }])
            );
        }

        #[test]
        fn reads_the_5_source_documents_by_id_before_the_confirmation() {
            assert_match(
                &outcome(&args(&mixed(), json!({ "deletes": "keep" }))),
                &json!({
                    "kind": "read",
                    "need": { "key": "source", "read": "compare.read-details", "args": { "mode": "documents", "side": "left" } },
                }),
            );
        }

        #[test]
        fn with_keep_them_inserts_the_3_and_replaces_the_2_and_leaves_the_4_on_the_right() {
            let answers = args(&mixed(), json!({ "deletes": "keep", "source": sources(&mixed()) }));
            let plan = plan_of(&outcome(&answers));
            assert_eq!(
                plan["danger"],
                json!({
                    "kind": "confirm",
                    "text": "Make right like left in Production › shop.orders?\ninsert 3, replace 2 documents from the left side.",
                    "button": "Apply",
                })
            );
            assert_eq!(methods(&answers), [method("bulkWrite", 5)]);
            let ids: Vec<Json> = plan["steps"][0]["request"]["arguments"][0]
                .as_array()
                .into_iter()
                .flatten()
                .map(|each| each["replaceOne"]["filter"]["_id"].clone())
                .collect();
            assert_eq!(ids, [int(1), int(2), int(3), int(10), int(11)]);
        }

        #[test]
        fn with_delete_them_also_deletes_the_4_after_the_copies() {
            let answers = args(&mixed(), json!({ "deletes": "delete", "source": sources(&mixed()) }));
            assert_match(
                &plan_of(&outcome(&answers))["danger"],
                &json!({
                    "text": "Make right like left in Production › shop.orders?\ninsert 3, replace 2 documents from the left side.\ndelete 4 documents only on the right side.",
                    "button": "Apply",
                }),
            );
            assert_eq!(methods(&answers), [method("bulkWrite", 5), method("deleteMany", 4)]);
        }

        #[test]
        fn asks_nothing_and_only_deletes_when_there_is_nothing_to_copy_with_the_button_delete() {
            let answers = args(&differences(DifferenceKind::OnlyRight, 4, 20), json!({}));
            let done = plan_of(&outcome(&answers));
            let text = done["danger"]["text"].as_str().unwrap_or_default();
            assert!(text.ends_with("delete 4 documents only on the right side."), "{text}");
            assert_eq!(done["danger"]["button"], "Delete");
            assert_eq!(methods(&answers), [method("deleteMany", 4)]);
        }

        #[test]
        fn asks_nothing_before_reading_when_nothing_is_only_on_the_side_written() {
            let answers = args(&differences(DifferenceKind::OnlyLeft, 3, 1), json!({}));
            assert_eq!(outcome(&answers)["kind"], "read");
        }

        #[test]
        fn writes_no_document_that_compare_equality_counts_identical() {
            let left = json!([
                { "_id": int(1), "a": int(1), "updatedAt": int(1) },
                { "_id": int(2), "a": int(1) },
            ]);
            let right = json!([
                { "_id": int(1), "a": int(1), "updatedAt": int(2) },
                { "_id": int(2), "a": int(2) },
            ]);
            let options = json!({ "filter": "", "ignore": "updatedAt", "ignoreOrder": true, "numbersByValue": true });
            let read_args = json!({ "left": left_side(), "right": right_side(), "options": options });
            let result = crate::compare::read::parse(&[Reply::Mongo(left.clone()), Reply::Mongo(right)], &read_args)
                .unwrap_or_else(|failure| panic!("{failure}"));
            assert_eq!(result["differences"], json!([{ "id": int(2), "kind": "different" }]));
            let found = read_differences(&result["differences"]);
            assert_eq!(methods(&args(&found, json!({ "source": [left[1].clone()] }))), [method("bulkWrite", 1)]);
        }

        #[test]
        fn writes_the_differences_beyond_the_300_the_list_shows_1_200_as_bulkwrites_of_500_500_and_200() {
            let many = differences(DifferenceKind::OnlyLeft, 1200, 0);
            assert_eq!(
                methods(&args(&many, json!({ "source": sources(&many) }))),
                [method("bulkWrite", 500), method("bulkWrite", 500), method("bulkWrite", 200)]
            );
        }

        #[test]
        fn is_one_operation_of_the_undo_history_with_10_000_documents_or_fewer_and_says_it_cannot_be_undone_beyond() {
            let answers = args(&mixed(), json!({ "deletes": "delete", "source": sources(&mixed()) }));
            assert_match(&plan_of(&outcome(&answers))["undo"], &json!({ "keeps": { "kind": "ids", "count": 9 } }));
            let small = context_on(
                "compare.make-like",
                &[local(), production()],
                json!({ "datardo.undo.maxDocumentsPerOperation": 5 }),
            );
            assert_eq!(
                plan_of(&decided(plan(&small, &answers)))["undo"],
                json!({ "cannot": "This can't be undone: the undo history keeps operations of up to 5 documents." })
            );
            assert_eq!(plan_of(&outcome(&answers))["publishes"], false);
        }

        #[test]
        fn refuses_a_read_only_side_written_a_view_a_running_comparison_and_differences_no_longer_there() {
            let read_only = context_on("compare.make-like", &[local(), production_read_only()], json!({}));
            assert_eq!(
                refusal(decided(plan(&read_only, &args(&mixed(), json!({})))))["code"],
                "compare.make-like/read-only"
            );
            let mut right_view = right_side();
            right_view["view"] = json!(true);
            let view =
                first_answers(json!({ "left": left_side(), "right": right_view, "to": "right", "differences": [] }));
            assert_eq!(refusal(outcome(&view))["code"], "compare.make-like/view");
            let comparing = first_answers(json!({
                "left": left_side(), "right": right_side(), "to": "right", "differences": [], "comparing": true,
            }));
            assert_eq!(
                refusal(outcome(&comparing)),
                json!({ "code": "compare.make-like/comparing", "message": "Wait for the comparison to finish." })
            );
            assert_eq!(
                refusal(outcome(&args(&[], json!({})))),
                json!({ "code": "compare.make-like/stale", "message": "Nothing to change: compare again." })
            );
        }

        #[test]
        fn makes_the_left_side_like_the_right_one_too() {
            let right_sources: Json = mixed()
                .iter()
                .filter(|each| each.kind != DifferenceKind::OnlyLeft)
                .map(|each| json!({ "_id": each.id }))
                .collect();
            let answers = args_to(&mixed(), json!({ "deletes": "keep", "source": right_sources }), "left");
            assert_match(
                &plan_of(&outcome(&answers))["danger"],
                &json!({
                    "text": "Make left like right in Local › shop.orders?\ninsert 4, replace 2 documents from the right side.",
                }),
            );
        }

        #[test]
        fn says_what_was_written_and_deleted() {
            let answers = args(&mixed(), json!({ "deletes": "delete" }));
            let replies =
                [json!({ "upsertedCount": int(3), "matchedCount": int(2) }), json!({ "deletedCount": int(4) })];
            assert_eq!(
                decided(after_replies(&context_with("compare.make-like"), &answers, &replies))[0]["text"],
                "Wrote 5 documents, deleted 4 in Production › shop.orders."
            );
        }
    }
}
