//! Ported from `src/features/manage/reads/sample.ts`
//! The sample the Validation section of a collection without rules reads (`manage.validation`): 1,000 random documents,
//! summarized by `schema.analyze` as they arrive, so that only the summary reaches the window. A read of its own, named
//! as a variant of the feature that reads it.

use crate::manage::generate_json_schema::{SampleField, SampleSummary, SampleType};
use crate::manage::types::as_document;
use crate::manage::validation::{SAMPLE_SIZE, sample_request};
use crate::schema::analyze::{AnalyzeOptions, schema_summary};
use crate::schema::types::FieldSummary;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};

/// The identifier the runner knows this read by.
pub const SAMPLE_READ: &str = "manage.validation:sample";

fn text_of<'a>(args: &'a Json, name: &str) -> &'a str {
    as_document(Some(args)).and_then(|args| args.get(name)).and_then(Json::as_str).unwrap_or("")
}

/// The request for `{ connection, database, collection }`.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    let mut request = sample_request(text_of(args, "database"), text_of(args, "collection"));
    request.limit = Some(SAMPLE_SIZE);
    ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_of(args, "connection")),
            request: EngineRequest::Mongodb(request),
        }],
        failed_requests: None,
    }
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

/// The part of a field's summary `manage.generate-json-schema` reads.
fn sample_field(field: &FieldSummary) -> SampleField {
    let types = field
        .types
        .iter()
        .map(|type_| SampleType {
            type_: to_json(&type_.type_).as_str().unwrap_or_default().to_owned(),
            count: type_.count,
            elements: type_.elements.as_deref().map(|elements| Box::new(sample_field(elements))),
        })
        .collect();
    SampleField {
        name: field.name.clone(),
        count: field.count,
        of: field.of,
        types,
        fields: field.fields.as_ref().map(|fields| fields.iter().map(sample_field).collect()),
    }
}

/// The summary of the documents read, as [`SampleSummary`].
#[must_use]
pub fn parse(replies: &[Reply]) -> SampleSummary {
    let documents = match replies.first().map(Reply::to_json) {
        Some(Json::Array(documents)) => documents,
        _ => Vec::new(),
    };
    let summary = schema_summary(&documents, AnalyzeOptions::default());
    SampleSummary { analyzed: summary.analyzed, fields: summary.fields.iter().map(sample_field).collect() }
}

fn parse_json(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&parse(replies)))
}

/// The read, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: SAMPLE_READ, request: start, parse: parse_json, after: None };
