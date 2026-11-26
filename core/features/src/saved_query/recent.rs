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
            comparable(&first.filter) == comparable(&second.filter)
                && comparable(&first.sort) == comparable(&second.sort)
                && comparable(&first.projection) == comparable(&second.projection)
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
