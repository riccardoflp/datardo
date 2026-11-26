//! Ported from `src/features/relation/model/args.ts`
//! What the operations of the relation area are started with (`Intent.args`): the connection and database, the
//! references of the diagram as the page holds them, its boxes where they are, **Keys only**. The window sends them as
//! the page shows them; a start without them is a fault of the caller, not something the user can cause.

use crate::nav::types::start_args;
use crate::relation::types::{LayoutBox, ReferenceGraph, Relation};
use datardo_shared::feature::{Answers, Context, Decided, Failure};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::target::Target;
use serde::de::DeserializeOwned;

/// A record of the arguments.
pub type ArgsRecord = JsonObject;

/// Whether a value is an object that is not an array.
#[must_use]
pub fn is_record(value: Option<&Json>) -> bool {
    matches!(value, Some(Json::Object(_)))
}

/// The connection and database a feature works on: from the arguments, or from the target.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DatabasePlace {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
}

/// The connection and database of the arguments or of the target; `None` when neither names one.
#[must_use]
pub fn database_place_of(context: &Context, args: &ArgsRecord) -> Option<DatabasePlace> {
    if let (Some(Json::String(connection)), Some(Json::String(database))) =
        (args.get("connection"), args.get("database"))
    {
        return Some(DatabasePlace { connection: ConnectionId::from(connection.as_str()), database: database.clone() });
    }
    match &context.target {
        Target::Database { connection, database } | Target::Collection { connection, database, .. } => {
            Some(DatabasePlace { connection: connection.clone(), database: database.clone() })
        }
        _ => None,
    }
}

/// A value the window sent read as what the page holds; one that is not is a fault of the caller.
fn read_as<T: DeserializeOwned>(value: &Json, name: &str) -> Decided<T> {
    serde_json::from_value(value.clone())
        .map_err(|error| Failure::new(format!("The argument {name} is not valid: {error}")))
}

/// The references a page holds, as given in the arguments; `None` when there are none.
///
/// # Errors
///
/// When `graph` has a database, collections and relations that are not those of a page.
pub fn graph_arg(args: &ArgsRecord) -> Decided<Option<ReferenceGraph>> {
    let Some(graph @ Json::Object(fields)) = args.get("graph") else {
        return Ok(None);
    };
    if !matches!(fields.get("database"), Some(Json::String(_))) {
        return Ok(None);
    }
    if !matches!(fields.get("collections"), Some(Json::Array(_)))
        || !matches!(fields.get("relations"), Some(Json::Array(_)))
    {
        return Ok(None);
    }
    read_as(graph, "graph").map(Some)
}

/// The relations given in the arguments under `name`; none when absent.
///
/// # Errors
///
/// When the list holds something that is not a relation.
pub fn relations_arg(args: &ArgsRecord, name: &str) -> Decided<Vec<Relation>> {
    match args.get(name) {
        Some(value @ Json::Array(_)) => read_as(value, name),
        _ => Ok(Vec::new()),
    }
}

/// The boxes of the page, where they are.
///
/// # Errors
///
/// When the list holds something that is not a box.
pub fn boxes_arg(args: &ArgsRecord) -> Decided<Option<Vec<LayoutBox>>> {
    match args.get("boxes") {
        Some(value @ Json::Array(_)) => read_as(value, "boxes").map(Some),
        _ => Ok(None),
    }
}

/// The arguments of an operation, and the place it works on, which every control that starts it names.
///
/// # Errors
///
/// When neither the arguments nor the target name a database.
pub fn required_start(context: &Context, answers: &Answers) -> Decided<(ArgsRecord, DatabasePlace)> {
    let args = start_args(answers);
    let Some(place) = database_place_of(context, &args) else {
        return Err(Failure::new(format!("{} is started on a database.", context.feature.as_str())));
    };
    Ok((args, place))
}

/// A value of the arguments as JSON, `None` when absent.
#[must_use]
pub fn json_arg<'a>(args: &'a ArgsRecord, name: &str) -> Option<&'a Json> {
    args.get(name)
}
