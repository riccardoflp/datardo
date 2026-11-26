//! Ported from `src/features/structure/model/arguments.ts`
//! What the operations of the structure comparison page are started with: the two sides the page shows now, and the
//! last comparison (its two sides and every difference it found, also those the list hides), as the window keeps them.
//!
//! `{ left, right, comparison?: { left, right, differences }, comparing?, drops?, chosen?, difference? }`, the sides as
//! `{ connection, database }`; `chosen` lists the identifiers of the differences to apply (every difference when it is
//! absent); `difference` is the one whose steps **Copy script** of the inspector island copies.

use crate::nav::types::start_args;
use crate::structure::types::{StructureDifference, StructureSide, side_text};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::saved_connection;
use serde::{Deserialize, Serialize};

/// The last comparison: the sides it was made for and what it found.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LastComparison {
    /// The left side.
    pub left: StructureSide,
    /// The right side.
    pub right: StructureSide,
    /// Every difference it found.
    pub differences: Vec<StructureDifference>,
}

/// What an operation of the page is started with.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageArgs {
    /// The left side the page shows now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<StructureSide>,
    /// The right side the page shows now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<StructureSide>,
    /// The last comparison.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<LastComparison>,
    /// Whether a comparison runs.
    pub comparing: bool,
    /// **Include drops in the script**.
    pub drops: bool,
    /// The identifiers of the differences to apply; every difference when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Vec<String>>,
    /// The difference whose steps **Copy script** of the inspector island copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difference: Option<String>,
}

fn side_of(value: Option<&Json>) -> Option<StructureSide> {
    let object = value?.as_object()?;
    let connection = object.get("connection")?.as_str()?;
    let database = object.get("database")?.as_str()?;
    Some(StructureSide { connection: connection.to_owned(), database: database.to_owned() })
}

fn is_difference(value: &JsonObject) -> bool {
    value.get("id").is_some_and(Json::is_string)
        && value.get("collection").is_some_and(Json::is_string)
        && value.get("kind").is_some_and(Json::is_string)
        && value.get("steps").is_some_and(Json::is_array)
}

/// A difference as the window sent it, when it is one. What TypeScript only checked the shape of, the Rust reads
/// whole: a difference whose fields are not those of the type is left out as one of another shape is.
fn difference_of(value: &Json) -> Option<StructureDifference> {
    let object = value.as_object()?;
    if !is_difference(object) {
        return None;
    }
    serde_json::from_value(value.clone()).ok()
}

fn comparison_of(value: Option<&Json>) -> Option<LastComparison> {
    let object = value?.as_object()?;
    let left = side_of(object.get("left"))?;
    let right = side_of(object.get("right"))?;
    let differences = object.get("differences")?.as_array()?;
    Some(LastComparison { left, right, differences: differences.iter().filter_map(difference_of).collect() })
}

/// The arguments of an operation of the page, read from what it was started with.
#[must_use]
pub fn page_args(answers: &Answers) -> PageArgs {
    let args = start_args(answers);
    PageArgs {
        left: side_of(args.get("left")),
        right: side_of(args.get("right")),
        comparison: comparison_of(args.get("comparison")),
        comparing: args.get("comparing") == Some(&Json::Bool(true)),
        drops: args.get("drops") == Some(&Json::Bool(true)),
        chosen: args
            .get("chosen")
            .and_then(Json::as_array)
            .map(|chosen| chosen.iter().filter_map(Json::as_str).map(str::to_owned).collect()),
        difference: args.get("difference").and_then(Json::as_str).map(str::to_owned),
    }
}

fn saved_of<'a>(context: &'a Context, side: &StructureSide) -> Option<&'a ConnectionView> {
    saved_connection(&context.state.connections, &ConnectionId::from(side.connection.as_str()))
}

/// The name of a side's connection: its saved name, or its identifier when it is no longer saved.
#[must_use]
pub fn connection_name(context: &Context, side: &StructureSide) -> String {
    saved_of(context, side).map_or_else(|| side.connection.clone(), |saved| saved.saved.name.clone())
}

/// Whether a side's connection is read-only.
#[must_use]
pub fn is_read_only(context: &Context, side: &StructureSide) -> bool {
    saved_of(context, side).is_some_and(|saved| saved.saved.read_only)
}

/// `Production › shop`.
#[must_use]
pub fn where_text(context: &Context, side: &StructureSide) -> String {
    side_text(&connection_name(context, side), &side.database)
}

/// Whether two sides are the same database of the same connection.
#[must_use]
pub fn is_same_side(a: Option<&StructureSide>, b: Option<&StructureSide>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a.connection == b.connection && a.database == b.database)
}
