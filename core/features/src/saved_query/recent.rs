//! Ported from `src/features/saved-query/recent.ts`
//! Feature: saved-query.recent
//!
//! Remembers each query or pipeline that ran without an error for its collection, so that the last ones can be run
//! again without having been saved: at most 50, newest first, each once. It is started by `query.run`,
//! `aggregate.run` and `aggregate.write-output` once a find or a pipeline has ended without an error, with
//! `{ connection, database, collection, query }`, the query as `saved-query` writes it (`read_query_text`).
//!
//! Two queries are the same when their texts parse to the same values (`query.parse`, here the mongosh reader of the
//! pipeline editor), so that spaces, quotes and line breaks do not count; a text that does not parse is compared as
//! text. A find and a pipeline are never the same.

use super::list::{CollectionQueries, RECENT_KEPT};
use super::text;
use super::types::{
    CollectionScope, QueryText, RecentQuery, Stage, app_step, arguments_of, is_empty_find, kept_query, nothing_to_do,
    read_query_text, recent_json, scope_json, scope_of, scope_path,
};
use crate::aggregate::mongosh::helpers::no_makers;
use crate::aggregate::mongosh::parse::value_of;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, need_read, run,
};
use datardo_shared::js::{js_trim, json_text};
use datardo_shared::json::Json;

/// The text of a query part as it is compared: its value when it parses, else its text without the spaces around.
fn comparable(source: &str) -> String {
    let trimmed = js_trim(source);
    if trimmed.is_empty() {
        return String::new();
    }
    // A helper that needs what a context gives (the time of `ISODate()`) cannot be read without it: the text is then
    // compared as it is, which is what a text that does not parse gets.
    match value_of(trimmed, &mut no_makers()) {
        Ok(value) => format!("value {}", json_text(&value)),
        Err(_) => format!("text {trimmed}"),
    }
}

fn same_stage(first: &Stage, second: &Stage) -> bool {
    js_trim(&first.name) == js_trim(&second.name)
        && first.enabled == second.enabled
        && comparable(&first.body) == comparable(&second.body)
}

/// Whether two queries are the same query, whatever their spaces, quotes and line breaks.
#[must_use]
pub fn same_query(first: &QueryText, second: &QueryText) -> bool {
    match (first, second) {
        (QueryText::Find(first), QueryText::Find(second)) => {
            // A missing collation or hint is an empty one (Mongoster 0.11.0's `sameQuery`).
            comparable(&first.filter) == comparable(&second.filter)
                && comparable(&first.sort) == comparable(&second.sort)
                && comparable(&first.projection) == comparable(&second.projection)
                && comparable(&first.collation) == comparable(&second.collation)
                && comparable(&first.hint) == comparable(&second.hint)
        }
        (QueryText::Pipeline(first), QueryText::Pipeline(second)) => {
            first.stages.len() == second.stages.len()
                && first.stages.iter().zip(&second.stages).all(|(stage, other)| same_stage(stage, other))
        }
        _ => false,
    }
}

/// Whether a query is kept among the recent ones: a find with something typed, a pipeline with an enabled stage.
#[must_use]
pub fn is_remembered(query: &QueryText) -> bool {
    match query {
        QueryText::Find(find) => !is_empty_find(find),
        QueryText::Pipeline(pipeline) => pipeline.stages.iter().any(|stage| stage.enabled),
    }
}

/// The recent queries with one more first: the same one older is removed, and the oldest beyond 50 dropped.
#[must_use]
pub fn with_recent(recent: &[RecentQuery], added: RecentQuery) -> Vec<RecentQuery> {
    let others: Vec<RecentQuery> =
        recent.iter().filter(|each| !same_query(&each.query, &added.query)).cloned().collect();
    std::iter::once(added).chain(others).take(RECENT_KEPT).collect()
}

/// The app step that sets the recent queries of a collection.
#[must_use]
pub fn recent_step(scope: &CollectionScope, recent: &[RecentQuery], step_text: String) -> AppStep {
    let mut args = scope_json(scope);
    args.insert("recent".to_owned(), Json::Array(recent.iter().map(recent_json).collect()));
    app_step("saved-query.set-recent", Json::Object(args), step_text)
}

/// The queries of the collection, from `saved-query.list`, once read.
#[must_use]
pub fn list_answer(answers: &Answers) -> Option<CollectionQueries> {
    serde_json::from_value(answers.get("list")?.clone()).ok()
}

/// Reads the queries of the collection (`saved-query.list`), under the key `list`.
#[must_use]
pub fn read_list(scope: &CollectionScope) -> Outcome {
    need_read("list", "saved-query.list", Json::Object(scope_json(scope)))
}

/// Feature: saved-query.recent — `add the query to the recent queries of Local / shop / orders`.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let scope = scope_of(context, answers);
    let query = read_query_text(arguments_of(answers).get("query"));
    let (Some(scope), Some(query)) = (scope, query) else {
        return Ok(nothing_to_do(text::recent::TITLE, text::recent::CANNOT_UNDO));
    };
    if !is_remembered(&query) {
        return Ok(nothing_to_do(text::recent::TITLE, text::recent::CANNOT_UNDO));
    }
    let Some(list) = list_answer(answers) else {
        return Ok(read_list(&scope));
    };
    let recent = with_recent(&list.recent, RecentQuery { query: kept_query(&query), at: context.now });
    Ok(run(Plan {
        title: text::recent::TITLE.to_owned(),
        steps: vec![Step::App(recent_step(&scope, &recent, text::recent::add(&scope_path(&scope))))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::recent::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.recent", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_recent {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::saved_query::testing::{
            answers_with, answers_with_more, app_args, context_on_local, find, list_json, now, paid, pipeline, plan_of,
            query_args, step_texts,
        };
        use crate::saved_query::types::{FindText, query_json};
        use datardo_shared::json::js_number;
        use serde_json::json;

        fn recent_after(outcome: &Outcome) -> Json {
            app_args(outcome, "saved-query.set-recent").get("recent").cloned().unwrap_or(Json::Null)
        }

        fn recent(query: &QueryText, at: f64) -> Json {
            json!({ "query": query_json(query), "at": js_number(at) })
        }

        fn planned(answers: &Answers) -> Outcome {
            plan(&context_on_local("saved-query.recent"), answers).unwrap()
        }

        #[test]
        fn reads_the_queries_of_the_collection_then_puts_the_query_that_ran_first_on_local_shop_orders_only() {
            let answers = answers_with(&query_args(&paid()));
            assert_json(
                &planned(&answers),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "list",
                        "read": "saved-query.list",
                        "args": { "connection": "c-local", "database": "shop", "collection": "orders" },
                    },
                }),
            );
            let outcome =
                planned(&answers_with_more(&query_args(&paid()), &json!({ "list": list_json(vec![], vec![]) })));
            assert_eq!(step_texts(&outcome), ["add the query to the recent queries of Local / shop / orders"]);
            assert_match(
                &app_args(&outcome, "saved-query.set-recent"),
                &json!({ "connection": "c-local", "database": "shop", "collection": "orders" }),
            );
            assert_eq!(recent_after(&outcome), json!([recent(&paid(), now())]));
            assert_json(&plan_of(&outcome).danger, &json!({ "kind": "none" }));
        }

        #[test]
        fn keeps_one_recent_query_when_status_paid_runs_after_status_paid_the_new_text_first() {
            let list = list_json(
                vec![],
                vec![
                    RecentQuery { query: paid(), at: now() - 5000.0 },
                    RecentQuery { query: find("{ a: 1 }", "", ""), at: now() - 9000.0 },
                ],
            );
            let again = find("{status:'paid'}", "", "");
            let outcome = planned(&answers_with_more(&query_args(&again), &json!({ "list": list })));
            assert_eq!(
                recent_after(&outcome),
                json!([recent(&again, now()), recent(&find("{ a: 1 }", "", ""), now() - 9000.0)])
            );
        }

        fn mario(collation: &str, hint: &str) -> QueryText {
            QueryText::Find(FindText::new("{ name: \"mario\" }", "", "").with_options(collation, hint))
        }

        #[test]
        fn keeps_a_find_with_its_collation_and_its_hint_apart_from_the_find_alone_and_once_whatever_its_spaces() {
            let with_both = mario("{ locale: \"it\", strength: 1 }", "by_city");
            let list = list_json(vec![], vec![RecentQuery { query: mario("", ""), at: now() - 5000.0 }]);
            let outcome = planned(&answers_with_more(&query_args(&with_both), &json!({ "list": list })));
            let kept = recent_after(&outcome);
            assert_eq!(kept.as_array().map(Vec::len), Some(2));
            assert_eq!(
                kept[0]["query"],
                json!({ "kind": "find", "filter": "{ name: \"mario\" }", "sort": "", "projection": "",
                        "collation": "{ locale: \"it\", strength: 1 }", "hint": "by_city" })
            );
            let list = list_json(vec![], vec![RecentQuery { query: with_both, at: now() - 5000.0 }]);
            let again = mario("{locale:'it',strength:1}", "by_city");
            let outcome = planned(&answers_with_more(&query_args(&again), &json!({ "list": list })));
            assert_eq!(recent_after(&outcome), json!([recent(&again, now())]));
        }

        #[test]
        fn takes_a_recent_find_kept_without_a_collation_and_a_hint_as_one_run_with_both_empty() {
            let before: Json = json!({ "kind": "find", "filter": "{ name: \"mario\" }", "sort": "", "projection": "" });
            let kept = read_query_text(Some(&before)).unwrap();
            assert!(same_query(&kept, &mario("", "  ")));
            assert_eq!(query_json(&mario("", "")), before);
        }

        #[test]
        fn adds_a_find_with_only_the_collation() {
            let only = QueryText::Find(FindText::new("", "", "").with_options("{ locale: \"it\" }", ""));
            assert!(is_remembered(&only));
            let outcome =
                planned(&answers_with_more(&query_args(&only), &json!({ "list": list_json(vec![], vec![]) })));
            assert_eq!(recent_after(&outcome), json!([recent(&only, now())]));
        }

        #[test]
        fn adds_a_second_recent_query_when_the_same_filter_runs_with_another_sort() {
            let list = list_json(vec![], vec![RecentQuery { query: paid(), at: now() - 5000.0 }]);
            let outcome = planned(&answers_with_more(
                &query_args(&find("{ status: \"paid\" }", "{ a: -1 }", "")),
                &json!({ "list": list }),
            ));
            assert_eq!(recent_after(&outcome).as_array().map(Vec::len), Some(2));
        }

        #[test]
        fn keeps_50_a_51st_that_is_new_drops_the_one_that_ran_longest_ago() {
            let fifty: Vec<RecentQuery> = (0..50)
                .map(|index| RecentQuery {
                    query: find(&format!("{{ n: {index} }}"), "", ""),
                    at: now() - f64::from(index) - 1.0,
                })
                .collect();
            let outcome =
                planned(&answers_with_more(&query_args(&paid()), &json!({ "list": list_json(vec![], fifty) })));
            let after = recent_after(&outcome);
            let after = after.as_array().unwrap();
            assert_eq!(after.len(), 50);
            assert_eq!(after[0]["query"], query_json(&paid()));
            assert!(
                !after.iter().any(|each| each["query"]["kind"] == "find" && each["query"]["filter"] == "{ n: 49 }")
            );
        }

        #[test]
        fn adds_neither_a_find_with_everything_empty_nor_a_pipeline_whose_stages_are_all_disabled() {
            for query in [find("  ", "", "\n"), pipeline(&[("$match", "{}", false), ("$sort", "{ a: 1 }", false)])] {
                let outcome =
                    planned(&answers_with_more(&query_args(&query), &json!({ "list": list_json(vec![], vec![]) })));
                assert!(plan_of(&outcome).steps.is_empty());
            }
        }

        #[test]
        fn keeps_a_pipeline_with_its_disabled_stage_still_disabled_and_its_names_trimmed_bodies_as_typed() {
            let query = pipeline(&[(" $match ", "{ a: 1 } ", true), ("$sort", "{ a: 1 }", false)]);
            let outcome =
                planned(&answers_with_more(&query_args(&query), &json!({ "list": list_json(vec![], vec![]) })));
            assert_eq!(
                recent_after(&outcome)[0]["query"],
                query_json(&pipeline(&[("$match", "{ a: 1 } ", true), ("$sort", "{ a: 1 }", false)]))
            );
        }

        #[test]
        fn keeps_a_find_without_the_spaces_around_its_texts() {
            let outcome = planned(&answers_with_more(
                &query_args(&find("  { a: 1 }\n", " { b: 1 } ", "")),
                &json!({ "list": list_json(vec![], vec![]) }),
            ));
            assert_eq!(recent_after(&outcome)[0]["query"], query_json(&find("{ a: 1 }", "{ b: 1 }", "")));
        }

        #[test]
        fn is_on_the_connection_it_ran_on_only() {
            let mut args = query_args(&paid());
            args["connection"] = json!("c-prod");
            let outcome = planned(&answers_with_more(&args, &json!({ "list": list_json(vec![], vec![]) })));
            assert_eq!(step_texts(&outcome), ["add the query to the recent queries of Production / shop / orders"]);
        }

        #[test]
        fn compares_queries_by_their_values_a_find_and_a_pipeline_are_never_the_same() {
            let one = |filter: &str| find(filter, "", "");
            let stages = |stages: &[(&str, &str, bool)]| pipeline(stages);
            assert!(same_query(&find("{a:1}", "{ b: -1 }", ""), &find("{ \"a\": 1 }", "{'b':-1}", "")));
            assert!(!same_query(&one("{ a: 1, b: 2 }"), &one("{ b: 2, a: 1 }")));
            assert!(same_query(&one("{ a: "), &one(" { a: ")));
            assert!(!same_query(&one("{ a: "), &one("{ b: ")));
            assert!(!same_query(&one("{}"), &stages(&[("$match", "{}", true)])));
            assert!(same_query(&stages(&[("$match", "{a:1}", true)]), &stages(&[(" $match", "{ a: 1 }", true)])));
            assert!(!same_query(&stages(&[("$match", "{a:1}", true)]), &stages(&[("$match", "{a:1}", false)])));
            assert!(!same_query(
                &stages(&[("$match", "{a:1}", true)]),
                &stages(&[("$match", "{a:1}", true), ("$limit", "1", true)])
            ));
        }

        #[test]
        fn moves_a_query_that_was_there_to_the_front_instead_of_keeping_it_twice() {
            let older = RecentQuery { query: paid(), at: 1.0 };
            let moved = with_recent(&[older], RecentQuery { query: find("{status:\"paid\"}", "", ""), at: 2.0 });
            assert_json(&moved, &json!([recent(&find("{status:\"paid\"}", "", ""), 2.0)]));
        }
    }
}
