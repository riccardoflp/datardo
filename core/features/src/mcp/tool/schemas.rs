//! Ported from `src/features/mcp/tool/schemas.ts`
//! The arguments the tools share, as `tools/list` declares them, and how a tool is declared: the MongoDB tools keep the
//! names, arguments and bounds they have in Mongoster.
//!
//! A group of tools is written as a function that lists its [`ToolDeclaration`]s, a step function that finds the tool
//! of a call among them ([`step_in`]), and a function that gives the group ([`group_of`]): plain functions, so that
//! `mcp/index` can gather the groups without a static.

use super::program::{ToolResult, ToolSession, step_of};
use crate::mcp::types::{
    InputSchema, ItemsSchema, ItemsType, ObjectType, PropertySchema, PropertyType, ToolCall, ToolDefinition, ToolEnd,
    ToolGroup, ToolStep,
};
use datardo_shared::feature::{Context, Failure};
use datardo_shared::json::{Json, js_number};
use datardo_shared::state::Record;

/// A property of a type with its description, nothing else.
fn described(kind: PropertyType, description: &str) -> PropertySchema {
    PropertySchema {
        kind,
        description: Some(description.to_owned()),
        minimum: None,
        maximum: None,
        default: None,
        allowed: None,
        items: None,
    }
}

/// A string with its description.
#[must_use]
pub fn string_prop(description: &str) -> PropertySchema {
    described(PropertyType::String, description)
}

/// `connection`: a name or an id.
#[must_use]
pub fn connection_prop() -> PropertySchema {
    string_prop("Connection name or id, from list_connections.")
}

/// `database` of MongoDB.
#[must_use]
pub fn database_prop() -> PropertySchema {
    string_prop("Database name.")
}

/// `collection` of MongoDB.
#[must_use]
pub fn collection_prop() -> PropertySchema {
    string_prop("Collection or view name.")
}

/// `filter`, in mongosh syntax.
#[must_use]
pub fn filter_prop() -> PropertySchema {
    string_prop(
        "Filter in mongosh syntax, e.g. { status: \"active\", createdAt: { $gte: ISODate(\"2024-01-01\") }, _id: ObjectId(\"…\") }. Empty for all documents.",
    )
}

/// `sort`, in mongosh syntax.
#[must_use]
pub fn sort_prop() -> PropertySchema {
    string_prop("Sort in mongosh syntax, e.g. { createdAt: -1 }.")
}

/// `projection`, in mongosh syntax.
#[must_use]
pub fn projection_prop() -> PropertySchema {
    string_prop("Projection in mongosh syntax, e.g. { name: 1, email: 1 }.")
}

/// `pipeline`, in mongosh syntax.
#[must_use]
pub fn pipeline_prop() -> PropertySchema {
    string_prop(
        "Aggregation pipeline in mongosh syntax, e.g. [ { $match: { status: \"active\" } }, { $group: { _id: \"$city\", n: { $sum: 1 } } } ]. $out, $merge, $changeStream, $currentOp, $listSessions, $queryStats, $listSampledQueries, $planCacheStats and reading a system.* collection are refused, also in nested pipelines.",
    )
}

/// `database` of Redis: the index.
#[must_use]
pub fn redis_database_prop() -> PropertySchema {
    PropertySchema {
        minimum: Some(Json::from(0)),
        ..described(
            PropertyType::Integer,
            "Database index (0 for db0). Default: the database of the connection string, else 0.",
        )
    }
}

/// `key` of Redis.
#[must_use]
pub fn key_prop() -> PropertySchema {
    string_prop("Key name; a byte that is not UTF-8 is written \\x and two hexadecimal digits, a backslash \\\\.")
}

/// A whole number between bounds, with its default.
#[must_use]
pub fn integer_prop(lowest: f64, highest: f64, otherwise: f64, description: &str) -> PropertySchema {
    PropertySchema {
        minimum: Some(js_number(lowest)),
        maximum: Some(js_number(highest)),
        default: Some(js_number(otherwise)),
        ..described(PropertyType::Integer, description)
    }
}

/// A switch with its default.
#[must_use]
pub fn boolean_prop(otherwise: bool, description: Option<&str>) -> PropertySchema {
    PropertySchema {
        kind: PropertyType::Boolean,
        description: description.map(str::to_owned),
        minimum: None,
        maximum: None,
        default: Some(Json::Bool(otherwise)),
        allowed: None,
        items: None,
    }
}

/// One of a fixed set of names.
#[must_use]
pub fn names_prop(names: &[&str], description: &str) -> PropertySchema {
    PropertySchema {
        allowed: Some(names.iter().map(|name| Json::from(*name)).collect()),
        ..described(PropertyType::String, description)
    }
}

/// A list of names of a fixed set (`items: { type: 'string', enum }`).
#[must_use]
pub fn names_list_prop(names: &[&str], description: &str) -> PropertySchema {
    PropertySchema {
        items: Some(ItemsSchema {
            kind: ItemsType::String,
            allowed: Some(names.iter().map(|name| (*name).to_owned()).collect()),
        }),
        ..described(PropertyType::Array, description)
    }
}

/// The schema of the arguments: these properties, these required.
#[must_use]
pub fn schema_of(properties: Record<PropertySchema>, required: &[&str]) -> InputSchema {
    InputSchema {
        kind: ObjectType::Object,
        properties,
        required: if required.is_empty() {
            None
        } else {
            Some(required.iter().map(|each| (*each).to_owned()).collect())
        },
        additional_properties: false,
    }
}

/// How a tool runs: its text, or why it stops ([`super::program::Stop`]).
pub type ToolRun = fn(&mut ToolSession<'_>) -> ToolResult<String>;

/// What the tool of a call needs next, or how it ended.
pub type GroupStep = fn(&Context, &ToolCall) -> Result<ToolStep, Failure>;

/// What a tool is declared with, its group aside.
#[derive(Clone, Debug)]
pub struct ToolDeclaration {
    /// Its name: `find_documents`.
    pub name: &'static str,
    /// Its title.
    pub title: String,
    /// What it does, for the model.
    pub description: String,
    /// Its arguments, in their order.
    pub properties: Vec<(&'static str, PropertySchema)>,
    /// The arguments that must be given.
    pub required: Vec<&'static str>,
    /// Whether it returns documents, field values or values of keys (`readsData`, false when left out).
    pub reads_data: bool,
    /// How it runs.
    pub run: ToolRun,
}

/// The tools of a group, and how each runs.
#[derive(Clone, Debug)]
pub struct ToolGroupOf {
    /// The tools, as `tools/list` declares them.
    pub tools: Vec<ToolDefinition>,
    /// What the tool of a call needs next, or how it ended.
    pub step: GroupStep,
}

/// The definitions of the tools of a group, declared.
#[must_use]
pub fn tools_of(group: ToolGroup, declarations: &[ToolDeclaration]) -> Vec<ToolDefinition> {
    declarations
        .iter()
        .map(|each| ToolDefinition {
            name: each.name.to_owned(),
            title: each.title.clone(),
            description: each.description.clone(),
            input_schema: schema_of(
                each.properties.iter().map(|(key, schema)| (*key, schema.clone())).collect(),
                &each.required,
            ),
            reads_data: each.reads_data,
            group,
        })
        .collect()
}

/// The step of a call among the tools declared: `Unknown tool: <name>` when none has its name.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn step_in(declarations: &[ToolDeclaration], context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    match declarations.iter().find(|each| each.name == call.tool) {
        None => Ok(ToolStep::Fail { message: format!("Unknown tool: {}", call.tool) }),
        Some(declared) => step_of(declared.run, context, call),
    }
}

/// The tools of a group, declared, with the group's step (which calls [`step_in`] with the same declarations).
#[must_use]
pub fn group_of(group: ToolGroup, declarations: &[ToolDeclaration], step: GroupStep) -> ToolGroupOf {
    ToolGroupOf { tools: tools_of(group, declarations), step }
}

/// The end of a call once every round's replies are in; `None` while it still needs a round.
#[must_use]
pub fn end_of(step: &ToolStep) -> Option<ToolEnd> {
    match step {
        ToolStep::Answer { text } => Some(ToolEnd::Answer { text: text.clone() }),
        ToolStep::Fail { message } => Some(ToolEnd::Fail { message: message.clone() }),
        ToolStep::Send { .. } | ToolStep::App { .. } => None,
    }
}
