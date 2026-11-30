//! Ported from `src/features/mcp/tool/saved-queries.ts`
//! The text of `list_saved_queries` (`mcp.data-model-tools`): the saved queries of a collection, those in the queries
//! folder first with their file, then those for me, and the recent ones, newest first, each with its texts. With
//! `datardo.mcp.readData` off the literal values are written `?`; names, descriptions and files stay.

use super::mongo::utc_text;
use super::slow_ops::query_shape;
use crate::mcp::read_data::{HIDDEN_VALUE, shape_of};
use crate::query::parse::parsed_value;
use crate::saved_query::list::CollectionQueries;
use crate::saved_query::types::{QueryText, RecentQuery, SavedQuery};
use datardo_shared::feature::Failure;
use datardo_shared::js::{js_trim, json_quoted};
use datardo_shared::json::Json;
use std::cmp::Ordering;

fn shown(text: &str, read_data: bool) -> String {
    if read_data {
        return text.to_owned();
    }
    match parsed_value(text, 0.0, &|| "0".repeat(24)) {
        Ok(Json::Array(items)) => format!("[ {} ]", items.iter().map(shape_of).collect::<Vec<_>>().join(", ")),
        Ok(value) => shape_of(&value),
        Err(_) => HIDDEN_VALUE.to_owned(),
    }
}

/// A sort or a projection: as it was written, or without `readData` as its shape, where only what it says of a field
/// stays (`1`, `-1`, `0`, `true`, `false`, a field path), any other number or string being a value
/// (`{ c: { $literal: ? } }`).
fn directions(text: &str, read_data: bool) -> String {
    if read_data {
        return text.to_owned();
    }
    parsed_value(text, 0.0, &|| "0".repeat(24))
        .map_or_else(|_| HIDDEN_VALUE.to_owned(), |value| query_shape(&value, true))
}

/// A hint: as it was written, or without `readData` the keys of an index as their shape (`{ status: 1 }`) and the name
/// of an index as `?`, since the text is the user's and nothing says it holds only a name (Mongoster 0.11.0's
/// `queryLines`).
fn hint_shown(text: &str, read_data: bool) -> String {
    if read_data {
        return js_trim(text).to_owned();
    }
    if js_trim(text).starts_with('{') { directions(text, false) } else { HIDDEN_VALUE.to_owned() }
}

/// The lines of a query's texts: `filter: …`, `sort: …`, `projection: …`, `collation: …`, `hint: …`, or
/// `pipeline: …`. A collation is given without `readData` as its shape (`{ locale: ?, strength: 1 }`).
#[must_use]
pub fn query_lines(query: &QueryText, read_data: bool) -> Vec<String> {
    match query {
        QueryText::Pipeline(pipeline) => {
            let stages: Vec<String> = pipeline
                .stages
                .iter()
                .filter(|stage| stage.enabled)
                .map(|stage| format!("{{ {}: {} }}", stage.name, stage.body))
                .collect();
            vec![format!("  pipeline: {}", shown(&format!("[ {} ]", stages.join(", ")), read_data))]
        }
        QueryText::Find(find) => {
            let mut lines = Vec::new();
            if !js_trim(&find.filter).is_empty() {
                lines.push(format!("  filter: {}", shown(&find.filter, read_data)));
            }
            if !js_trim(&find.sort).is_empty() {
                lines.push(format!("  sort: {}", directions(&find.sort, read_data)));
            }
            if !js_trim(&find.projection).is_empty() {
                lines.push(format!("  projection: {}", directions(&find.projection, read_data)));
            }
            if !js_trim(&find.collation).is_empty() {
                lines.push(format!("  collation: {}", directions(&find.collation, read_data)));
            }
            if !js_trim(&find.hint).is_empty() {
                lines.push(format!("  hint: {}", hint_shown(&find.hint, read_data)));
            }
            lines
        }
    }
}

fn saved_line(query: &SavedQuery) -> Result<String, Failure> {
    let description = query.description().map_or_else(String::new, |description| format!(" ({description})"));
    Ok(match query {
        SavedQuery::Folder(folder) => {
            format!("- {}{description}, in the folder: {}", json_quoted(&folder.name), folder.file)
        }
        SavedQuery::Me(mine) => {
            format!("- {}{description}, saved for the user {}", json_quoted(&mine.name), utc_text(mine.at)?)
        }
    })
}

fn place_rank(query: &SavedQuery) -> u8 {
    match query {
        SavedQuery::Folder(_) => 0,
        SavedQuery::Me(_) => 1,
    }
}

/// The text of the list; `No saved or recent queries for shop.orders on Local.` when there are none.
///
/// # Errors
/// When a time cannot be written (JavaScript's `toISOString` throws).
pub fn saved_queries_text(queries: &CollectionQueries, read_data: bool) -> Result<String, Failure> {
    let namespace = format!("{}.{}", queries.database, queries.collection);
    if queries.saved.is_empty() && queries.recent.is_empty() {
        return Ok(format!("No saved or recent queries for {namespace} on {}.", queries.connection_name));
    }
    let mut saved: Vec<&SavedQuery> = queries.saved.iter().collect();
    saved.sort_by_key(|query| place_rank(query));
    let mut recent: Vec<&RecentQuery> = queries.recent.iter().collect();
    recent.sort_by(|one, other| other.at.partial_cmp(&one.at).unwrap_or(Ordering::Equal));
    let mut lines = vec![format!("Saved and recent queries of {namespace} on {}:", queries.connection_name)];
    if !saved.is_empty() {
        lines.push(String::new());
        lines.push("Saved:".to_owned());
        for query in saved {
            lines.push(saved_line(query)?);
            lines.extend(query_lines(query.query(), read_data));
        }
    }
    if !recent.is_empty() {
        lines.push(String::new());
        lines.push("Recent, newest first:".to_owned());
        for each in recent {
            lines.push(format!("- ran {}", utc_text(each.at)?));
            lines.extend(query_lines(&each.query, read_data));
        }
    }
    Ok(lines.join("\n"))
}
