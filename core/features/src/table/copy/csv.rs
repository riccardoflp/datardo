//! Ported from `src/features/table/copy/csv.ts`
//! Documents as CSV with the columns drawn (`table.copy-text`), ported from Mongoster's `csvTable`, `csvValue` and
//! `toCsv`: one line per document, or one per element of its expanded arrays.

use super::plain::{iso_of_date, plain_value};
use crate::query::mongosh::ejson::{BsonType, bson_type, object_field, subdocument, text_of_json};
use crate::table::detect_columns::leaves;
use crate::table::format_table::value_in;
use crate::table::types::{ColumnNode, Document};
use datardo_shared::js::{is_js_space, js_entries, js_number_text, json_text, string_of};
use datardo_shared::json::{Json, to_json};
use std::collections::HashMap;

/// A value as `JSON.stringify(plainValue(value))` writes it.
fn plain_text(value: &Json) -> String {
    json_text(&to_json(&plain_value(value, false)))
}

/// The text of a value in a field of CSV.
#[must_use]
pub fn csv_value(value: Option<&Json>) -> String {
    let value = match value {
        None | Some(Json::Null) => return String::new(),
        Some(Json::String(text)) => return text.clone(),
        Some(Json::Number(number)) => return js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Some(Json::Bool(flag)) => return flag.to_string(),
        Some(value) => value,
    };
    match bson_type(value) {
        BsonType::ObjectId => text_of_json(object_field(Some(value), "$oid"), ""),
        BsonType::Int | BsonType::Long | BsonType::Double | BsonType::Decimal => {
            let first = value.as_object().and_then(|object| js_entries(object).first().map(|(_, inner)| *inner));
            string_of(first)
        }
        BsonType::Date => iso_of_date(value).unwrap_or_else(|| plain_text(value)),
        BsonType::Undefined => String::new(),
        BsonType::Array
        | BsonType::BinData
        | BsonType::Bool
        | BsonType::DbPointer
        | BsonType::Javascript
        | BsonType::JavascriptWithScope
        | BsonType::MaxKey
        | BsonType::MinKey
        | BsonType::Null
        | BsonType::Object
        | BsonType::Regex
        | BsonType::String
        | BsonType::Symbol
        | BsonType::Timestamp => plain_text(value),
    }
}

/// A value placed on the lines of a document.
struct Placed<'a> {
    /// The element of an expanded array, or `None` for a value of the document, repeated on each of its lines.
    at: Option<usize>,
    column: usize,
    value: Option<&'a Json>,
}

/// A column known by itself, as the TypeScript's `Map` of nodes knows it.
fn identity(node: &ColumnNode) -> *const ColumnNode {
    std::ptr::from_ref(node)
}

fn first_leaves(columns: &[ColumnNode]) -> HashMap<*const ColumnNode, usize> {
    fn visit(nodes: &[ColumnNode], next: &mut usize, first: &mut HashMap<*const ColumnNode, usize>) {
        for node in nodes {
            first.insert(identity(node), *next);
            match &node.children {
                None => *next += 1,
                Some(children) => visit(children, next, first),
            }
        }
    }
    let mut first = HashMap::new();
    visit(columns, &mut 0, &mut first);
    first
}

/// Walks the columns over a document, or over an element of an expanded array, placing its values.
struct Walk<'a, 'b> {
    first: &'b HashMap<*const ColumnNode, usize>,
    values: Vec<Placed<'a>>,
    lines: usize,
}

impl<'a> Walk<'a, '_> {
    fn walk(&mut self, nodes: &[ColumnNode], source: &'a Document, depth: usize, at: Option<usize>) {
        for node in nodes {
            let value = value_in(source, node.path.get(depth..).unwrap_or_default());
            let column = self.first.get(&identity(node)).copied().unwrap_or(0);
            match (&node.children, value) {
                (Some(children), value) if subdocument(value).is_some() => self.walk(children, source, depth, at),
                (Some(children), Some(Json::Array(elements))) if node.array && at.is_none() && !elements.is_empty() => {
                    for (index, element) in elements.iter().enumerate() {
                        self.lines = self.lines.max(index + 1);
                        match subdocument(Some(element)) {
                            Some(inner) => self.walk(children, inner, node.path.len(), Some(index)),
                            None => self.values.push(Placed { at: Some(index), column, value: Some(element) }),
                        }
                    }
                }
                _ => self.values.push(Placed { at, column, value }),
            }
        }
    }
}

/// The header and the lines of documents under the columns drawn: every element of an expanded array, past the
/// twentieth too.
#[must_use]
pub fn csv_table(documents: &[Document], columns: &[ColumnNode]) -> Vec<Vec<String>> {
    let drawn = leaves(columns);
    let first = first_leaves(columns);
    let mut table: Vec<Vec<String>> = vec![drawn.iter().map(|leaf| leaf.node.key.clone()).collect()];
    for document in documents {
        let mut walk = Walk { first: &first, values: Vec::new(), lines: 1 };
        walk.walk(columns, document, 0, None);
        let mut rows: Vec<Vec<String>> = (0..walk.lines).map(|_| vec![String::new(); drawn.len()]).collect();
        for Placed { at, column, value } in walk.values {
            let written = csv_value(value);
            for (index, row) in rows.iter_mut().enumerate() {
                if (at.is_none() || at == Some(index))
                    && let Some(cell) = row.get_mut(column)
                {
                    cell.clone_from(&written);
                }
            }
        }
        table.extend(rows);
    }
    table
}

/// Whether a field of CSV goes in quotes: with a comma, a quote, a line break, or a space at an end.
fn needs_quotes(written: &str) -> bool {
    written.contains(['"', ',', '\r', '\n'])
        || written.chars().next().is_some_and(is_js_space)
        || written.chars().next_back().is_some_and(is_js_space)
}

/// The text of a table as CSV: a field with a comma, a quote, a line break or a space at an end in quotes; CR LF after
/// every line.
#[must_use]
pub fn csv_text(table: &[Vec<String>]) -> String {
    let field = |written: &String| -> String {
        if needs_quotes(written) { format!("\"{}\"", written.replace('"', "\"\"")) } else { written.clone() }
    };
    let lines: Vec<String> = table.iter().map(|row| row.iter().map(field).collect::<Vec<_>>().join(",")).collect();
    format!("{}\r\n", lines.join("\r\n"))
}
