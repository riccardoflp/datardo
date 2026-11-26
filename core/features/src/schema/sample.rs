//! Ported from `src/features/schema/sample.ts`
//! Feature: schema.sample
//!
//! Reads the documents the Schema section analyzes: every document that matches the filter of the query bar when they
//! are no more than the size chosen in **Sample**, a random sample of them otherwise. Two commands, the second chosen
//! by the reply of the first:
//!
//! 1. the count: `db.orders.estimatedDocumentCount()` when the filter is empty and the tab is not of a view, otherwise
//!    `db.orders.countDocuments({ status: "paid" }, { maxTimeMS: 60000 })`;
//! 2. the documents: `db.orders.aggregate([{ $match: … }, { $sample: { size: 1000 } }], { allowDiskUse: true, maxTimeMS:
//!    120000 })` when more documents match than the size, the same with `{ $limit: 1000 }` otherwise.
//!
//! Because the second command depends on the first, and the analysis of up to 10,000 documents runs on a worker
//! thread, the read is an app read ([`SAMPLE_ACTION`]): the main process sends [`SampleWork::count`], then the
//! request [`documents_request`] chooses, gives the documents to `schema.analyze` on a worker ([`ANALYSIS_BATCH`]
//! documents at a time, checking for cancellation between batches), and answers with a [`SampleReply`]. Everything
//! that is decided is decided here. Nothing is written.
//!
//! Started with `{ tab?, filter?, size? }`: the collection tab (the active one when absent), the text of the filter as
//! typed, and the size of the sample, 1,000 unless another is chosen.

use crate::aggregate::mongosh::parse::value_of;
use crate::aggregate::run::whole_json;
use crate::aggregate::types::{PipelinePlace, makers_of, place_of};
use crate::schema::text;
use crate::schema::types::{JsonDocument, SchemaSummary};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply, first_answers, refuse};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject, js_number, serialize_js_number};
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub use crate::schema::analyze::ANALYSIS_BATCH;

/// The sizes of **Sample**.
pub const SAMPLE_SIZES: [u64; 3] = [100, 1000, 10_000];

/// The size chosen at first.
pub const FIRST_SAMPLE_SIZE: u64 = 1000;

/// How long the count may take on the server, in milliseconds.
pub const COUNT_TIME_LIMIT_MS: u64 = 60_000;

/// How long reading the documents may take on the server, in milliseconds.
pub const DOCUMENTS_TIME_LIMIT_MS: u64 = 120_000;

/// The app read the main process carries out for this feature.
pub const SAMPLE_ACTION: &str = "schema.read-sample";

/// A MongoDB request written as the TypeScript `MongoRequest` is: with its `engine`.
mod tagged_request {
    use datardo_shared::engine_request::{EngineRequest, MongoRequest};
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    pub fn serialize<S: Serializer>(request: &MongoRequest, serializer: S) -> Result<S::Ok, S::Error> {
        EngineRequest::Mongodb(request.clone()).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<MongoRequest, D::Error> {
        match EngineRequest::deserialize(deserializer)? {
            EngineRequest::Mongodb(request) => Ok(request),
            EngineRequest::Redis(_) => Err(D::Error::custom("expected a request to MongoDB")),
        }
    }
}

/// What the main process is asked to do: send the count, then one of the two document requests, then analyze.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SampleWork {
    /// The connection.
    pub connection: ConnectionId,
    /// The collection tab whose Schema section shows the sample, when it was started on one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<TabId>,
    /// The count.
    #[serde(with = "tagged_request")]
    pub count: MongoRequest,
    /// Sent when more documents match than the size.
    #[serde(with = "tagged_request")]
    pub sampled: MongoRequest,
    /// Sent when they do not: every matching document.
    #[serde(with = "tagged_request")]
    pub whole: MongoRequest,
    /// The size of the sample.
    pub size: u64,
}

/// What the main process answers: the count, the summary the worker made of the documents, and the time it all took.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SampleReply {
    /// The count.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
    /// The summary of the documents read.
    pub summary: SchemaSummary,
    /// The time it took.
    #[serde(serialize_with = "serialize_js_number")]
    pub milliseconds: f64,
}

/// What the Schema section shows of a sample.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleResult {
    /// The summary.
    pub summary: SchemaSummary,
    /// The documents that match: the count, or the documents read when that is larger, as an estimate can be.
    #[serde(serialize_with = "serialize_js_number")]
    pub out_of: f64,
    /// The time it took.
    #[serde(serialize_with = "serialize_js_number")]
    pub milliseconds: f64,
}

/// The size of the sample: one of [`SAMPLE_SIZES`], 1,000 otherwise.
#[must_use]
pub fn sample_size(value: Option<&Json>) -> u64 {
    let Some(number) = value.and_then(Json::as_f64) else {
        return FIRST_SAMPLE_SIZE;
    };
    SAMPLE_SIZES.into_iter().find(|size| *size as f64 == number).unwrap_or(FIRST_SAMPLE_SIZE)
}

/// The filter of the text as typed: empty for no text.
///
/// # Errors
/// The reason it is not a filter: the parser's message, or that it is not an object.
pub fn read_filter(typed: Option<&Json>, context: &Context) -> Result<JsonDocument, String> {
    let Some(Json::String(typed)) = typed else {
        return Ok(JsonDocument::new());
    };
    if js_trim(typed).is_empty() {
        return Ok(JsonDocument::new());
    }
    match value_of(typed, &mut makers_of(context)) {
        Err(error) => Err(error.message),
        Ok(Json::Object(filter)) => Ok(filter),
        Ok(_) => Err(text::refusals::MUST_BE_OBJECT.to_owned()),
    }
}

fn on_collection(place: &PipelinePlace, method: &str, arguments: Vec<Json>, limit_ms: u64) -> MongoRequest {
    MongoRequest {
        database: place.database.clone(),
        collection: Some(place.collection.clone()),
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: Some(limit_ms),
        session: None,
    }
}

fn milliseconds_json(milliseconds: u64) -> Json {
    whole_json(milliseconds as f64)
}

/// The count: estimated without a filter on a collection, counted with a filter or on a view.
#[must_use]
pub fn count_request(place: &PipelinePlace, filter: &JsonDocument) -> MongoRequest {
    if filter.is_empty() && !place.view {
        on_collection(place, "estimatedDocumentCount", vec![], COUNT_TIME_LIMIT_MS)
    } else {
        let options = json!({ "maxTimeMS": milliseconds_json(COUNT_TIME_LIMIT_MS) });
        on_collection(place, "countDocuments", vec![Json::Object(filter.clone()), options], COUNT_TIME_LIMIT_MS)
    }
}

fn reading_request(place: &PipelinePlace, filter: &JsonDocument, stage: Json, size: u64) -> MongoRequest {
    let mut pipeline = Vec::new();
    if !filter.is_empty() {
        pipeline.push(json!({ "$match": filter }));
    }
    pipeline.push(stage);
    let options = json!({ "allowDiskUse": true, "maxTimeMS": milliseconds_json(DOCUMENTS_TIME_LIMIT_MS) });
    MongoRequest {
        limit: Some(size),
        ..on_collection(place, "aggregate", vec![Json::Array(pipeline), options], DOCUMENTS_TIME_LIMIT_MS)
    }
}

/// The work of a sample: the count and the two ways of reading the documents.
#[must_use]
pub fn sample_work(place: &PipelinePlace, filter: &JsonDocument, size: u64) -> SampleWork {
    let size_json = whole_json(size as f64);
    SampleWork {
        connection: place.connection.clone(),
        tab: place.tab.clone(),
        count: count_request(place, filter),
        sampled: reading_request(place, filter, json!({ "$sample": { "size": size_json } }), size),
        whole: reading_request(place, filter, json!({ "$limit": size_json }), size),
        size,
    }
}

/// The count from the reply of [`SampleWork::count`]: a number, or a number of canonical Extended JSON; else 0.
#[must_use]
pub fn count_of_reply(reply: &Json) -> f64 {
    if let Some(number) = reply.as_f64() {
        return number;
    }
    let inner = reply
        .as_object()
        .and_then(|object| crate::javascript::js_keys(object).first().and_then(|key| object.get(*key)));
    match inner {
        Some(Json::String(text)) => {
            let count = crate::schema::js::string_to_number(text);
            if count.is_finite() { count } else { 0.0 }
        }
        _ => 0.0,
    }
}

/// The documents request to send once the count is known: a random sample when more match than the size.
#[must_use]
pub fn documents_request(work: &SampleWork, count: f64) -> &MongoRequest {
    let size = work.size as f64;
    if count > size { &work.sampled } else { &work.whole }
}

/// Feature: schema.sample — the work of the sample, or the refusal of a filter that is not valid.
///
/// # Errors
/// Never: a start without a collection sends nothing.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let answers = first_answers(args.clone());
    let given = args.as_object().cloned().unwrap_or_default();
    let Some(place) = place_of(context, &answers) else {
        return Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![], failed_requests: None }));
    };
    let Ok(filter) = read_filter(given.get("filter"), context) else {
        return Ok(ReadStart::Outcome(refuse("schema.sample/invalid-filter", text::refusals::INVALID_FILTER)));
    };
    let work = sample_work(&place, &filter, sample_size(given.get("size")));
    Ok(ReadStart::Request(ReadRequest::App {
        action: SAMPLE_ACTION.to_owned(),
        args: datardo_shared::json::to_json(&work),
    }))
}

/// Feature: schema.sample — what the section shows: the summary, out of how many documents, and the time. The summary
/// is given on as the main process made it.
///
/// # Errors
/// Never: a reply that is missing is an empty sample.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let reply = replies.first().map(Reply::to_json).unwrap_or(Json::Null);
    let given = reply.as_object().cloned().unwrap_or_default();
    let count = given.get("count").and_then(Json::as_f64).unwrap_or(0.0);
    let summary = match given.get("summary") {
        None | Some(Json::Null) => json!({ "analyzed": 0, "fields": [] }),
        Some(summary) => summary.clone(),
    };
    let milliseconds = given.get("milliseconds").and_then(Json::as_f64).unwrap_or(0.0);
    let analyzed = summary.get("analyzed").and_then(Json::as_f64).unwrap_or(f64::NAN);
    let out_of = if count.is_nan() || analyzed.is_nan() { f64::NAN } else { count.max(analyzed) };
    let mut result = JsonObject::new();
    result.insert("summary".to_owned(), summary);
    result.insert("outOf".to_owned(), js_number(out_of));
    result.insert("milliseconds".to_owned(), js_number(milliseconds));
    Ok(Json::Object(result))
}

/// The feature, as the runner starts it.
pub const SAMPLE: ReadFeature = ReadFeature { id: "schema.sample", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod schema_sample {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::schema::analyze::{AnalyzeOptions, schema_summary};
        use crate::schema::testing::{context_in_tab, context_on, schema_documents, schema_reply};
        use datardo_shared::json::to_json;
        use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
        use datardo_shared::target::Target;

        fn work_of(start: ReadStart) -> SampleWork {
            match start {
                ReadStart::Request(ReadRequest::App { action, args }) if action == SAMPLE_ACTION => {
                    serde_json::from_value(args).unwrap()
                }
                other => panic!("Expected the app read of the sample, got {other:?}"),
            }
        }

        /// A request as mongosh would write it: `estimatedDocumentCount()`, `aggregate([…], { … })`.
        fn written(sent: &MongoRequest) -> String {
            let arguments: Vec<String> = sent.arguments.iter().map(|each| mongosh_value(each, WHOLE_VALUE)).collect();
            format!("{}({})", sent.method, arguments.join(", "))
        }

        /// What the server receives for a count: the count, then the documents request it chooses.
        fn sent_for(args: &Json, count: f64, read_only: bool) -> Vec<String> {
            let work = work_of(request(&context_on("schema.sample", read_only), args).unwrap());
            vec![written(&work.count), written(documents_request(&work, count))]
        }

        fn summary(documents: &[Json]) -> SchemaSummary {
            schema_summary(documents, AnalyzeOptions::default())
        }

        fn reply(count: f64, summary: &SchemaSummary, milliseconds: f64) -> Reply {
            Reply::App(json!({ "count": count, "summary": summary, "milliseconds": milliseconds }))
        }

        #[test]
        fn sends_estimated_document_count_and_an_aggregate_of_sample_alone_for_an_empty_filter_on_52_310_documents() {
            assert_eq!(
                sent_for(&json!({ "filter": "", "size": 1000 }), 52_310.0, false),
                vec![
                    "estimatedDocumentCount()",
                    "aggregate([{ $sample: { size: 1000 } }], { allowDiskUse: true, maxTimeMS: 120000 })",
                ]
            );
            let work = work_of(request(&context_on("schema.sample", false), &json!({})).unwrap());
            assert_match(&work, &json!({ "connection": "c-local", "size": 1000 }));
            assert_match(&work.count, &json!({ "database": "shop", "collection": "orders", "timeLimitMs": 60_000 }));
            assert_match(documents_request(&work, 52_310.0), &json!({ "timeLimitMs": 120_000, "limit": 1000 }));
        }

        #[test]
        fn counts_the_documents_of_a_filter_and_reads_them_all_with_match_and_limit_when_300_match() {
            assert_eq!(
                sent_for(&json!({ "filter": "{ status: \"paid\" }" }), 300.0, false),
                vec![
                    "countDocuments({ status: \"paid\" }, { maxTimeMS: 60000 })",
                    "aggregate([{ $match: { status: \"paid\" } }, { $limit: 1000 }], { allowDiskUse: true, maxTimeMS: 120000 })",
                ]
            );
        }

        #[test]
        fn analyzes_every_document_read_out_of_the_recorded_count() {
            let count = count_of_reply(&schema_reply("paid-count"));
            assert_eq!(count, 3.0);
            let summary = summary(&schema_documents("paid"));
            let result = parse(&[reply(count, &summary, 12.0)], &Json::Null).unwrap();
            assert_match(&result, &json!({ "outOf": 3, "milliseconds": 12 }));
            assert_eq!(result["summary"]["analyzed"], json!(3));
        }

        #[test]
        fn counts_with_count_documents_on_a_view_with_an_empty_filter() {
            let work = work_of(request(&context_in_tab("schema.sample", true), &json!({ "filter": "" })).unwrap());
            assert_eq!(written(&work.count), "countDocuments({}, { maxTimeMS: 60000 })");
            let collection =
                work_of(request(&context_in_tab("schema.sample", false), &json!({ "filter": "" })).unwrap());
            assert_eq!(written(&collection.count), "estimatedDocumentCount()");
        }

        #[test]
        fn reads_again_with_sample_of_100_when_sample_is_changed_to_100() {
            assert_eq!(
                sent_for(&json!({ "size": 100 }), 52_310.0, false)[1],
                "aggregate([{ $sample: { size: 100 } }], { allowDiskUse: true, maxTimeMS: 120000 })"
            );
            assert_eq!(
                [json!(100), json!(10_000), json!(5), json!("100")].map(|size| sample_size(Some(&size))),
                [100, 10_000, 1000, 1000]
            );
        }

        #[test]
        fn reports_a_field_with_an_int32_in_one_document_and_a_double_in_another_with_the_types_int_and_double() {
            let documents = schema_documents("every-type");
            let read = summary(&documents[1..3]);
            let field = read.fields.iter().find(|each| each.name == "v").unwrap();
            assert_eq!(
                to_json(&field.types.iter().map(|type_| type_.type_).collect::<Vec<_>>()),
                json!(["int", "double"])
            );
        }

        #[test]
        fn sends_nothing_for_the_filter_status_and_says_why() {
            let ReadStart::Outcome(outcome) =
                request(&context_on("schema.sample", false), &json!({ "filter": "{ status: " })).unwrap()
            else {
                panic!("Expected a refusal")
            };
            assert_eq!(
                to_json(&outcome),
                json!({
                    "kind": "refuse",
                    "code": "schema.sample/invalid-filter",
                    "message": "Invalid query syntax — check the highlighted field.",
                })
            );
            let ReadStart::Outcome(outcome) =
                request(&context_on("schema.sample", false), &json!({ "filter": "[1, 2]" })).unwrap()
            else {
                panic!("Expected a refusal")
            };
            assert_match(&outcome, &json!({ "code": "schema.sample/invalid-filter" }));
        }

        #[test]
        fn does_not_send_the_sort_and_the_projection_typed_in_the_query_bar() {
            let args = json!({
                "filter": "{ status: \"paid\" }",
                "sort": "{ createdAt: -1 }",
                "projection": "{ total: 1 }",
            });
            let sent = [sent_for(&args, 5000.0, false), sent_for(&args, 5.0, false)].concat().join(" ");
            for word in ["createdAt", "total", "$sort", "$project"] {
                assert!(!sent.contains(word), "{sent}");
            }
        }

        #[test]
        fn runs_the_same_through_a_read_only_connection_sending_only_reads() {
            let args = json!({ "filter": "{ status: \"paid\" }" });
            assert_eq!(sent_for(&args, 300.0, true), sent_for(&args, 300.0, false));
        }

        #[test]
        fn shows_out_of_the_documents_read_when_an_estimated_count_is_smaller() {
            let summary = summary(&schema_documents("worked-example"));
            assert_eq!(parse(&[reply(2.0, &summary, 4.0)], &Json::Null).unwrap()["outOf"], json!(4));
            assert_eq!(
                parse(&[Reply::App(Json::Null)], &Json::Null).unwrap(),
                json!({ "summary": { "analyzed": 0, "fields": [] }, "outOf": 0, "milliseconds": 0 })
            );
        }

        #[test]
        fn reads_a_count_given_as_a_number_or_as_a_number_of_extended_json() {
            assert_eq!(count_of_reply(&json!(52_310)), 52_310.0);
            assert_eq!(count_of_reply(&json!({ "$numberLong": "52310" })), 52_310.0);
            assert_eq!(count_of_reply(&schema_reply("worked-example-count")), 4.0);
            assert_eq!(count_of_reply(&json!("nothing")), 0.0);
        }

        #[test]
        fn reads_nothing_without_a_collection() {
            let mut context = context_on("schema.sample", false);
            context.target = Target::App;
            assert_eq!(
                request(&context, &json!({})).unwrap(),
                ReadStart::Request(ReadRequest::Engine { requests: vec![], failed_requests: None })
            );
        }

        #[test]
        fn sends_what_typescript_sends() {
            let cases: Json = serde_json::from_str(include_str!("../../tests/fixtures/schema/sample.json")).unwrap();
            for case in cases.as_array().unwrap() {
                let view = case["view"] == json!(true);
                let context = if case["inTab"] == json!(true) {
                    context_in_tab("schema.sample", view)
                } else {
                    context_on("schema.sample", false)
                };
                let start = match request(&context, &case["args"]).unwrap() {
                    ReadStart::Request(request) => to_json(&request),
                    ReadStart::Outcome(outcome) => to_json(&outcome),
                };
                assert_eq!(start, case["start"], "{}", case["args"]);
            }
        }
    }
}
