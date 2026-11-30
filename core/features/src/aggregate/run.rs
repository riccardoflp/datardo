//! Ported from `src/features/aggregate/run.ts`
//! Feature: aggregate.run
//!
//! Sends the pipeline, up to the stage shown, and reads a page of its output with its count: both at once, the page
//! `db.orders.aggregate([ …stages, { $skip: 0 }, { $limit: 50 } ], { allowDiskUse: true, maxTimeMS: 60000 })` and the
//! count `db.orders.aggregate([ …stages, { $count: "n" } ], { allowDiskUse: true, maxTimeMS: 10000 })`. The documents
//! keep their BSON types (canonical Extended JSON). A pipeline that would write is not sent by this read: it starts
//! `aggregate.write-output`.
//!
//! Started with `{ tab?, pipeline?, page?, pageSize?, whole? }`: the pipeline as the window sends it (the tab's memory
//! when absent), the page from 1, the page size of the table, and `whole` for **Run**, which runs the whole pipeline.
//! While the text is shown, the whole pipeline of the text is run.

use super::build::built_pipeline;
use super::edit_as_text::stages_of_editor;
use super::text;
use super::types::{
    ErrorMark, PipelineEditor, PipelinePlace, collection_target, editor_of, editor_plan, editor_step, makers_of,
    place_of, run_after, start_arg, up_to_index, with_stages,
};
use crate::query::run::{is_time_limit, query_time_limit_ms, whole_count};
use crate::query::text as query_text;
use crate::runner::kill::with_run_comment;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Context, ContinuingRead, Decided, FailedRequests, Outcome, ReadFeature, ReadNext, ReadRequest, ReadStart,
    ReadStep, Reply, first_answers, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::js::{js_number_text, json_to_number, math_round};
use datardo_shared::json::{Json, JsonObject, serialize_js_number, to_json};
use serde::Serialize;
use serde_json::json;

/// How long the count may take on the server, in milliseconds (`maxTimeMS`).
pub const COUNT_TIME_LIMIT_MS: u64 = 10_000;

/// The page sizes of the table.
pub const PAGE_SIZES: &[u64] = &[10, 20, 50, 100, 200, 500];

/// The page size unless changed.
pub const DEFAULT_PAGE_SIZE: u64 = 50;

/// A page of the output, and how many documents the output has; `count` is absent when it is unknown. `failure` is the
/// server's message when the page failed: it is shown above the table, which keeps what it showed.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PipelineOutput {
    /// The documents of the page.
    pub documents: Vec<Json>,
    /// How many documents the output has.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_count")]
    pub count: Option<f64>,
    /// The server's message when the page failed; for a page the server stopped at the time limit of the setting,
    /// *Stopped after 60 seconds, the time limit of the setting datardo.query.timeLimitSeconds. Raise it, or narrow
    /// the query.*, with the server's own words in `details`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// The server's own words, when `failure` says the time limit in Datardo's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Whether the server stopped the page at its time limit, which [`next`] says with the seconds of the setting.
    #[serde(rename = "timeLimited", default, skip_serializing_if = "std::ops::Not::not")]
    pub time_limited: bool,
}

#[allow(clippy::ref_option)]
fn serialize_count<S: serde::Serializer>(count: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match count {
        Some(count) => serialize_js_number(count, serializer),
        None => serializer.serialize_none(),
    }
}

/// A whole number as canonical Extended JSON: an `Int32`, or an `Int64` beyond it.
#[must_use]
pub fn whole_json(value: f64) -> Json {
    if value <= 2_147_483_647.0 {
        json!({ "$numberInt": js_number_text(value) })
    } else {
        json!({ "$numberLong": js_number_text(value) })
    }
}

/// The options of an aggregation that runs for at most `limit_ms` on the server, none when it is 0, and may use
/// temporary files. It carries the comment of its run (`runner.cancel`).
#[must_use]
pub fn aggregate_options(limit_ms: u64) -> Json {
    #[allow(clippy::cast_precision_loss)]
    let limit = limit_ms as f64;
    let mut options = JsonObject::new();
    options.insert("allowDiskUse".to_owned(), Json::Bool(true));
    if limit_ms > 0 {
        options.insert("maxTimeMS".to_owned(), whole_json(limit));
    }
    with_run_comment(&mut options);
    Json::Object(options)
}

/// `db.<collection>.aggregate(pipeline, options)` on the collection of a pipeline.
#[must_use]
pub fn aggregate_request(place: &PipelinePlace, pipeline: Vec<Json>, limit_ms: u64) -> MongoRequest {
    MongoRequest {
        database: place.database.clone(),
        collection: Some(place.collection.clone()),
        method: "aggregate".to_owned(),
        arguments: vec![Json::Array(pipeline), aggregate_options(limit_ms)],
        limit: None,
        time_limit_ms: (limit_ms > 0).then_some(limit_ms),
        session: None,
    }
}

/// The time limit of the page, in milliseconds: `datardo.query.timeLimitSeconds`, 0 for none.
///
/// # Errors
/// When the setting is not declared.
pub fn page_time_limit_ms(context: &Context) -> Decided<u64> {
    Ok(whole_count(query_time_limit_ms(context)?))
}

fn page_of(args: &Json) -> (f64, u64) {
    let page = args.get("page").and_then(Json::as_f64).filter(|page| page.fract() == 0.0 && *page >= 1.0);
    let size = args.get("pageSize").and_then(Json::as_f64);
    #[allow(clippy::cast_precision_loss)]
    let size = PAGE_SIZES.iter().copied().find(|each| Some(*each as f64) == size);
    (page.unwrap_or(1.0), size.unwrap_or(DEFAULT_PAGE_SIZE))
}

/// The two requests of a page: the page, with the time limit of the setting (`page_limit_ms`), then the count.
#[must_use]
pub fn run_requests(
    place: &PipelinePlace,
    pipeline: &[Json],
    page: f64,
    size: u64,
    page_limit_ms: u64,
) -> Vec<MongoRequest> {
    #[allow(clippy::cast_precision_loss)]
    let skipped = (page - 1.0) * size as f64;
    #[allow(clippy::cast_precision_loss)]
    let limit = size as f64;
    let mut paged = pipeline.to_vec();
    paged.push(json!({ "$skip": whole_json(skipped) }));
    paged.push(json!({ "$limit": whole_json(limit) }));
    let mut counted = pipeline.to_vec();
    counted.push(json!({ "$count": "n" }));
    vec![
        MongoRequest { limit: Some(size), ..aggregate_request(place, paged, page_limit_ms) },
        MongoRequest { limit: Some(1), ..aggregate_request(place, counted, COUNT_TIME_LIMIT_MS) },
    ]
}

/// **Run** (`args.whole`) while a stage is shown: the whole pipeline is shown first, then run. A read cannot change the
/// tab, so it plans the change and starts itself again on the whole pipeline.
fn show_whole_first(place: &PipelinePlace, editor: &PipelineEditor) -> Outcome {
    let whole = with_stages(editor, editor.stages.clone(), None, ErrorMark::KeepError);
    let step = editor_step(text::steps::show_whole(&place.collection), place, &whole);
    run(editor_plan(text::plans::RUN, vec![step], vec![run_after(place, &whole)]))
}

/// Feature: aggregate.run — the page and the count, or a refusal, or the start of `aggregate.write-output`.
///
/// # Errors
/// When the setting of the time limit is not declared.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let answers = first_answers(args.clone());
    let Some(place) = place_of(context, &answers) else {
        return Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![], failed_requests: None }));
    };
    let mut makers = makers_of(context);
    let editor = editor_of(context, &answers);
    let read = match stages_of_editor(&editor, &mut makers) {
        Ok(read) => read,
        Err(message) => return Ok(ReadStart::Outcome(refuse("aggregate.run/invalid-text", message))),
    };
    if start_arg(&answers, "whole") == Some(&Json::Bool(true)) && editor.text.is_none() && editor.shown.is_some() {
        return Ok(ReadStart::Outcome(show_whole_first(&place, &editor)));
    }
    let up_to = if editor.text.is_none() {
        up_to_index(&editor)
    } else {
        i64::try_from(read.stages.len()).unwrap_or(i64::MAX) - 1
    };
    let built = match built_pipeline(&read.stages, up_to, &mut makers) {
        Ok(built) => built,
        Err(error) => return Ok(ReadStart::Outcome(refuse("aggregate.run/invalid-stage", error.message))),
    };
    if built.writes.is_some() {
        let start = After::Start {
            feature: FeatureId::from("aggregate.write-output"),
            target: collection_target(&place),
            args: Some(args.clone()),
        };
        return Ok(ReadStart::Outcome(run(editor_plan(text::plans::RUN, vec![], vec![start]))));
    }
    let (page, size) = page_of(args);
    let requests = run_requests(&place, &built.pipeline, page, size, page_time_limit_ms(context)?)
        .into_iter()
        .map(|each| ConnectionRequest { connection: place.connection.clone(), request: EngineRequest::Mongodb(each) })
        .collect();
    // A page that fails is shown above the table in the server's words; a count that fails leaves the total unknown.
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: Some(FailedRequests::AreReplies) }))
}

/// The message of a request that failed, as the runner gives it to a Read that takes failures as replies, and whether
/// it is the time limit.
fn failure_of(reply: &Json) -> Option<(String, bool)> {
    let fields = reply.as_object()?;
    if fields.get("kind") != Some(&Json::from("error")) {
        return None;
    }
    let message = fields.get("message").and_then(Json::as_str)?;
    Some((message.to_owned(), is_time_limit(fields.get("code"), message)))
}

fn count_of(reply: &Json) -> Option<f64> {
    let items = reply.as_array()?;
    let Some(first) = items.first() else {
        return Some(0.0);
    };
    let n = first.as_object().and_then(|fields| fields.get("n"));
    let inner = match n {
        Some(Json::Object(fields)) => fields.values().next(),
        Some(Json::Array(items)) => items.first(),
        other => other,
    };
    let count = json_to_number(inner);
    count.is_finite().then_some(count)
}

/// Feature: aggregate.run — the documents of the page and the count; a count that did not answer is left unknown, and a
/// page that failed gives the server's message.
#[must_use]
pub fn pipeline_output(replies: &[Reply]) -> PipelineOutput {
    let page = replies.first().map_or(Json::Null, Reply::to_json);
    if let Some((failure, time_limited)) = failure_of(&page) {
        return PipelineOutput { documents: vec![], count: None, failure: Some(failure), details: None, time_limited };
    }
    let documents = match page {
        Json::Array(documents) => documents,
        _ => vec![],
    };
    let count = replies.get(1).map(Reply::to_json).as_ref().and_then(count_of);
    PipelineOutput { documents, count, failure: None, details: None, time_limited: false }
}

/// Feature: aggregate.run — the output, as JSON.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&pipeline_output(replies)))
}

/// Feature: aggregate.run — the page and the count are read at once: the read ends after its one call, which sends
/// them to the window. It goes on in the core (D84) under the tab's read of its pipeline, so that a newer run of the tab
/// stops the work of an older one on the server. A page the server stopped at its time limit says so with the seconds
/// of `datardo.query.timeLimitSeconds`, as a find does (`query.run`).
#[must_use]
pub fn next(context: &Context, result: &Json, _args: &Json) -> ReadStep {
    let mut delta = result.clone();
    if let Some(fields) = delta.as_object_mut()
        && fields.remove("timeLimited") == Some(Json::Bool(true))
    {
        let seconds = query_time_limit_ms(context).map_or(0.0, |ms| math_round(ms / 1000.0));
        if let Some(said) = fields.insert("failure".to_owned(), Json::from(query_text::run::time_limit(seconds))) {
            fields.insert("details".to_owned(), said);
        }
    }
    ReadStep { delta, next: ReadNext::End }
}

/// Feature: aggregate.run, as the runner starts it.
pub const RUN: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "aggregate.run", request, parse, after: None }, next };

#[cfg(test)]
mod tests {
    mod aggregate_run {
        use super::super::*;
        use crate::aggregate::mongosh::format::{Layout, formatted_value};
        use crate::aggregate::testing::{context_on, editor_after, editor_of, stage, with_pipeline};
        use crate::aggregate::to_text::pipeline_summary;
        use crate::aggregate::types::Stage;
        use datardo_shared::feature::Plan;
        use datardo_shared::ids::{ConnectionId, RefusalCode};

        const PAGE: &str = include_str!("../../tests/fixtures/aggregate/mongodb-8.2-aggregate-page.json");
        const COUNT: &str = include_str!("../../tests/fixtures/aggregate/mongodb-8.2-aggregate-count.json");
        const COUNT_EMPTY: &str = include_str!("../../tests/fixtures/aggregate/mongodb-8.2-aggregate-count-empty.json");
        const GROUP: &str = include_str!("../../tests/fixtures/aggregate/mongodb-8.2-aggregate-group.json");

        fn recorded(text: &str) -> Reply {
            Reply::Mongo(serde_json::from_str(text).unwrap())
        }

        fn failed(message: &str) -> Reply {
            Reply::Failed { message: message.to_owned(), code: None }
        }

        fn paid_by_customer() -> Vec<Stage> {
            vec![
                stage("$match", "{ status: \"paid\" }"),
                stage("$group", "{ _id: \"$customer\", total: { $sum: \"$total\" } }"),
            ]
        }

        fn sent_on(editor: &PipelineEditor, more: Json, read_only: bool) -> ReadStart {
            let answers = with_pipeline(editor, more);
            request(&context_on("aggregate.run", read_only), &answers["args"]).unwrap()
        }

        fn sent(editor: &PipelineEditor, more: Json) -> ReadStart {
            sent_on(editor, more, false)
        }

        fn requests_of(start: &ReadStart) -> Vec<MongoRequest> {
            match start {
                ReadStart::Request(ReadRequest::Engine { requests, .. }) => requests
                    .iter()
                    .map(|each| match &each.request {
                        EngineRequest::Mongodb(request) => request.clone(),
                        other => panic!("Expected a MongoDB request, got {other:?}"),
                    })
                    .collect(),
                other => panic!("Expected requests, got {other:?}"),
            }
        }

        fn plan_of_start(start: ReadStart) -> Plan {
            match start {
                ReadStart::Outcome(Outcome::Run { plan }) => *plan,
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        fn output(replies: &[Reply]) -> Json {
            parse(replies, &Json::Null).unwrap()
        }

        fn stages_sent(request: &MongoRequest) -> Json {
            request.arguments[0].clone()
        }

        #[test]
        fn sends_the_page_and_the_count_of_the_pipeline() {
            // The shell text of the steps is the runner's (step-text.ts, not ported): the requests are checked instead.
            let requests = requests_of(&sent(&editor_of(paid_by_customer(), None), json!({})));
            let (page, count) = (&requests[0], &requests[1]);
            let stages = json!([
                { "$match": { "status": "paid" } },
                { "$group": { "_id": "$customer", "total": { "$sum": "$total" } } },
            ]);
            let mut paged = stages.as_array().unwrap().clone();
            paged.push(json!({ "$skip": { "$numberInt": "0" } }));
            paged.push(json!({ "$limit": { "$numberInt": "50" } }));
            assert_eq!(stages_sent(page), Json::Array(paged));
            assert_eq!(
                page.arguments[1],
                json!({ "allowDiskUse": true, "maxTimeMS": { "$numberInt": "60000" }, "comment": "datardo:run" })
            );
            let mut counted = stages.as_array().unwrap().clone();
            counted.push(json!({ "$count": "n" }));
            assert_eq!(stages_sent(count), Json::Array(counted));
            assert_eq!(
                count.arguments[1],
                json!({ "allowDiskUse": true, "maxTimeMS": { "$numberInt": "10000" }, "comment": "datardo:run" })
            );
            assert_eq!(
                (page.database.as_str(), page.collection.as_deref(), page.method.as_str()),
                ("shop", Some("orders"), "aggregate")
            );
            assert_eq!(page.limit, Some(50));
            assert_eq!(page.time_limit_ms, Some(60_000));
            assert_eq!(count.time_limit_ms, Some(10_000));
        }

        #[test]
        fn sends_the_third_page_of_20_with_skip_40_and_limit_20() {
            let requests =
                requests_of(&sent(&editor_of(paid_by_customer(), None), json!({ "page": 3, "pageSize": 20 })));
            let stages = stages_sent(&requests[0]);
            let stages = stages.as_array().unwrap();
            assert!(stages.contains(&json!({ "$skip": { "$numberInt": "40" } })));
            assert!(stages.contains(&json!({ "$limit": { "$numberInt": "20" } })));
        }

        #[test]
        fn sends_the_documents_unchanged_for_a_pipeline_with_no_stages() {
            let requests = requests_of(&sent(&editor_of(vec![], None), json!({})));
            assert_eq!(
                stages_sent(&requests[0]),
                json!([{ "$skip": { "$numberInt": "0" } }, { "$limit": { "$numberInt": "50" } }])
            );
        }

        #[test]
        fn parses_a_page_and_its_count_recorded_from_mongodb_8_2() {
            let output = output(&[recorded(PAGE), recorded(COUNT)]);
            assert_eq!(output["count"], json!(3));
            assert_eq!(output["documents"].as_array().unwrap().len(), 3);
            assert_eq!(output["documents"][0]["quantity"], json!({ "$numberLong": "2" }));
            assert_eq!(output["documents"][0]["total"], json!({ "$numberDouble": "20.5" }));
        }

        #[test]
        fn ends_after_its_one_call_and_sends_the_page_with_its_count() {
            let page = output(&[recorded(PAGE), recorded(COUNT)]);
            let step = next(&context_on("aggregate.run", false), &page, &json!({ "tab": "t-1" }));
            assert_eq!((step.delta, step.next), (page, ReadNext::End));
        }

        #[test]
        fn parses_an_empty_count_as_0_and_a_failed_count_as_unknown() {
            assert_eq!(
                output(&[Reply::Mongo(json!([])), recorded(COUNT_EMPTY)]),
                json!({ "documents": [], "count": 0 })
            );
            assert_eq!(output(&[Reply::Mongo(json!([]))]), json!({ "documents": [] }));
            let page = output(&[recorded(PAGE), failed("operation exceeded time limit")]);
            assert!(page.get("count").is_none());
            assert_eq!(page["documents"].as_array().unwrap().len(), 3);
        }

        #[test]
        fn gives_the_message_of_the_server_when_the_page_fails_so_that_the_table_keeps_what_it_showed() {
            assert_eq!(
                output(&[failed("Unrecognized pipeline stage name: $bogus")]),
                json!({ "documents": [], "failure": "Unrecognized pipeline stage name: $bogus" })
            );
        }

        #[test]
        fn sends_the_page_with_the_time_limit_of_the_setting_and_none_when_it_is_0_and_the_count_with_10_seconds() {
            let editor = editor_of(paid_by_customer(), None);
            let on = |seconds: u64| {
                let answers = with_pipeline(&editor, json!({}));
                let mut context = context_on("aggregate.run", false);
                let mut state = (*context.state).clone();
                state.settings.stored =
                    serde_json::from_value(json!({ "datardo.query.timeLimitSeconds": seconds })).unwrap();
                context.state = std::sync::Arc::new(state);
                requests_of(&request(&context, &answers["args"]).unwrap())
            };
            let five = on(5);
            assert_eq!(
                (five[0].time_limit_ms, five[0].arguments[1]["maxTimeMS"].clone()),
                (Some(5000), json!({ "$numberInt": "5000" }))
            );
            assert_eq!(five[1].time_limit_ms, Some(10_000));
            let none = on(0);
            assert_eq!((none[0].time_limit_ms, none[0].arguments[1].get("maxTimeMS")), (None, None));
            assert_eq!(none[1].time_limit_ms, Some(10_000));
        }

        #[test]
        fn says_a_page_stopped_at_the_time_limit_with_the_seconds_and_the_name_of_the_setting() {
            let stopped = Reply::Failed {
                message: "Executor error during aggregate command :: caused by :: operation exceeded time limit"
                    .to_owned(),
                code: Some(json!(50)),
            };
            let page = output(&[stopped]);
            let step = next(&context_on("aggregate.run", false), &page, &json!({}));
            assert_eq!(
                step.delta,
                json!({
                    "documents": [],
                    "failure": "Stopped after 60 seconds, the time limit of the setting datardo.query.timeLimitSeconds. Raise it, or narrow the query.",
                    "details": "Executor error during aggregate command :: caused by :: operation exceeded time limit",
                })
            );
        }

        #[test]
        fn takes_the_failures_of_its_requests_as_replies() {
            let start = sent(&editor_of(paid_by_customer(), None), json!({}));
            let ReadStart::Request(ReadRequest::Engine { failed_requests, .. }) = start else {
                panic!("Expected requests, got {start:?}")
            };
            assert_eq!(failed_requests, Some(FailedRequests::AreReplies));
        }

        #[test]
        fn keeps_a_number_long_of_the_output_a_number_long() {
            let output = output(&[recorded(GROUP), recorded(COUNT)]);
            assert_eq!(formatted_value(&output["documents"][0]["quantity"], Layout::OneLine), "NumberLong(9)");
        }

        #[test]
        fn runs_the_whole_pipeline_first_when_run_is_pressed_while_a_stage_is_shown() {
            let plan = plan_of_start(sent(&editor_of(paid_by_customer(), Some(0)), json!({ "whole": true })));
            assert!(editor_after(&plan).get("shown").is_none());
            let Some(After::Start { feature, .. }) = plan.after.first() else { panic!("Expected a start") };
            assert_eq!(feature.as_str(), "aggregate.run");
        }

        #[test]
        fn keeps_the_stage_shown_for_ctrl_enter_in_a_body() {
            let requests = requests_of(&sent(&editor_of(paid_by_customer(), Some(0)), json!({})));
            assert_eq!(stages_sent(&requests[0]).as_array().unwrap().len(), 3);
        }

        #[test]
        fn sends_nothing_for_a_stage_that_does_not_parse_and_marks_it() {
            // The mark of the card is stage-marks.ts's (not ported yet): the refusal is checked.
            let broken = editor_of(vec![stage("$match", "{}"), stage("$group", "{ _id: ")], None);
            assert_eq!(
                sent(&broken, json!({})),
                ReadStart::Outcome(Outcome::Refuse {
                    code: RefusalCode::from("aggregate.run/invalid-stage"),
                    message: "Stage 2 ($group): JSON5: invalid end of input at 1:8".to_owned(),
                })
            );
        }

        #[test]
        fn runs_on_a_read_only_connection() {
            assert_eq!(requests_of(&sent_on(&editor_of(paid_by_customer(), None), json!({}), true)).len(), 2);
        }

        #[test]
        fn starts_aggregate_write_output_for_a_pipeline_that_ends_with_out() {
            let plan =
                plan_of_start(sent(&editor_of(vec![stage("$match", "{}"), stage("$out", "\"x\"")], None), json!({})));
            assert!(plan.steps.is_empty());
            let Some(After::Start { feature, .. }) = plan.after.first() else { panic!("Expected a start") };
            assert_eq!(feature.as_str(), "aggregate.write-output");
        }

        #[test]
        fn names_a_pipeline_by_its_stages() {
            assert_eq!(pipeline_summary(&paid_by_customer()), "$match → $group");
        }

        #[test]
        fn builds_the_requests_of_a_page_from_a_pipeline() {
            let place = PipelinePlace {
                connection: ConnectionId::from("c"),
                connection_name: "L".to_owned(),
                read_only: false,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                view: false,
                tab: None,
            };
            assert_eq!(
                stages_sent(&run_requests(&place, &[], 2.0, 10, 60_000)[0]),
                json!([{ "$skip": { "$numberInt": "10" } }, { "$limit": { "$numberInt": "10" } }])
            );
        }
    }
}
