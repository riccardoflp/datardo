//! Ported from `src/features/explain/run.ts`
//! Feature: explain.run
//!
//! Asks the server for the explain of the query of the bar or of the pipeline, with the verbosity `executionStats`, so
//! that the server runs it to count what it examines. It is sent as the `explain` command, which is what
//! `db.orders.find(…).explain("executionStats")` and `db.orders.explain("executionStats").aggregate(…)` send:
//!
//! - in **Find**: `{ explain: { find: "orders", filter, sort, projection, collation, hint }, verbosity:
//!   "executionStats", maxTimeMS: 60000 }`, with the texts of the query bar as typed, run or not, the collation and
//!   the hint when it has them (`query.find-options`), without the skip and the limit;
//! - in **Aggregate**: `{ explain: { aggregate: "orders", pipeline, cursor: {}, allowDiskUse: true }, verbosity:
//!   "executionStats", maxTimeMS: 60000 }`, with the enabled stages up to the stage shown (`aggregate.build`).
//!
//! The time limit is the query's, `datardo.query.timeLimitSeconds`, since the explain runs the query; none when it is
//! 0. It is on the `explain` command itself: MongoDB 8.2 ignores a `maxTimeMS` inside the command explained. The
//! command explained carries the comment of its run, so that **Cancel** stops it on the server (`runner.cancel`).
//! A query stopped by it is not an error of the command: the server answers with `executionSuccess: false` and its
//! message in the statistics, which [`ExplainResult::failure`] carries.
//!
//! It writes nothing: a pipeline that ends with `$out` or `$merge` is refused before anything is sent. Started with
//! `{ tab?, mode, query?, pipeline? }`: the collection tab (the active one when absent), **Find** or **Aggregate**, the
//! texts of the bar `{ filter, sort, projection }`, and the pipeline as the window sends it (the tab's memory when
//! absent; the index suggestion of a pipeline needs it sent).

use super::suggest_index::suggested_index;
use super::summary::{explain_summary, statistics_of};
use super::text;
use super::types::{ExplainKind, ExplainSummary, IndexKey, JsonDocument};
use crate::aggregate::build::built_pipeline;
use crate::aggregate::edit_as_text::stages_of_editor;
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::mongosh::parse::value_of;
use crate::aggregate::run::whole_json;
use crate::aggregate::types::{
    PipelineEditor, PipelinePlace, editor_of, makers_of, place_of, read_editor, start_args, up_to_index,
};
use crate::query::find_options::{FindOptions, find_options};
use crate::query::run::{insert_find_options, query_time_limit_ms, whole_count};
use crate::runner::kill::with_run_comment;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{
    Context, Decided, Outcome, ReadFeature, ReadRequest, ReadStart, Reply, first_answers, refuse,
};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};

/// The texts of the query bar, as typed; each may be absent.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct QueryTexts {
    /// The filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// The sort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    /// The projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<String>,
    /// The collation (`query.find-options`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collation: Option<String>,
    /// The hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// A field of the query bar that a refusal marks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryField {
    /// The filter.
    Filter,
    /// The sort.
    Sort,
    /// The projection.
    Projection,
    /// The collation.
    Collation,
    /// The hint.
    Hint,
}

/// The query read from the texts of the bar.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Query {
    /// The filter; `{}` when empty.
    pub filter: JsonDocument,
    /// The sort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<JsonDocument>,
    /// The projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<JsonDocument>,
    /// The collation and the hint.
    #[serde(skip)]
    pub options: FindOptions,
}

/// The field of the bar that is not valid, and why.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct InvalidQuery {
    /// The field.
    pub field: QueryField,
    /// Why.
    pub message: String,
}

/// The query read from the texts of the bar, or the field that is not valid and why.
pub type ReadQuery = Result<Query, InvalidQuery>;

/// What the Explain section shows of an explain: its kind, the output kept for **Raw**, the summary, the suggestion.
/// Its fields are in the order the TypeScript writes them.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ExplainResult {
    /// What was explained.
    pub kind: ExplainKind,
    /// The output as the server returned it, with its types (`explain.raw`).
    pub output: Json,
    /// Its summary.
    pub summary: ExplainSummary,
    /// The server's message when the query explained failed, as when it took longer than the time limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// Given only when the explain has a COLLSCAN or an in-memory sort and the query has something an index serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<Vec<IndexKey>>,
}

fn read_text(typed: Option<&str>, makers: &mut Makers<'_>) -> Result<Option<JsonDocument>, String> {
    let Some(typed) = typed.filter(|typed| !js_trim(typed).is_empty()) else {
        return Ok(None);
    };
    match value_of(typed, makers) {
        Err(error) => Err(error.message),
        Ok(Json::Object(document)) => Ok(Some(document)),
        Ok(_) => Err(text::refusals::MUST_BE_OBJECT.to_owned()),
    }
}

/// The filter, the sort, the projection, the collation and the hint of the texts of the bar; an empty filter is `{}`.
///
/// # Errors
/// The field that is not valid, and why: for the collation and the hint, the message of `query.find-options`.
pub fn read_query(texts: &QueryTexts, makers: &mut Makers<'_>) -> ReadQuery {
    let invalid = |field: QueryField| move |message: String| InvalidQuery { field, message };
    let filter = read_text(texts.filter.as_deref(), makers).map_err(invalid(QueryField::Filter))?;
    let sort = read_text(texts.sort.as_deref(), makers).map_err(invalid(QueryField::Sort))?;
    let projection = read_text(texts.projection.as_deref(), makers).map_err(invalid(QueryField::Projection))?;
    let options =
        find_options(texts.collation.as_deref().unwrap_or_default(), texts.hint.as_deref().unwrap_or_default())
            .map_err(|faults| {
                let first = faults.first().copied();
                let field = match first.map(|fault| fault.field) {
                    Some(crate::query::types::QueryField::Hint) => QueryField::Hint,
                    _ => QueryField::Collation,
                };
                InvalidQuery { field, message: first.map(|fault| fault.message).unwrap_or_default().to_owned() }
            })?;
    Ok(Query { filter: filter.unwrap_or_default(), sort, projection, options })
}

/// The filter and the sort a query gives `explain.suggest-index`.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct IndexQuery {
    /// The filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Json>,
    /// The sort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<Json>,
}

/// The filter and the sort a pipeline gives `explain.suggest-index`: of a first `$match` and a `$sort` after it.
#[must_use]
pub fn index_query_of_pipeline(pipeline: &[Json]) -> IndexQuery {
    let mut documents = pipeline.iter().filter_map(Json::as_object);
    let first = documents.next();
    let second = documents.next();
    if let Some(filter) = first.and_then(|first| first.get("$match")) {
        let sort = second.and_then(|second| second.get("$sort")).cloned();
        return IndexQuery { filter: Some(filter.clone()), sort };
    }
    IndexQuery { filter: None, sort: first.and_then(|first| first.get("$sort")).cloned() }
}

fn explain_request(place: &PipelinePlace, mut explained: JsonDocument, time_limit_ms: f64) -> MongoRequest {
    with_run_comment(&mut explained);
    let mut command = JsonObject::new();
    command.insert("explain".to_owned(), Json::Object(explained));
    command.insert("verbosity".to_owned(), Json::from("executionStats"));
    if time_limit_ms > 0.0 {
        command.insert("maxTimeMS".to_owned(), whole_json(time_limit_ms));
    }
    MongoRequest {
        database: place.database.clone(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![Json::Object(command)],
        limit: None,
        time_limit_ms: (time_limit_ms > 0.0).then(|| whole_count(time_limit_ms)),
        session: None,
    }
}

/// The texts of the bar the feature was started with, `args.query`; a text that is not one is empty.
fn texts(args: Option<&JsonObject>) -> QueryTexts {
    let given = args.and_then(|args| args.get("query")).and_then(Json::as_object);
    let text_of = |field: &str| {
        Some(given.and_then(|given| given.get(field)).and_then(Json::as_str).unwrap_or_default().to_owned())
    };
    QueryTexts {
        filter: text_of("filter"),
        sort: text_of("sort"),
        projection: text_of("projection"),
        collation: text_of("collation"),
        hint: text_of("hint"),
    }
}

/// The command that is explained, or the refusal that sends nothing.
type Explained = Result<JsonDocument, Box<Outcome>>;

fn find_command(place: &PipelinePlace, args: Option<&JsonObject>, makers: &mut Makers<'_>) -> Explained {
    let query = match read_query(&texts(args), makers) {
        Ok(query) => query,
        Err(InvalidQuery { field: QueryField::Collation | QueryField::Hint, message })
            if message != crate::query::text::run::SYNTAX =>
        {
            return Err(Box::new(refuse("explain.run/invalid-query", message)));
        }
        Err(_) => return Err(Box::new(refuse("explain.run/invalid-query", text::refusals::INVALID_QUERY))),
    };
    let mut command = JsonObject::new();
    command.insert("find".to_owned(), Json::from(place.collection.as_str()));
    command.insert("filter".to_owned(), Json::Object(query.filter));
    if let Some(sort) = query.sort {
        command.insert("sort".to_owned(), Json::Object(sort));
    }
    if let Some(projection) = query.projection {
        command.insert("projection".to_owned(), Json::Object(projection));
    }
    insert_find_options(&mut command, &query.options);
    Ok(command)
}

/// The index from 0 of the last stage a pipeline is built up to: the stage shown, or the last one of its text.
fn up_to_of(editor: &PipelineEditor, count: usize) -> i64 {
    if editor.text.is_none() { up_to_index(editor) } else { i64::try_from(count).unwrap_or(i64::MAX) - 1 }
}

fn aggregate_command(place: &PipelinePlace, context: &Context, args: &Json) -> Explained {
    let mut makers = makers_of(context);
    let editor = editor_of(context, &first_answers(args.clone()));
    let read = stages_of_editor(&editor, &mut makers)
        .map_err(|message| Box::new(refuse("explain.run/invalid-stage", message)))?;
    let up_to = up_to_of(&editor, read.stages.len());
    let built = built_pipeline(&read.stages, up_to, &mut makers)
        .map_err(|error| Box::new(refuse("explain.run/invalid-stage", error.message)))?;
    if let Some(writes) = built.writes {
        return Err(Box::new(refuse("explain.run/writes", text::refusals::writes(&writes.name))));
    }
    let mut command = JsonObject::new();
    command.insert("aggregate".to_owned(), Json::from(place.collection.as_str()));
    command.insert("pipeline".to_owned(), Json::Array(built.pipeline));
    command.insert("cursor".to_owned(), Json::Object(JsonObject::new()));
    command.insert("allowDiskUse".to_owned(), Json::Bool(true));
    Ok(command)
}

fn kind_of(args: Option<&JsonObject>) -> ExplainKind {
    if args.and_then(|args| args.get("mode")).and_then(Json::as_str) == Some("aggregate") {
        ExplainKind::Pipeline
    } else {
        ExplainKind::Find
    }
}

/// Feature: explain.run — the explain command of the query or of the pipeline, with the time limit of the setting, or
/// why it is not sent.
///
/// # Errors
/// When the setting of the time limit is not declared.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let answers = first_answers(args.clone());
    let Some(place) = place_of(context, &answers) else {
        return Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![], failed_requests: None }));
    };
    let given = start_args(&answers);
    let explained = if kind_of(given) == ExplainKind::Pipeline {
        aggregate_command(&place, context, args)
    } else {
        find_command(&place, given, &mut makers_of(context))
    };
    let command = match explained {
        Ok(command) => command,
        Err(refused) => return Ok(ReadStart::Outcome(*refused)),
    };
    let sent = explain_request(&place, command, query_time_limit_ms(context)?);
    let requests =
        vec![ConnectionRequest { connection: place.connection.clone(), request: EngineRequest::Mongodb(sent) }];
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

/// Makers with a fixed time and id, for reading the query again in `parse`: the suggestion needs the names of the
/// fields and the kind of each condition, never the values `ISODate()` or `ObjectId()` would make.
fn fixed_makers() -> Makers<'static> {
    Makers { now: Some(0.0), new_id: Some(Box::new(|| "000000000000000000000000".to_owned())), on_plain_number: None }
}

/// The filter and the sort of what was explained, for `explain.suggest-index`.
fn index_query(args: &Json) -> IndexQuery {
    let given = args.as_object();
    if kind_of(given) == ExplainKind::Find {
        return match read_query(&texts(given), &mut fixed_makers()) {
            Ok(query) => IndexQuery { filter: Some(Json::Object(query.filter)), sort: query.sort.map(Json::Object) },
            Err(_) => IndexQuery::default(),
        };
    }
    let Some(editor) = read_editor(given.and_then(|given| given.get("pipeline"))) else {
        return IndexQuery::default();
    };
    let mut makers = fixed_makers();
    let Ok(read) = stages_of_editor(&editor, &mut makers) else {
        return IndexQuery::default();
    };
    match built_pipeline(&read.stages, up_to_of(&editor, read.stages.len()), &mut makers) {
        Ok(built) => index_query_of_pipeline(&built.pipeline),
        Err(_) => IndexQuery::default(),
    }
}

/// The message of a query that failed while it was explained: `executionSuccess: false` in its statistics.
#[must_use]
pub fn failure_of(output: &Json) -> Option<String> {
    let statistics = statistics_of(output)?;
    if statistics.get("executionSuccess") != Some(&Json::Bool(false)) {
        return None;
    }
    Some(statistics.get("errorMessage").and_then(Json::as_str).unwrap_or(text::FAILED).to_owned())
}

/// Feature: explain.run — the output kept with its types, its summary, and the suggested index when one is offered.
#[must_use]
pub fn explain_result(replies: &[Reply], args: &Json) -> ExplainResult {
    let output = replies.first().map_or(Json::Null, Reply::to_json);
    let summary = explain_summary(&output);
    let failure = failure_of(&output);
    let offered = summary.collscan || summary.in_memory_sort;
    let mut result = ExplainResult { kind: kind_of(args.as_object()), output, summary, failure, suggestion: None };
    if offered {
        let query = index_query(args);
        result.suggestion = suggested_index(query.filter.as_ref(), query.sort.as_ref());
    }
    result
}

/// Feature: explain.run — the result as JSON ([`explain_result`]).
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&explain_result(replies, args)))
}

/// The feature, as the runner starts it.
pub const RUN: ReadFeature = ReadFeature { id: "explain.run", request, parse, after: None };

#[cfg(test)]
mod tests {
    mod explain_run {
        use super::super::*;
        use crate::aggregate::mongosh::helpers::no_makers;
        use crate::aggregate::testing::{editor_of, off, stage};
        use crate::aggregate::types::{Stage, editor_json};
        use crate::explain::testing::{context_on, explain_reply, int, replies};
        use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
        use serde_json::json;

        fn started(read_only: bool, args: &Json) -> ReadStart {
            request(&context_on("explain.run", read_only), args).unwrap()
        }

        fn request_of(result: ReadStart) -> MongoRequest {
            match result {
                ReadStart::Request(ReadRequest::Engine { mut requests, .. }) if requests.len() == 1 => {
                    match requests.remove(0).request {
                        EngineRequest::Mongodb(request) => request,
                        other => panic!("Expected one request to MongoDB, got {other:?}"),
                    }
                }
                other => panic!("Expected one request to MongoDB, got {other:?}"),
            }
        }

        fn refusal_of(result: ReadStart) -> String {
            match result {
                ReadStart::Outcome(Outcome::Refuse { code, .. }) => code.as_str().to_owned(),
                other => format!("not refused: {other:?}"),
            }
        }

        /// The command sent, without the comment of its run, which [`carries_the_comment_of_its_run`] checks.
        fn without_comment(sent: &MongoRequest) -> String {
            let mut command = sent.arguments[0].clone();
            if let Some(explained) = command.get_mut("explain").and_then(Json::as_object_mut) {
                explained.remove("comment");
            }
            mongosh_value(&command, WHOLE_VALUE)
        }

        fn sent_text(result: ReadStart) -> String {
            without_comment(&request_of(result))
        }

        fn with_settings(settings: Json, args: &Json) -> MongoRequest {
            let mut context = context_on("explain.run", false);
            let mut state = (*context.state).clone();
            state.settings.stored = serde_json::from_value(settings).unwrap();
            context.state = std::sync::Arc::new(state);
            request_of(request(&context, args).unwrap())
        }

        fn three_stages() -> Vec<Stage> {
            vec![
                stage("$match", "{ status: \"paid\" }"),
                stage("$group", "{ _id: \"$customer\" }"),
                stage("$sort", "{ _id: 1 }"),
            ]
        }

        fn aggregate(stages: Vec<Stage>, shown: Option<i64>) -> Json {
            json!({ "mode": "aggregate", "pipeline": editor_json(&editor_of(stages, shown)) })
        }

        fn texts(filter: Option<&str>, sort: Option<&str>, projection: Option<&str>) -> QueryTexts {
            let owned = |text: Option<&str>| text.map(str::to_owned);
            QueryTexts {
                filter: owned(filter),
                sort: owned(sort),
                projection: owned(projection),
                ..QueryTexts::default()
            }
        }

        #[test]
        fn sends_the_explain_of_a_find_with_the_filter_and_the_sort_execution_stats_and_60_seconds_without_skip_or_limit()
         {
            let args = json!({
                "mode": "find",
                "query": { "filter": "{ status: \"paid\" }", "sort": "{ createdAt: -1 }", "projection": "" },
            });
            let sent = request_of(started(false, &args));
            assert_eq!(
                (sent.database.as_str(), sent.method.as_str(), sent.time_limit_ms),
                ("shop", "runCommand", Some(60_000))
            );
            let text = without_comment(&sent);
            assert_eq!(
                text,
                "{ explain: { find: \"orders\", filter: { status: \"paid\" }, sort: { createdAt: -1 } }, verbosity: \"executionStats\", maxTimeMS: 60000 }"
            );
            assert!(!text.contains("skip") && !text.contains("limit:"));
        }

        #[test]
        fn explains_the_filter_as_typed_run_or_not_with_the_projection_when_there_is_one() {
            let args = json!({ "mode": "find", "query": { "filter": "{ qty: NumberLong(5) }", "projection": "{ total: 1 }" } });
            assert_eq!(
                sent_text(started(false, &args)),
                "{ explain: { find: \"orders\", filter: { qty: Long(\"5\") }, projection: { total: 1 } }, verbosity: \"executionStats\", maxTimeMS: 60000 }"
            );
        }

        #[test]
        fn explains_the_pipeline_up_to_the_stage_shown_without_a_disabled_stage() {
            assert_eq!(
                sent_text(started(false, &aggregate(three_stages(), Some(1)))),
                "{ explain: { aggregate: \"orders\", pipeline: [{ $match: { status: \"paid\" } }, { $group: { _id: \"$customer\" } }], cursor: {}, allowDiskUse: true }, verbosity: \"executionStats\", maxTimeMS: 60000 }"
            );
            let three = three_stages();
            let disabled = vec![three[0].clone(), off("$limit", "5"), three[2].clone()];
            assert!(
                sent_text(started(false, &aggregate(disabled, None)))
                    .contains("pipeline: [{ $match: { status: \"paid\" } }, { $sort: { _id: 1 } }]")
            );
        }

        #[test]
        fn sends_nothing_for_a_pipeline_shown_up_to_out_and_says_why() {
            let stages = vec![three_stages()[0].clone(), stage("$out", "\"archive\"")];
            let ReadStart::Outcome(outcome) = started(false, &aggregate(stages, None)) else {
                panic!("Expected a refusal");
            };
            assert_eq!(
                to_json(&outcome),
                json!({
                    "kind": "refuse",
                    "code": "explain.run/writes",
                    "message": "A pipeline ending with $out can't be explained here: select an earlier stage.",
                })
            );
            let merged = vec![stage("$merge", "{ into: \"archive\" }")];
            assert_eq!(refusal_of(started(false, &aggregate(merged, None))), "explain.run/writes");
        }

        #[test]
        fn sends_nothing_for_a_sort_that_is_not_valid_and_marks_the_sort() {
            let args =
                json!({ "mode": "find", "query": { "filter": "{ status: \"paid\" }", "sort": "{ createdAt: " } });
            let ReadStart::Outcome(Outcome::Refuse { code, message }) = started(false, &args) else {
                panic!("Expected a refusal");
            };
            assert_eq!(code.as_str(), "explain.run/invalid-query");
            assert_eq!(message, "Invalid query syntax — check the highlighted field.");
            let mut makers = Makers { now: Some(0.0), ..no_makers() };
            let read = read_query(&texts(Some("{ status: \"paid\" }"), Some("{ createdAt: "), None), &mut makers);
            assert_eq!(read.map_err(|invalid| invalid.field), Err(QueryField::Sort));
            let read = read_query(&texts(None, None, Some("[1]")), &mut makers);
            assert_eq!(read.map_err(|invalid| invalid.field), Err(QueryField::Projection));
        }

        #[test]
        fn carries_the_comment_of_its_run_in_the_command_explained() {
            let sent = request_of(started(false, &json!({ "mode": "find", "query": { "filter": "{}" } })));
            assert_eq!(sent.arguments[0]["explain"]["comment"], json!("datardo:run"));
            let pipeline = request_of(started(false, &aggregate(three_stages(), None)));
            assert_eq!(pipeline.arguments[0]["explain"]["comment"], json!("datardo:run"));
        }

        #[test]
        fn sends_the_time_limit_of_the_setting_and_none_when_it_is_0_in_find_and_in_aggregate() {
            let find = json!({ "mode": "find", "query": { "filter": "{}" } });
            let five = with_settings(json!({ "datardo.query.timeLimitSeconds": 5 }), &find);
            assert_eq!(
                (five.time_limit_ms, five.arguments[0]["maxTimeMS"].clone()),
                (Some(5000), json!({ "$numberInt": "5000" }))
            );
            let none = with_settings(json!({ "datardo.query.timeLimitSeconds": 0 }), &find);
            assert_eq!((none.time_limit_ms, none.arguments[0].get("maxTimeMS")), (None, None));
            let pipeline =
                with_settings(json!({ "datardo.query.timeLimitSeconds": 0 }), &aggregate(three_stages(), None));
            assert_eq!((pipeline.time_limit_ms, pipeline.arguments[0].get("maxTimeMS")), (None, None));
        }

        #[test]
        fn explains_a_find_with_the_collation_and_the_hint_of_the_bar() {
            let args = json!({ "mode": "find", "query": {
                "filter": "{ name: \"mario\" }", "collation": "{ locale: \"it\", strength: 1 }", "hint": "by_city",
            } });
            assert_eq!(
                sent_text(started(false, &args)),
                "{ explain: { find: \"orders\", filter: { name: \"mario\" }, collation: { locale: \"it\", strength: 1 }, hint: \"by_city\" }, verbosity: \"executionStats\", maxTimeMS: 60000 }"
            );
        }

        #[test]
        fn sends_nothing_for_a_collation_without_a_locale_and_marks_collation() {
            let args = json!({ "mode": "find", "query": { "filter": "{}", "collation": "{ strength: 2 }" } });
            let ReadStart::Outcome(Outcome::Refuse { code, message }) = started(false, &args) else {
                panic!("Expected a refusal");
            };
            assert_eq!(code.as_str(), "explain.run/invalid-query");
            assert_eq!(message, "Collation needs a locale, e.g. { locale: \"en\", strength: 2 }");
            let mut makers = Makers { now: Some(0.0), ..no_makers() };
            let read = read_query(
                &QueryTexts { collation: Some("{ strength: 2 }".into()), ..QueryTexts::default() },
                &mut makers,
            );
            assert_eq!(read.map_err(|invalid| invalid.field), Err(QueryField::Collation));
            let read = read_query(&QueryTexts { hint: Some("{ a: ".into()), ..QueryTexts::default() }, &mut makers);
            assert_eq!(read.map_err(|invalid| invalid.field), Err(QueryField::Hint));
        }

        #[test]
        fn refuses_a_stage_that_is_not_valid_as_aggregate_run_refuses_it() {
            let stages = vec![stage("$match", "{ status: ")];
            assert_eq!(refusal_of(started(false, &aggregate(stages, None))), "explain.run/invalid-stage");
        }

        #[test]
        fn runs_on_a_read_only_connection_for_a_find_and_for_a_pipeline_without_a_stage_that_writes() {
            let find = started(true, &json!({ "mode": "find", "query": { "filter": "{}" } }));
            assert_eq!(request_of(find).method, "runCommand");
            assert_eq!(request_of(started(true, &aggregate(three_stages(), None))).method, "runCommand");
        }

        #[test]
        fn keeps_the_output_whole_with_its_types_and_gives_its_summary() {
            let output = explain_reply("find-collscan");
            let result = explain_result(
                &replies(output.clone()),
                &json!({ "mode": "find", "query": { "filter": "{ status: \"paid\" }" } }),
            );
            assert_eq!(result.output, output);
            assert_eq!(result.kind, ExplainKind::Find);
            assert!(result.summary.collscan);
            assert_eq!(result.failure, None);
            let pipeline = explain_result(&replies(explain_reply("aggregate-cursor")), &json!({ "mode": "aggregate" }));
            assert_eq!(pipeline.kind, ExplainKind::Pipeline);
        }

        #[test]
        fn gives_the_server_error_of_a_query_stopped_at_the_time_limit() {
            // Written by hand from the shape MongoDB 8.2 gave on a standalone server; on the replica set the server
            // failed the whole command instead, which the runner shows as any error of the server.
            let stopped = json!({
                "queryPlanner": { "winningPlan": { "stage": "COLLSCAN" }, "rejectedPlans": [] },
                "executionStats": {
                    "executionSuccess": false,
                    "errorMessage": "operation exceeded time limit",
                    "errorCode": int(50),
                    "nReturned": int(7),
                    "executionStages": { "stage": "COLLSCAN", "nReturned": int(7) },
                },
                "ok": { "$numberDouble": "1.0" },
            });
            let result = explain_result(&replies(stopped), &json!({ "mode": "find" }));
            assert_eq!(result.failure.as_deref(), Some("operation exceeded time limit"));
        }

        /// The results are those the TypeScript gave, recorded once (`tests/fixtures/explain/results.json`).
        #[test]
        fn reads_the_recorded_explains_as_the_typescript_does() {
            let cases: Json = serde_json::from_str(include_str!("../../tests/fixtures/explain/results.json")).unwrap();
            for case in cases.as_array().unwrap() {
                let result = explain_result(&replies(case["output"].clone()), &case["args"]);
                assert_eq!(datardo_shared::json::to_json(&result), case["result"], "{}", case["name"]);
            }
        }
    }
}
