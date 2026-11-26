//! Ported from `src/features/structure/apply.ts`
//! Feature: structure.apply
//!
//! Makes the right database like the left one for one difference, the differences of one collection, or all of them
//! (`args.chosen`, every difference when absent), after a confirmation that lists the commands. The steps run in the
//! order of the script, each sent as a `runCommand` and shown as the script writes it, in one group per difference:
//! a step that fails stops the remaining steps of its difference only (D31). Several differences with steps that drop
//! something and steps that do not ask first whether to apply the drops; one difference always applies all its steps.
//! Dropping a collection with its documents is destructive (D36): the user types its name, or the right database's
//! when several are dropped. Started with the arguments of the page (`model/arguments.rs`).

use super::model::apply_plan::{
    RunningStep, commands_text, confirmation_lines, dropped_collections, engine_step, running_steps, step_counts,
};
use super::model::arguments::{
    LastComparison, PageArgs, connection_name, is_read_only, is_same_side, page_args, where_text,
};
use super::model::order::difference_name;
use super::model::replies::failure_of;
use super::model::values::plural;
use super::text;
use super::types::{DifferenceKind, StructureDifference};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, Step, Undo, ask, need_read,
    refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use serde_json::json;

/// The answer that says whether the drops are applied, among several differences.
pub const DROPS_KEY: &str = "drops";

/// The read of the number of documents of the collections dropped with their documents.
pub const COUNTS_KEY: &str = "counts";

fn chosen_differences(args: &PageArgs, comparison: &LastComparison) -> Vec<StructureDifference> {
    comparison
        .differences
        .iter()
        .filter(|difference| {
            difference.kind != DifferenceKind::Same
                && !difference.steps.is_empty()
                && args.chosen.as_ref().is_none_or(|chosen| chosen.contains(&difference.id))
        })
        .cloned()
        .collect()
}

/// The refusal of the start, or the comparison and the differences to apply.
fn checked(context: &Context, args: &PageArgs) -> Result<(LastComparison, Vec<StructureDifference>), Box<Outcome>> {
    let right = args.right.as_ref().or(args.comparison.as_ref().map(|comparison| &comparison.right));
    if let Some(right) = right
        && is_read_only(context, right)
    {
        let message = text::refusals::read_only(&connection_name(context, right));
        return Err(Box::new(refuse("structure.apply/read-only", message)));
    }
    if args.comparing {
        return Err(Box::new(refuse("structure.apply/comparing", text::refusals::COMPARING)));
    }
    let Some(comparison) = &args.comparison else {
        return Err(Box::new(refuse("structure.apply/stale", text::refusals::STALE)));
    };
    let moved = (args.left.is_some() && !is_same_side(args.left.as_ref(), Some(&comparison.left)))
        || (args.right.is_some() && !is_same_side(args.right.as_ref(), Some(&comparison.right)));
    let chosen = if moved { Vec::new() } else { chosen_differences(args, comparison) };
    if chosen.is_empty() {
        return Err(Box::new(refuse("structure.apply/stale", text::refusals::STALE)));
    }
    let counts = step_counts(&chosen);
    if counts.changes == 0 && counts.drops == 0 {
        return Err(Box::new(refuse("structure.apply/no-command", text::refusals::NO_COMMAND)));
    }
    Ok((comparison.clone(), chosen))
}

fn drops_question(chosen: &[StructureDifference]) -> Outcome {
    let choice = |value: &str, label: &str| Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description: None,
        color: None,
        element: None,
    };
    ask(Question {
        title: text::apply::QUESTION.to_owned(),
        text: Some(text::apply::drops(step_counts(chosen).drops, &commands_text(chosen, true))),
        button: text::apply::NEXT.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: DROPS_KEY.to_owned(),
            label: text::apply::QUESTION.to_owned(),
            choices: vec![
                choice("without", text::apply::WITHOUT_DROPS),
                choice("including", text::apply::INCLUDING_DROPS),
            ],
            default: Some("without".to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// Whether the drops are applied: always for one difference, and when every step drops something; else as answered.
fn drops_of(chosen: &[StructureDifference], answers: &Answers) -> bool {
    chosen.len() == 1 || step_counts(chosen).changes == 0 || answers.get(DROPS_KEY) == Some(&json!("including"))
}

fn button_of(single: bool, chosen: &[StructureDifference], drops: bool) -> &'static str {
    let counts = step_counts(chosen);
    let dropping = drops && counts.drops > 0;
    match (single, dropping, counts.changes > 0) {
        (_, false, _) => text::apply::APPLY,
        (true, true, true) => text::apply::APPLY_AND_DROP,
        (true, true, false) => text::apply::DROP,
        (false, true, true) => text::apply::APPLY_INCLUDING_DROPS,
        (false, true, false) => text::apply::APPLY_DROPS,
    }
}

/// A count of documents the read gave, when it is a number. A count is a whole number that is not negative; another
/// number is said without it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn count_of(value: Option<&Json>) -> Option<u64> {
    let count = value?.as_f64()?;
    (count >= 0.0 && count.fract() == 0.0 && count < 1e19).then_some(count as u64)
}

fn lost_lines(dropped: &[String], counts: Option<&Json>) -> Vec<String> {
    let known = counts.and_then(Json::as_object);
    dropped.iter().map(|name| text::apply::lost(name, count_of(known.and_then(|known| known.get(name))))).collect()
}

struct Decision<'a> {
    context: &'a Context,
    comparison: LastComparison,
    chosen: Vec<StructureDifference>,
    drops: bool,
    counts: Option<&'a Json>,
}

fn danger_of(decided: &Decision<'_>, steps: &[RunningStep<'_>], question: &str) -> Danger {
    let dropped = dropped_collections(steps);
    let lines = confirmation_lines(&decided.chosen, decided.drops, &lost_lines(&dropped, decided.counts));
    let body = std::iter::once(question.to_owned()).chain(lines).collect::<Vec<_>>().join("\n");
    let button = button_of(decided.chosen.len() == 1, &decided.chosen, decided.drops).to_owned();
    if dropped.is_empty() {
        return Danger::Confirm { text: body, button };
    }
    let name = if dropped.len() == 1 {
        dropped.first().cloned().unwrap_or_default()
    } else {
        decided.comparison.right.database.clone()
    };
    Danger::Destructive { text: body, button, name }
}

fn planned(decided: &Decision<'_>) -> Outcome {
    let Decision { context, comparison, chosen, drops, .. } = decided;
    let right = where_text(context, &comparison.right);
    let title = match chosen.as_slice() {
        [one] => text::apply::title_one(&right, &difference_name(one)),
        _ => text::apply::title_many(&right, &where_text(context, &comparison.left)),
    };
    let steps = running_steps(chosen, *drops);
    let connection = ConnectionId::from(comparison.right.connection.as_str());
    let count = u64::try_from(steps.len()).unwrap_or(u64::MAX);
    run(Plan {
        steps: steps
            .iter()
            .map(|step| Step::Engine(engine_step(step, &connection, &comparison.right.database)))
            .collect(),
        danger: danger_of(decided, &steps, &format!("{title}?")),
        title,
        touches: Some(plural(count, "change")),
        undo: Undo::Cannot { cannot: text::apply::NOT_RECORDED.to_owned() },
        publishes: false,
        after: vec![After::Refresh { connection: Some(connection) }],
    })
}

/// Asks whether to apply the drops when it must, reads the counts of what is dropped, then gives the plan.
///
/// # Errors
/// Never: what cannot be applied is refused.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = page_args(answers);
    let (comparison, chosen) = match checked(context, &args) {
        Ok(start) => start,
        Err(refused) => return Ok(*refused),
    };
    let counts = step_counts(&chosen);
    if chosen.len() > 1 && counts.changes > 0 && counts.drops > 0 && answers.get(DROPS_KEY).is_none() {
        return Ok(drops_question(&chosen));
    }
    let drops = drops_of(&chosen, answers);
    let dropped = dropped_collections(&running_steps(&chosen, drops));
    if !dropped.is_empty() && !answers.contains_key(COUNTS_KEY) {
        let args = json!({
            "connection": comparison.right.connection,
            "database": comparison.right.database,
            "collections": dropped,
        });
        return Ok(need_read(COUNTS_KEY, "tree.count", args));
    }
    Ok(planned(&Decision { context, comparison, chosen, drops, counts: answers.get(COUNTS_KEY) }))
}

/// What follows the steps, from their replies in the order of the steps (a failure in place of a reply, nothing for a
/// step that did not run): *Applied 6 changes to Production › shop.* or *Nothing was changed in Production › shop.*,
/// then the differences that failed with the server's error; the tree is refreshed when something changed.
#[must_use]
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Vec<After> {
    let args = page_args(answers);
    let Some(comparison) = &args.comparison else {
        return Vec::new();
    };
    let right = where_text(context, &comparison.right);
    let chosen = chosen_differences(&args, comparison);
    let steps = running_steps(&chosen, drops_of(&chosen, answers));
    let mut done: u64 = 0;
    let mut failures: Vec<String> = Vec::new();
    for (at, step) in steps.iter().enumerate() {
        let reply = replies.get(at);
        if let Some(failure) = reply.and_then(failure_of) {
            failures.push(format!("{}: {}", difference_name(step.difference), failure.message));
        } else if reply.is_some() {
            done += 1;
        }
    }
    let failed = u64::try_from(failures.len()).unwrap_or(u64::MAX);
    let mut said =
        vec![if done > 0 { text::apply::applied(done, &right) } else { text::apply::nothing_changed(&right) }];
    if !failures.is_empty() {
        said.push(text::apply::failed(failed, &failures));
    }
    let connection = ConnectionId::from(comparison.right.connection.as_str());
    let mut after = vec![After::Notify {
        level: if failures.is_empty() { Level::Success } else { Level::Warning },
        text: said.join(" "),
        actions: None,
        details: None,
        element: None,
    }];
    if done > 0 {
        after.push(After::Refresh { connection: Some(connection) });
    }
    after
}

/// The feature, as the runner starts it.
pub const APPLY: OperationFeature = OperationFeature { id: "structure.apply", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::structure::testing::{
        checked_call, context_with, difference_of, features_fixture, page_start, plan_of, question_of,
        recorded_differences, refusal_of, worked_example,
    };
    use datardo_shared::feature::EngineStep;
    use datardo_shared::json::to_json;

    fn step_texts(planned: &Plan) -> Vec<String> {
        planned.steps.iter().map(|step| step.text().to_owned()).collect()
    }

    fn engine_steps(planned: &Plan) -> Vec<&EngineStep> {
        planned
            .steps
            .iter()
            .map(|step| match step {
                Step::Engine(step) => step,
                other => panic!("Expected an engine step, got {}", to_json(other)),
            })
            .collect()
    }

    /// The confirmation: its kind, text, button and the name to type.
    fn confirmation(planned: &Plan) -> (&'static str, String, String, Option<String>) {
        match &planned.danger {
            Danger::None => panic!("Expected a confirmation."),
            Danger::Confirm { text, button } => ("confirm", text.clone(), button.clone(), None),
            Danger::Destructive { text, button, name } => {
                ("destructive", text.clone(), button.clone(), Some(name.clone()))
            }
        }
    }

    fn applied(name: &str) -> Outcome {
        checked_call(name, plan)
    }

    mod structure_apply {
        use super::*;

        #[test]
        fn asks_to_apply_an_index_missing_on_the_right_with_apply_and_creates_it_with_its_keys_name_and_options() {
            let outcome = applied("apply.status-index");
            let worked = worked_example();
            let status = difference_of(&worked, "orders", "index", Some("status_1"));
            let started = page_start(&worked, json!({ "chosen": [status.id] }), json!({}));
            assert_eq!(plan(&context_with("structure.apply", None), &started).unwrap(), outcome);
            let planned = plan_of(&outcome);
            assert_eq!(planned.title, "Apply to Production › shop: orders index status_1");
            assert_eq!(
                confirmation(planned),
                (
                    "confirm",
                    [
                        "Apply to Production › shop: orders index status_1?",
                        "1 change: createIndex.",
                        "Index builds can take a while on large collections. These changes can't be undone from the undo history.",
                    ]
                    .join("\n"),
                    "Apply".to_owned(),
                    None
                )
            );
            let steps = engine_steps(planned);
            assert_eq!(steps.len(), 1);
            let step = to_json(steps[0]);
            assert_eq!(step["connection"], json!("c-prod"));
            assert_eq!(step["writes"], json!(true));
            assert_eq!(step["text"], json!("db.getCollection(\"orders\").createIndex({ status: 1 })"));
            assert_eq!(step["group"], json!("orders index status_1"));
            assert_eq!(step["request"]["engine"], json!("mongodb"));
            assert_eq!(step["request"]["database"], json!("shop"));
            assert_eq!(step["request"]["method"], json!("runCommand"));
            assert_eq!(
                step["request"]["arguments"],
                json!([{
                    "createIndexes": "orders",
                    "indexes": [{ "key": { "status": { "$numberInt": "1" } }, "name": "status_1" }],
                }])
            );
        }

        #[test]
        fn asks_with_drop_for_an_index_with_the_same_keys_and_another_name() {
            let outcome = applied("apply.named");
            let planned = plan_of(&outcome);
            let (kind, text, button, _) = confirmation(planned);
            assert_eq!(kind, "confirm");
            assert_eq!(button, "Drop");
            assert!(text.split('\n').any(|line| line == "2 steps drop something: dropIndex, createIndex."));
            assert_eq!(
                step_texts(planned),
                [
                    "db.getCollection(\"orders\").dropIndex(\"status_1\")",
                    "db.getCollection(\"orders\").createIndex({ status: 1 }, { name: \"byStatus\" })",
                ]
            );
        }

        #[test]
        fn asks_apply_all_whether_to_apply_the_drops_apply_without_drops_first() {
            let outcome = applied("apply.question");
            let question = question_of(&outcome);
            assert_eq!(question.title, "Apply all…");
            assert_eq!(question.text.as_deref(), Some("2 steps drop something: drop, dropIndex."));
            assert_eq!(
                to_json(&question.fields),
                json!([{
                    "kind": "pick-one",
                    "key": DROPS_KEY,
                    "label": "Apply all…",
                    "choices": [
                        { "value": "without", "label": "Apply without drops" },
                        { "value": "including", "label": "Apply including drops" },
                    ],
                    "default": "without",
                }])
            );
        }

        #[test]
        fn applies_all_without_drops_creates_and_changes_leaves_what_is_only_on_the_right_never_asks_for_a_name() {
            let outcome = applied("apply.without");
            let planned = plan_of(&outcome);
            assert_eq!(planned.title, "Make Production › shop like Dev › shop");
            assert_eq!(
                step_texts(planned),
                [
                    "db.getCollection(\"orders\").createIndex({ status: 1 })",
                    "db.runCommand({ collMod: \"users\", validator: {} })",
                    "db.createView(\"recent\", \"orders\", [{ $sort: { date: -1 } }])",
                    "db.createView(\"big\", \"recent\", [{ $match: { total: { $gt: 100 } } }])",
                ]
            );
            let (kind, text, button, _) = confirmation(planned);
            assert_eq!(kind, "confirm");
            assert_eq!(button, "Apply");
            assert!(!text.contains("drop something"));
        }

        #[test]
        fn applies_all_including_drops_in_the_order_of_the_script_after_reading_how_many_documents_are_lost() {
            let before = applied("apply.including-read");
            assert_eq!(
                to_json(&before),
                json!({
                    "kind": "read",
                    "need": {
                        "key": COUNTS_KEY,
                        "read": "tree.count",
                        "args": { "connection": "c-prod", "database": "shop", "collections": ["legacy"] },
                    },
                })
            );
            let outcome = applied("apply.including");
            let planned = plan_of(&outcome);
            assert_eq!(
                step_texts(planned),
                [
                    "db.getCollection(\"orders\").createIndex({ status: 1 })",
                    "db.runCommand({ collMod: \"users\", validator: {} })",
                    "db.createView(\"recent\", \"orders\", [{ $sort: { date: -1 } }])",
                    "db.createView(\"big\", \"recent\", [{ $match: { total: { $gt: 100 } } }])",
                    "db.getCollection(\"legacy\").drop()",
                    "db.getCollection(\"orders\").dropIndex(\"old_1\")",
                ]
            );
            assert_eq!(
                confirmation(planned),
                (
                    "destructive",
                    [
                        "Make Production › shop like Dev › shop?",
                        "4 changes: createIndex, collMod, createCollection ×2.",
                        "2 steps drop something: drop, dropIndex.",
                        "legacy is dropped with its 1,204 documents and indexes.",
                        "Index builds can take a while on large collections. These changes can't be undone from the undo history.",
                    ]
                    .join("\n"),
                    "Apply including drops".to_owned(),
                    Some("legacy".to_owned())
                )
            );
            let groups: Vec<Option<&str>> = engine_steps(planned).iter().map(|step| step.group.as_deref()).collect();
            assert_eq!(
                groups,
                [
                    Some("orders index status_1"),
                    Some("users options"),
                    Some("recent view"),
                    Some("big view"),
                    Some("legacy collection"),
                    Some("orders index old_1"),
                ]
            );
        }

        #[test]
        fn asks_to_type_legacy_to_drop_the_collection_only_on_the_right_and_says_how_many_documents_it_has() {
            let outcome = applied("apply.legacy");
            let planned = plan_of(&outcome);
            assert_eq!(step_texts(planned), ["db.getCollection(\"legacy\").drop()"]);
            let (kind, text, button, name) = confirmation(planned);
            assert_eq!((kind, button.as_str(), name.as_deref()), ("destructive", "Drop", Some("legacy")));
            assert!(text.contains("legacy is dropped with its 3 documents and indexes."));
        }

        #[test]
        fn asks_to_type_the_name_of_the_right_database_when_several_collections_are_dropped() {
            let outcome = applied("apply.two-dropped");
            let (kind, _, button, name) = confirmation(plan_of(&outcome));
            assert_eq!((kind, button.as_str(), name.as_deref()), ("destructive", "Apply drops", Some("shop")));
        }

        #[test]
        fn asks_for_no_name_to_drop_a_view_an_index_or_a_search_index_only_on_the_right() {
            let differences = recorded_differences("onlyRight");
            let only_right = differences.iter().filter(|each| each.kind == DifferenceKind::OnlyRight);
            assert_eq!(only_right.count(), 3);
            for name in ["apply.only-right-0", "apply.only-right-1", "apply.only-right-2"] {
                let outcome = applied(name);
                assert!(matches!(outcome, Outcome::Run { .. }));
                assert_eq!(confirmation(plan_of(&outcome)).0, "confirm");
            }
        }

        #[test]
        fn asks_nothing_first_when_no_step_drops_something_and_when_every_step_does_apply_drops() {
            let creating = applied("apply.creating");
            assert_eq!(confirmation(plan_of(&creating)).2, "Apply");
            let dropping = applied("apply.dropping");
            let planned = plan_of(&dropping);
            let (kind, _, button, _) = confirmation(planned);
            assert_eq!((kind, button.as_str()), ("confirm", "Apply drops"));
            assert_eq!(step_texts(planned).len(), 2);
        }

        #[test]
        fn applies_the_steps_of_one_difference_all_its_drops_included_with_apply_and_drop() {
            let outcome = applied("apply.recent-read");
            let Outcome::Read { need } = &outcome else { panic!("Expected a read.") };
            assert_eq!(need.args["collections"], json!(["recent"]));
            let outcome = applied("apply.recent");
            let planned = plan_of(&outcome);
            assert_eq!(
                step_texts(planned),
                ["db.getCollection(\"recent\").drop()", "db.createView(\"recent\", \"orders\", [])"]
            );
            assert_eq!(confirmation(planned).2, "Drop");
        }

        #[test]
        fn leaves_out_what_only_a_script_comment_can_solve_and_says_how_many() {
            assert_eq!(
                refusal_of(&applied("apply.collation-refused")),
                (
                    "structure.apply/no-command".to_owned(),
                    "These differences can't be applied by a command: the script says what to do.".to_owned()
                )
            );
            let outcome = applied("apply.collation");
            let planned = plan_of(&outcome);
            assert_eq!(step_texts(planned), ["db.createCollection(\"b\")"]);
            assert!(
                confirmation(planned).1.contains(
                    "1 difference can't be applied by a command and is left out (the script says what to do)."
                )
            );
        }

        #[test]
        fn is_refused_on_a_read_only_right_connection() {
            assert_eq!(
                refusal_of(&applied("apply.read-only")),
                (
                    "structure.apply/read-only".to_owned(),
                    "The connection Production is read-only. Its structure can't be changed.".to_owned()
                )
            );
        }

        #[test]
        fn is_refused_while_a_comparison_runs_and_when_the_differences_are_no_longer_there() {
            assert_eq!(refusal_of(&applied("apply.comparing")).0, "structure.apply/comparing");
            assert_eq!(
                refusal_of(&applied("apply.swapped")),
                ("structure.apply/stale".to_owned(), "Nothing to change: compare again.".to_owned())
            );
            assert_eq!(refusal_of(&applied("apply.gone")).0, "structure.apply/stale");
            assert_eq!(refusal_of(&applied("apply.no-args")).0, "structure.apply/stale");
        }

        #[test]
        fn cannot_be_undone_publishes_nothing_and_refreshes_the_tree() {
            let outcome = applied("apply.status-index");
            let planned = plan_of(&outcome);
            assert_eq!(
                to_json(&planned.undo),
                json!({ "cannot": "These changes can't be undone from the undo history." })
            );
            assert!(!planned.publishes);
            assert_eq!(to_json(&planned.after), json!([{ "kind": "refresh", "connection": "c-prod" }]));
            assert!(confirmation(planned).1.contains("These changes can't be undone from the undo history."));
        }

        #[test]
        fn names_the_differences_that_failed_with_the_server_error_and_what_was_applied() {
            let context = context_with("structure.apply", None);
            for (name, expected) in [
                (
                    "one-failed",
                    json!([
                        {
                            "kind": "notify",
                            "level": "warning",
                            "text": "Applied 3 changes to Production › shop. 1 difference failed: orders index status_1: Index build failed",
                        },
                        { "kind": "refresh", "connection": "c-prod" },
                    ]),
                ),
                (
                    "all-applied",
                    json!([
                        { "kind": "notify", "level": "success", "text": "Applied 4 changes to Production › shop." },
                        { "kind": "refresh", "connection": "c-prod" },
                    ]),
                ),
                (
                    "first-failed",
                    json!([{
                        "kind": "notify",
                        "level": "warning",
                        "text": "Nothing was changed in Production › shop. 1 difference failed: orders index status_1: Index build failed",
                    }]),
                ),
            ] {
                let recorded = &features_fixture()["afterReplies"][name];
                let answers = recorded["answers"].as_object().cloned().unwrap();
                let replies = recorded["replies"].as_array().cloned().unwrap();
                let after = to_json(&after_replies(&context, &answers, &replies));
                assert_eq!(after, recorded["after"], "{name}");
                assert_eq!(after, expected, "{name}");
            }
        }
    }
}
