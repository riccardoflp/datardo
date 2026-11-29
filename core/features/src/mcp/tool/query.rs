//! Ported from `src/features/mcp/tool/query.ts`
//! The filters, sorts, projections and pipelines a tool is given, in mongosh syntax (`mcp.arguments`,
//! `mcp.refuse-write-stages`): read, never evaluated, with the time of the context for `ISODate()` and ids made from it
//! for `ObjectId()`, so that nothing is drawn at random.

use super::program::{ToolResult, ToolSession, problem};
use super::server_script::server_script_problem;
use crate::aggregate::types::makers_of;
use crate::mcp::arguments::string_arg;
use crate::mcp::refuse_write_stages::{ReadPipeline, read_pipeline};
use crate::mcp::types::ToolArguments;
use crate::query::parse::{id_of_time, parsed_value};
use datardo_shared::json::{Json, JsonObject};

/// The texts of a query as the tool was given them, empty when absent.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct QueryTexts {
    /// The filter.
    pub filter: String,
    /// The sort.
    pub sort: String,
    /// The projection.
    pub projection: String,
}

/// A query as the tool was given it: the texts, and their values.
#[derive(Clone, PartialEq, Debug)]
pub struct QueryArgs {
    /// The texts.
    pub text: QueryTexts,
    /// The filter, `{}` when absent.
    pub filter: JsonObject,
    /// The sort.
    pub sort: Option<JsonObject>,
    /// The projection.
    pub projection: Option<JsonObject>,
}

/// The value of an argument in mongosh syntax, which must be an object; `None` when absent.
///
/// # Errors
/// `Stop::Problem` for a text that cannot be read or is not an object.
pub fn mongosh_object(args: &ToolArguments, key: &str, now: f64) -> ToolResult<Option<JsonObject>> {
    let Some(text) = string_arg(args, key)? else {
        return Ok(None);
    };
    let new_id = || id_of_time(now);
    match parsed_value(&text, now, &new_id) {
        Err(error) => Err(problem(format!("{key}: {}", error.message))),
        Ok(Json::Object(object)) => Ok(Some(object)),
        Ok(_) => Err(problem(format!("{key} must be an object in mongosh syntax, like {{ status: \"active\" }}."))),
    }
}

/// A filter, or a projection, refused when it has an operator that runs JavaScript on the server, at any depth:
/// `$where runs JavaScript on the server: Datardo's MCP server only runs plain reads.` (`mcp.arguments`).
///
/// # Errors
/// `Stop::Problem` with the sentence of the refusal.
pub fn refuse_server_script(value: &JsonObject) -> ToolResult<()> {
    match server_script_problem(&Json::Object(value.clone())) {
        Some(sentence) => Err(problem(sentence)),
        None => Ok(()),
    }
}

/// `filter`, `sort` and `projection`, in mongosh syntax; a filter or a projection that runs JavaScript on the server
/// is refused.
///
/// # Errors
/// `Stop::Problem` for one that cannot be read, is not an object, or runs JavaScript on the server.
pub fn query_args(session: &ToolSession<'_>) -> ToolResult<QueryArgs> {
    let (args, now) = (session.args, session.context.now);
    let sort = mongosh_object(args, "sort", now)?;
    let projection = mongosh_object(args, "projection", now)?;
    let text = QueryTexts {
        filter: string_arg(args, "filter")?.unwrap_or_default(),
        sort: string_arg(args, "sort")?.unwrap_or_default(),
        projection: string_arg(args, "projection")?.unwrap_or_default(),
    };
    let filter = mongosh_object(args, "filter", now)?.unwrap_or_default();
    refuse_server_script(&filter)?;
    if let Some(projection) = &projection {
        refuse_server_script(projection)?;
    }
    Ok(QueryArgs { text, filter, sort, projection })
}

/// A pipeline read for a tool: its stages and what is sent.
pub type PipelineArgs = ReadPipeline;

/// `pipeline`, refused with `$out` or `$merge`, empty, or not a pipeline (`mcp.refuse-write-stages`).
///
/// # Errors
/// `Stop::Problem` with the sentence of the refusal.
pub fn pipeline_arg(session: &ToolSession<'_>) -> ToolResult<PipelineArgs> {
    let text = string_arg(session.args, "pipeline")?.unwrap_or_default();
    read_pipeline(&text, &mut makers_of(session.context)).map_err(problem)
}
