//! Ported from `src/features/playground/results/table.ts`
//! The documents of a result as a table (`playground.results`): the column `#`, then `_id`, then the other fields in
//! the order they are first met in the first 1,000 documents; each cell in mongosh syntax with the BSON type that
//! colors it, cut at 160 characters, with the whole value as its tooltip when it is longer than 40. Ported from
//! Mongoster's `src/webview/playground.ts`.

use crate::aggregate::complete::fields::bson_type;
use crate::aggregate::mongosh::format::{Layout, formatted_value, is_typed_value};
use crate::playground::text::results as text_results;
use crate::query::mongosh::ejson::js_entries;
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// How many documents the table shows at most, and reads its columns from.
pub const TABLE_DOCUMENTS: usize = 1000;

/// A cell is cut at 160 characters with `…`.
pub const LONGEST_CELL: usize = 160;

/// A value longer than 40 characters has a tooltip with the whole of it, up to 4,000 characters.
pub const TOOLTIP_AFTER: usize = 40;

/// The longest tooltip.
pub const LONGEST_TOOLTIP: usize = 4000;

/// A cell of the table: empty when the document has no such field, not `null`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ResultCell {
    /// The document has no such field.
    Empty,
    /// A value.
    Value {
        /// The value on one line, in mongosh syntax.
        text: String,
        /// Its BSON type.
        #[serde(rename = "type")]
        type_: String,
        /// The whole value, when it is longer than 40 characters.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tooltip: Option<String>,
    },
}

/// A row: its number from 1, and a cell per column after `#`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ResultRow {
    /// Its number, from 1.
    pub number: u64,
    /// A cell per column after `#`.
    pub cells: Vec<ResultCell>,
}

/// The documents as a table.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ResultTable {
    /// `#`, `_id`, then the fields in the order they are first met.
    pub columns: Vec<String>,
    /// The rows.
    pub rows: Vec<ResultRow>,
    /// *Showing 1000 of 1500 documents.* when there are more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The value as a document: an object that is not a value of a BSON type.
#[must_use]
pub fn as_document(value: &Json) -> Option<&JsonObject> {
    value.as_object().filter(|_| !is_typed_value(value))
}

/// Whether a value is a document: an object that is not a value of a BSON type.
#[must_use]
pub fn is_document(value: &Json) -> bool {
    as_document(value).is_some()
}

/// Whether a value is documents: an array in which every element is a document.
#[must_use]
pub fn is_documents(value: &Json) -> bool {
    value.as_array().is_some_and(|items| items.iter().all(is_document))
}

/// The text cut at `most` characters (code points, as `Array.from` counts them), with `…`.
fn cut(whole: &str, most: usize) -> String {
    match whole.char_indices().nth(most) {
        None => whole.to_owned(),
        Some((at, _)) => format!("{}…", whole.get(..at).unwrap_or(whole)),
    }
}

/// A cell: the value on one line in mongosh syntax, with its type.
#[must_use]
pub fn result_cell(value: Option<&Json>) -> ResultCell {
    let Some(value) = value else {
        return ResultCell::Empty;
    };
    let whole = formatted_value(value, Layout::OneLine);
    let tooltip = (whole.chars().count() > TOOLTIP_AFTER).then(|| cut(&whole, LONGEST_TOOLTIP));
    ResultCell::Value { text: cut(&whole, LONGEST_CELL), type_: bson_type(value).to_owned(), tooltip }
}

fn fields_of(documents: &[&JsonObject]) -> Vec<String> {
    let mut seen: HashSet<&str> = HashSet::from(["_id"]);
    let mut fields: Vec<String> = Vec::new();
    for document in documents {
        for (key, _) in js_entries(document) {
            if seen.insert(key.as_str()) {
                fields.push(key.clone());
            }
        }
    }
    let with_id = documents.iter().any(|document| document.contains_key("_id"));
    let mut columns = if with_id { vec!["_id".to_owned()] } else { Vec::new() };
    columns.extend(fields);
    columns
}

/// The table of documents.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn result_table(documents: &[Json]) -> ResultTable {
    let shown: Vec<&JsonObject> = documents.iter().take(TABLE_DOCUMENTS).filter_map(as_document).collect();
    let fields = fields_of(&shown);
    let rows = shown
        .iter()
        .enumerate()
        .map(|(index, document)| ResultRow {
            number: index as u64 + 1,
            cells: fields.iter().map(|field| result_cell(document.get(field))).collect(),
        })
        .collect();
    let note = (documents.len() > TABLE_DOCUMENTS)
        .then(|| text_results::showing(TABLE_DOCUMENTS as f64, documents.len() as f64));
    let mut columns = vec!["#".to_owned()];
    columns.extend(fields);
    ResultTable { columns, rows, note }
}
