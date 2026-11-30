//! Ported from `src/features/chart/draw.ts`
//! Feature: chart.draw
//!
//! Runs the aggregation of a chart: the documents chosen by **Data**, then the stages of `chart.pipeline`. It writes
//! nothing, runs the same through a read-only connection, and is given up after 120 seconds.

use super::data::chart_data;
use super::options::{ChartOptionsResult, chart_options};
use super::pipeline::chart_stages;
use super::text;
use super::types::{
    ChartInput, ChartOptions, ChartSource, ChartType, EditorStage, JsonDocument, ParsedText, is_json_document,
};
use crate::aggregate::edit_as_text::stages_of_editor;
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::mongosh::parse::value_of;
use crate::aggregate::types::{empty_editor, makers_of, read_editor, stage_name, up_to_index};
use crate::connection::server_info::{is_version_at_least, short_version};
use crate::runner::kill::RUN_COMMENT;
use datardo_shared::connection::{MongoServerInfo, ServerInfo};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, Failure, Outcome, ReadFeature, ReadRequest, ReadStart, Reply, refuse};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_entries;
use datardo_shared::json::{Json, to_json};
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How long the server may work on the aggregation of a chart, in milliseconds.
pub const CHART_TIME_LIMIT_MS: u64 = 120_000;

/// The version a histogram and dates grouped by a unit need (`$setWindowFields`, `$dateTrunc`).
const LEAST_VERSION: [f64; 2] = [5.0, 0.0];

/// What a chart is drawn of: the collection or view of the tab, what the controls hold, and **Data**. The window sends
/// **Data** as texts, `data` with the filter of the query bar as typed and the pipeline of the editor
/// (`editorJson`), which are read here as `query.parse` reads them; `source` gives them already read.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DrawArgs {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection or view.
    pub collection: String,
    /// The collection tab, whose options are kept with it once drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    /// What the controls hold.
    pub input: ChartInput,
    /// **Data**, already read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ChartSource>,
    /// **Data** as chosen: `filter` or `pipeline`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// The filter of the query bar, as typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// The pipeline of the editor (`editorJson`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<Json>,
}

/// A text of the query bar or the body of a stage, read as `query.parse` reads it: nothing typed, a value, or why not.
#[must_use]
pub fn parsed_text(typed: &str, makers: &mut Makers<'_>) -> ParsedText {
    if js_trim(typed).is_empty() {
        return ParsedText::Empty;
    }
    match value_of(typed, makers) {
        Ok(value) => ParsedText::Value { value },
        Err(error) => ParsedText::Invalid { message: error.message },
    }
}

/// The stages of the pipeline editor, each body read, and the stage shown.
#[derive(Clone, PartialEq, Debug)]
pub struct ShownStages {
    /// The stages.
    pub stages: Vec<EditorStage>,
    /// The stage shown, from 0: the last while the text is shown; -1 when there is none.
    pub shown: i64,
}

/// The stages of the pipeline editor as sent (`editorJson`), each body read, and the stage shown (the last while the
/// text is shown).
///
/// # Errors
/// Why the text of the editor is not a pipeline.
pub fn editor_stages(pipeline: Option<&Json>, makers: &mut Makers<'_>) -> Result<ShownStages, String> {
    let editor = read_editor(pipeline).unwrap_or_else(empty_editor);
    let read = stages_of_editor(&editor, makers)?;
    let stages: Vec<EditorStage> = read
        .stages
        .iter()
        .map(|stage| EditorStage {
            name: stage_name(stage).to_owned(),
            body: parsed_text(&stage.body, makers),
            enabled: stage.enabled,
        })
        .collect();
    let shown =
        if editor.text.is_none() { up_to_index(&editor) } else { i64::try_from(stages.len()).unwrap_or(i64::MAX) - 1 };
    Ok(ShownStages { stages, shown })
}

/// **Data** of the arguments, read: the documents of the filter, or the pipeline up to the stage shown.
///
/// # Errors
/// Why the text of the editor is not a pipeline.
pub fn source_of(draw: &DrawArgs, makers: &mut Makers<'_>) -> Result<ChartSource, String> {
    if let Some(source) = &draw.source {
        return Ok(source.clone());
    }
    if draw.data.as_deref() == Some("pipeline") {
        let read = editor_stages(draw.pipeline.as_ref(), makers)?;
        // A stage shown before the first is only given with no stages, which no stage shown sends either.
        let shown = u32::try_from(read.shown).unwrap_or(0);
        return Ok(ChartSource::Pipeline { stages: read.stages, shown });
    }
    Ok(ChartSource::Filter { filter: parsed_text(draw.filter.as_deref().unwrap_or(""), makers) })
}

/// The stages of the editor that are sent: the enabled ones up to the stage shown, or the first that does not parse.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BuiltStages {
    /// The stages.
    Stages {
        /// Each a document with the name of the stage and its body.
        stages: Vec<JsonDocument>,
    },
    /// A stage does not parse.
    Invalid {
        /// `$match: ` and the parser's message.
        message: String,
    },
}

/// The enabled stages up to the stage shown, each as one document with the name of the stage and its body.
#[must_use]
pub fn built_stages(stages: &[EditorStage], shown: i64) -> BuiltStages {
    let up_to = usize::try_from(shown.saturating_add(1)).unwrap_or(0);
    let mut built: Vec<JsonDocument> = Vec::new();
    for stage in stages.iter().take(up_to).filter(|each| each.enabled) {
        let body = match &stage.body {
            ParsedText::Invalid { message } => {
                return BuiltStages::Invalid { message: format!("{}: {message}", stage.name) };
            }
            ParsedText::Value { value } => value.clone(),
            ParsedText::Empty => json!({}),
        };
        let mut document = JsonDocument::new();
        document.insert(stage.name.clone(), body);
        built.push(document);
    }
    BuiltStages::Stages { stages: built }
}

/// The stages before the chart's, or the refusal of what is chosen by **Data**.
#[allow(clippy::result_large_err)]
fn source_stages(source: &ChartSource) -> Result<Vec<JsonDocument>, Outcome> {
    match source {
        ChartSource::Filter { filter } => match filter {
            ParsedText::Invalid { .. } => Err(refuse("chart.draw/invalid-filter", text::refusals::INVALID_FILTER)),
            ParsedText::Value { value } if !is_json_document(Some(value)) => {
                Err(refuse("chart.draw/invalid-filter", text::refusals::INVALID_FILTER))
            }
            ParsedText::Value { value: Json::Object(document) } if !document.is_empty() => {
                let mut stage = JsonDocument::new();
                stage.insert("$match".to_owned(), Json::Object(document.clone()));
                Ok(vec![stage])
            }
            ParsedText::Value { .. } | ParsedText::Empty => Ok(Vec::new()),
        },
        ChartSource::Pipeline { stages, shown } => match built_stages(stages, i64::from(*shown)) {
            BuiltStages::Invalid { message } => Err(refuse("chart.draw/invalid-stage", message)),
            BuiltStages::Stages { stages } => {
                let last = stages.last().and_then(|stage| js_entries(stage).first().map(|(name, _)| name.as_str()));
                match last {
                    Some(last @ ("$out" | "$merge")) => Err(refuse("chart.draw/writes", text::refusals::writes(last))),
                    _ => Ok(stages),
                }
            }
        },
    }
}

fn server_of<'a>(context: &'a Context, connection: &ConnectionId) -> Option<&'a MongoServerInfo> {
    match context.state.connections.live.get(connection.as_str())?.server.as_ref()? {
        ServerInfo::Mongodb(server) => Some(server),
        ServerInfo::Redis(_) => None,
    }
}

/// The refusal of a histogram, or of dates grouped by a unit, on a deployment older than 5.0.
fn version_refusal(options: &ChartOptions, server: Option<&MongoServerInfo>) -> Option<Outcome> {
    let server = server?;
    if server.version.is_empty() || is_version_at_least(&server.version, &LEAST_VERSION) {
        return None;
    }
    let version = short_version(&server.version);
    if options.type_ == ChartType::Histogram {
        return Some(refuse("chart.draw/unsupported", text::refusals::histogram_version(&version)));
    }
    options.unit.map(|unit| refuse("chart.draw/unsupported", text::refusals::unit_version(unit, &version)))
}

/// The arguments of a draw, as the section sends them.
///
/// # Errors
/// When they are not `{ connection, database, collection, input, source or data }`.
pub fn draw_args(args: &Json) -> Decided<DrawArgs> {
    let shape = || Failure::new("chart.draw needs { connection, database, collection, input, source or data }.");
    let source_given = is_json_document(args.get("source")) || matches!(args.get("data"), Some(Json::String(_)));
    if !is_json_document(Some(args)) || !is_json_document(args.get("input")) || !source_given {
        return Err(shape());
    }
    serde_json::from_value(args.clone()).map_err(|_| shape())
}

/// Feature: chart.draw — the aggregation of the chart, or why it cannot be drawn.
///
/// # Errors
/// When the arguments are not those of a draw.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let draw = draw_args(args)?;
    let options = match chart_options(&draw.input) {
        ChartOptionsResult::Wrong { message, .. } => {
            return Ok(ReadStart::Outcome(refuse("chart.draw/options", message)));
        }
        ChartOptionsResult::Options { options } => options,
    };
    let mut makers = makers_of(context);
    let source = match source_of(&draw, &mut makers) {
        Ok(source) => source,
        Err(invalid) => return Ok(ReadStart::Outcome(refuse("chart.draw/invalid-stage", invalid))),
    };
    let before = match source_stages(&source) {
        Ok(before) => before,
        Err(refused) => return Ok(ReadStart::Outcome(refused)),
    };
    let connection = ConnectionId::from(draw.connection.as_str());
    if let Some(refused) = version_refusal(&options, server_of(context, &connection)) {
        return Ok(ReadStart::Outcome(refused));
    }
    let pipeline: Vec<Json> = before.into_iter().chain(chart_stages(&options)).map(Json::Object).collect();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let limit = options.limit as u64;
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection,
            request: EngineRequest::Mongodb(MongoRequest {
                database: draw.database,
                collection: Some(draw.collection),
                method: "aggregate".to_owned(),
                arguments: vec![
                    Json::Array(pipeline),
                    json!({ "allowDiskUse": true, "maxTimeMS": CHART_TIME_LIMIT_MS, "comment": RUN_COMMENT }),
                ],
                limit: Some(limit),
                time_limit_ms: Some(CHART_TIME_LIMIT_MS),
                session: None,
            }),
        }],
        failed_requests: None,
    }))
}

/// Feature: chart.draw — what is drawn, from the documents the aggregation returned.
///
/// # Errors
/// When the arguments are not those of a draw, or its options are wrong.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let options = match chart_options(&draw_args(args)?.input) {
        ChartOptionsResult::Wrong { message, .. } => return Err(Failure::new(message)),
        ChartOptionsResult::Options { options } => options,
    };
    let rows = match replies.first().map(Reply::to_json) {
        Some(Json::Array(rows)) => rows,
        _ => Vec::new(),
    };
    Ok(to_json(&chart_data(&options, &rows)?))
}

/// Feature: chart.draw.
pub const DRAW: ReadFeature = ReadFeature { id: "chart.draw", request, parse, after: None };

#[cfg(test)]
mod tests {
    mod chart_draw {
        use super::super::*;
        use crate::chart::testing::{chart_rows, date, int};
        use crate::chart::types::TypedLimit;
        use datardo_shared::feature::{Platform, StartedBy};
        use datardo_shared::ids::FeatureId;
        use datardo_shared::state::connections::LiveConnection;
        use datardo_shared::state::initial_state;
        use datardo_shared::target::Target;
        use std::sync::Arc;

        fn context_on(version: Option<&str>) -> Context {
            let mut state = initial_state();
            if let Some(version) = version {
                let live: LiveConnection = serde_json::from_value(json!({
                    "state": "connected",
                    "server": { "engine": "mongodb", "version": version, "topology": { "kind": "standalone" }, "hosts": [] },
                }))
                .unwrap();
                state.connections.live.insert("c-local", live);
            }
            Context {
                feature: FeatureId::from("chart.draw"),
                now: 1_763_400_000_000.0,
                platform: Platform::Windows,
                started_by: StartedBy::User,
                place: None,
                target: Target::App,
                state: Arc::new(state),
                zone: datardo_shared::zone::LocalZone::UTC,
            }
        }

        fn bar() -> ChartInput {
            ChartInput {
                type_: ChartType::Bar,
                first: "status".to_owned(),
                second: String::new(),
                value: crate::chart::types::ChartValue::Count,
                series: String::new(),
                unit: None,
                limit: TypedLimit::Number(20.0),
            }
        }

        fn total_at_least_100() -> Json {
            json!({ "total": { "$gte": int(100) } })
        }

        fn args(input: &ChartInput, source: &ChartSource) -> Json {
            json!({ "connection": "c-local", "database": "shop", "collection": "orders", "input": input, "source": source })
        }

        fn filter_of(filter: Json) -> ChartSource {
            ChartSource::Filter { filter: ParsedText::Value { value: filter } }
        }

        fn requested(context: &Context, args: &Json) -> ReadStart {
            request(context, args).unwrap()
        }

        fn sent(start: ReadStart) -> MongoRequest {
            match start {
                ReadStart::Request(ReadRequest::Engine { requests, .. }) => match requests.into_iter().next() {
                    Some(ConnectionRequest { request: EngineRequest::Mongodb(request), .. }) => request,
                    other => panic!("Expected a request to MongoDB, got {other:?}"),
                },
                other => panic!("Expected a request, got {other:?}"),
            }
        }

        fn refusal(start: ReadStart) -> Json {
            match start {
                ReadStart::Outcome(outcome) => to_json(&outcome),
                other => panic!("Expected a refusal, got {other:?}"),
            }
        }

        fn pipeline_of(request: &MongoRequest) -> Vec<Json> {
            request.arguments.first().and_then(Json::as_array).cloned().unwrap_or_default()
        }

        fn stage(name: &str, enabled: bool) -> EditorStage {
            let value = if name == "$limit" { int(5) } else { json!({}) };
            EditorStage { name: name.to_owned(), body: ParsedText::Value { value }, enabled }
        }

        fn is_engine(start: &ReadStart) -> bool {
            matches!(start, ReadStart::Request(ReadRequest::Engine { .. }))
        }

        #[test]
        fn sends_the_match_of_the_filter_followed_by_the_five_stages_of_the_chart() {
            let request_ = sent(requested(&context_on(Some("8.2.5")), &args(&bar(), &filter_of(total_at_least_100()))));
            assert_eq!(
                (request_.database.as_str(), request_.collection.as_deref(), request_.method.as_str()),
                ("shop", Some("orders"), "aggregate")
            );
            let stages = chart_stages(&ChartOptions {
                type_: ChartType::Bar,
                first: "status".to_owned(),
                second: None,
                value: crate::chart::types::ChartValue::Count,
                series: None,
                unit: None,
                limit: 20.0,
            });
            let expected: Vec<Json> = std::iter::once(json!({ "$match": total_at_least_100() }))
                .chain(stages.into_iter().map(Json::Object))
                .collect();
            assert_eq!(pipeline_of(&request_), expected);
            assert_eq!(
                request_.arguments.get(1),
                Some(&json!({ "allowDiskUse": true, "maxTimeMS": 120_000, "comment": "datardo:run" }))
            );
            assert_eq!(request_.time_limit_ms, Some(CHART_TIME_LIMIT_MS));
            assert_eq!(request_.limit, Some(20));
        }

        #[test]
        fn sends_the_unwind_first_with_an_empty_filter() {
            for source in [filter_of(json!({})), ChartSource::Filter { filter: ParsedText::Empty }] {
                let pipeline = pipeline_of(&sent(requested(&context_on(None), &args(&bar(), &source))));
                assert_eq!(
                    pipeline[0],
                    json!({ "$unwind": { "path": "$status", "preserveNullAndEmptyArrays": true } })
                );
            }
        }

        #[test]
        fn starts_with_the_enabled_stages_of_the_pipeline_up_to_the_stage_shown() {
            let stages =
                vec![stage("$match", true), stage("$sort", false), stage("$limit", true), stage("$project", true)];
            let source = ChartSource::Pipeline { stages, shown: 2 };
            let pipeline = pipeline_of(&sent(requested(&context_on(None), &args(&bar(), &source))));
            assert_eq!(
                pipeline[..3],
                [
                    json!({ "$match": {} }),
                    json!({ "$limit": int(5) }),
                    json!({ "$unwind": { "path": "$status", "preserveNullAndEmptyArrays": true } }),
                ]
            );
        }

        #[test]
        fn sends_nothing_for_a_pipeline_shown_up_to_a_out_or_a_merge_stage() {
            let source =
                |name: &str| ChartSource::Pipeline { stages: vec![stage("$match", true), stage(name, true)], shown: 1 };
            assert_eq!(
                refusal(requested(&context_on(None), &args(&bar(), &source("$out")))),
                json!({
                    "kind": "refuse",
                    "code": "chart.draw/writes",
                    "message": "A pipeline ending with $out can't be charted: select an earlier stage.",
                })
            );
            assert_eq!(
                refusal(requested(&context_on(None), &args(&bar(), &source("$merge"))))["code"],
                json!("chart.draw/writes")
            );
        }

        #[test]
        fn sends_nothing_for_a_filter_that_does_not_parse_or_a_stage_that_does_not() {
            let invalid =
                ChartSource::Filter { filter: ParsedText::Invalid { message: "Unexpected end of input".to_owned() } };
            assert_eq!(
                refusal(requested(&context_on(None), &args(&bar(), &invalid))),
                json!({
                    "kind": "refuse",
                    "code": "chart.draw/invalid-filter",
                    "message": "Invalid query syntax — check the highlighted field.",
                })
            );
            let bad_stage = EditorStage {
                name: "$match".to_owned(),
                body: ParsedText::Invalid { message: "Unexpected token".to_owned() },
                enabled: true,
            };
            let source = ChartSource::Pipeline { stages: vec![bad_stage], shown: 0 };
            assert_eq!(
                refusal(requested(&context_on(None), &args(&bar(), &source)))["code"],
                json!("chart.draw/invalid-stage")
            );
        }

        #[test]
        fn sends_nothing_for_options_that_are_missing_or_wrong() {
            let input = ChartInput { first: String::new(), ..bar() };
            assert_eq!(
                refusal(requested(&context_on(None), &args(&input, &filter_of(json!({}))))),
                json!({ "kind": "refuse", "code": "chart.draw/options", "message": "Choose the field of the categories" })
            );
        }

        #[test]
        fn refuses_a_histogram_and_dates_by_a_unit_on_mongodb_4_4_and_draws_a_bar_of_status() {
            let histogram = ChartInput { type_: ChartType::Histogram, first: "total".to_owned(), ..bar() };
            let old = context_on(Some("4.4.29"));
            assert_eq!(
                refusal(requested(&old, &args(&histogram, &filter_of(json!({}))))),
                json!({
                    "kind": "refuse",
                    "code": "chart.draw/unsupported",
                    "message": "Histograms need MongoDB 5.0 or later: this deployment runs 4.4.",
                })
            );
            let months =
                ChartInput { first: "createdAt".to_owned(), unit: Some(crate::chart::types::DateUnit::Month), ..bar() };
            assert_eq!(
                refusal(requested(&old, &args(&months, &filter_of(json!({}))))),
                json!({
                    "kind": "refuse",
                    "code": "chart.draw/unsupported",
                    "message": "Grouping dates by month needs MongoDB 5.0 or later: this deployment runs 4.4.",
                })
            );
            assert!(is_engine(&requested(&old, &args(&bar(), &filter_of(json!({}))))));
            assert!(is_engine(&requested(&context_on(Some("5.0.0")), &args(&histogram, &filter_of(json!({}))))));
        }

        #[test]
        fn gives_what_is_drawn_from_the_documents_of_the_reply_recorded_from_mongodb_8_2() {
            let months =
                ChartInput { first: "createdAt".to_owned(), unit: Some(crate::chart::types::DateUnit::Month), ..bar() };
            let rows = Reply::Mongo(Json::Array(chart_rows("bar-months")));
            let data = parse(&[rows], &args(&months, &filter_of(json!({})))).unwrap();
            assert_eq!(data["labels"], json!(["2024-01", "2024-02", "2024-03"]));
            assert_eq!(
                data["conditions"][0],
                json!({ "$gte": date("2024-01-01T00:00:00.000Z"), "$lt": date("2024-02-01T00:00:00.000Z") })
            );
        }

        #[test]
        fn reads_the_filter_of_the_bar_and_the_pipeline_of_the_editor_as_they_are_typed() {
            let typed = |more: Json| {
                let mut args =
                    json!({ "connection": "c-local", "database": "shop", "collection": "orders", "input": bar() });
                if let (Json::Object(args), Json::Object(more)) = (&mut args, more) {
                    args.extend(more);
                }
                args
            };
            let filter = typed(json!({ "data": "filter", "filter": "{ total: { $gte: 100 } }" }));
            let from_filter = pipeline_of(&sent(requested(&context_on(None), &filter)));
            assert_eq!(from_filter[0], json!({ "$match": total_at_least_100() }));
            let editor = json!({
                "stages": [
                    { "name": "$match", "body": "{ total: { $gte: 100 } }", "enabled": true },
                    { "name": "$limit", "body": "5", "enabled": true },
                    { "name": "$project", "body": "{ x: 1 }", "enabled": true },
                ],
                "shown": 1,
            });
            let pipeline = typed(json!({ "data": "pipeline", "pipeline": editor }));
            let from_pipeline = pipeline_of(&sent(requested(&context_on(None), &pipeline)));
            assert_eq!(
                from_pipeline[..3],
                [
                    json!({ "$match": total_at_least_100() }),
                    json!({ "$limit": int(5) }),
                    json!({ "$unwind": { "path": "$status", "preserveNullAndEmptyArrays": true } }),
                ]
            );
            let wrong = typed(json!({ "data": "filter", "filter": "{ status: " }));
            assert_eq!(refusal(requested(&context_on(None), &wrong))["code"], json!("chart.draw/invalid-filter"));
        }
    }
}
