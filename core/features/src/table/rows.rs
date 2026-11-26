//! Ported from `src/features/table/rows.ts`
//! Feature: table.rows
//!
//! Lays the documents out as rows: one row per document, one sub-row per element when an array is expanded, the cells
//! of an expanded group across the group where the value is not what the group expects; and the colors the formatting
//! rules give the rows and the cells (`table.format-table`), each with the line its tooltip adds.

use super::detect_columns::leaf_count;
use super::format_table::{DocumentFormat, DrawnColor, TableFormat, color_of_cell, value_in};
use super::parts::rule_summary::formatting_line;
use super::text;
use super::types::{ColumnNode, Document, RowKey, row_key_of};
use crate::query::mongosh::ejson::subdocument;
use datardo_shared::formatting_rules::FormatRule;
use datardo_shared::json::Json;
use serde::Serialize;

pub use super::parts::values::{MOST_ELEMENTS, value_at};

/// What a cell holds: a value, no value (a field the document does not have), the filler of a group, or the elements
/// left out.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CellContent {
    /// A value.
    Value {
        /// The value.
        value: Json,
    },
    /// A field the document does not have.
    Missing,
    /// The filler of a group.
    Filler,
    /// The elements left out.
    More {
        /// How many.
        count: usize,
    },
}

/// The element of an expanded array a cell is of: the array's key and the element's index.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CellElement {
    /// The key of the array.
    pub array: String,
    /// The index of the element.
    pub index: usize,
}

/// A color of a row or a cell, with the line its tooltip adds: *Formatting: { status: "failed" } (red)*.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PaintedColor {
    /// How it is drawn.
    pub drawn: DrawnColor,
    /// The line of the tooltip.
    pub line: String,
}

/// A cell of a row.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    /// The key of its column: a leaf, or a group when the cell is across the whole group.
    pub column: String,
    /// How many drawn columns it covers.
    pub span: usize,
    /// The first sub-row it covers, from 0.
    pub sub_row: usize,
    /// How many sub-rows it covers.
    pub height: usize,
    /// What it holds.
    pub content: CellContent,
    /// For a cell of an element of an expanded array: the array and the element.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<CellElement>,
    /// What the tooltip says before the value, for a value that is not what its group expects.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The color a cell rule gives it, over its row's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<PaintedColor>,
}

/// The formatting of the page: the colors `table.format-table` gave, and the rules that gave them, for the lines.
#[derive(Clone, PartialEq, Debug)]
pub struct RowsFormatting {
    /// The colors.
    pub format: TableFormat,
    /// The rules.
    pub rules: Vec<FormatRule>,
}

/// A document as rows.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Row {
    /// Its number from the first document of the query, in the column `#`.
    pub number: usize,
    /// Its key.
    pub key: RowKey,
    /// How many sub-rows it covers.
    pub height: usize,
    /// Its cells.
    pub cells: Vec<Cell>,
    /// The color a row rule gives every cell of its sub-rows but the row number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<PaintedColor>,
}

fn content_of(value: Option<&Json>) -> CellContent {
    value.map_or(CellContent::Missing, |value| CellContent::Value { value: value.clone() })
}

/// How many sub-rows a document needs: one per shown element of its expanded arrays, and one for the elements left
/// out.
#[must_use]
pub fn row_height(document: &Document, nodes: &[ColumnNode]) -> usize {
    let mut height = 1;
    for node in nodes {
        let Some(children) = &node.children else {
            continue;
        };
        let value = value_in(document, &node.path);
        match value {
            Some(Json::Array(elements)) if node.array && !elements.is_empty() => {
                let shown = elements.len().min(MOST_ELEMENTS) + usize::from(elements.len() > MOST_ELEMENTS);
                height = height.max(shown);
            }
            _ => {
                if subdocument(value).is_some() {
                    height = height.max(row_height(document, children));
                }
            }
        }
    }
    height
}

/// The sub-rows a cell covers, and the element it is of.
#[derive(Clone)]
struct Span {
    sub_row: usize,
    height: usize,
    element: Option<CellElement>,
}

/// Where the cells of a part of a row are: the object their paths start from, and the sub-rows they cover.
struct Where<'a> {
    base: &'a Document,
    /// The length of the path of `base` from the document: 0 for the document, that of the array for an element.
    depth: usize,
    span: Span,
}

fn across(node: &ColumnNode, span: &Span, content: CellContent, note: Option<String>) -> Cell {
    let note = if content == CellContent::Missing { None } else { note };
    Cell {
        column: node.key.clone(),
        span: leaf_count(node),
        sub_row: span.sub_row,
        height: span.height,
        content,
        element: span.element.clone(),
        note,
        color: None,
    }
}

fn element_cells(node: &ColumnNode, elements: &[Json], at: &Where<'_>) -> Vec<Cell> {
    let children = node.children.as_deref().unwrap_or_default();
    let shown = &elements[..elements.len().min(MOST_ELEMENTS)];
    let mut cells: Vec<Cell> = Vec::new();
    for (index, element) in shown.iter().enumerate() {
        let span = Span {
            sub_row: at.span.sub_row + index,
            height: 1,
            element: Some(CellElement { array: node.key.clone(), index }),
        };
        match subdocument(Some(element)) {
            Some(base) => cells.extend(cells_of(children, &Where { base, depth: node.path.len(), span })),
            None => cells.push(across(
                node,
                &span,
                content_of(Some(element)),
                Some(text::rows::not_subdocument_element(&node.key)),
            )),
        }
    }
    let left = elements.len() - shown.len();
    let used = shown.len() + usize::from(left > 0);
    if left > 0 {
        let span = Span { sub_row: at.span.sub_row + shown.len(), height: 1, element: at.span.element.clone() };
        cells.push(across(node, &span, CellContent::More { count: left }, None));
    }
    if used < at.span.height {
        let span =
            Span { sub_row: at.span.sub_row + used, height: at.span.height - used, element: at.span.element.clone() };
        cells.push(across(node, &span, CellContent::Filler, None));
    }
    cells
}

fn cells_of(nodes: &[ColumnNode], at: &Where<'_>) -> Vec<Cell> {
    nodes
        .iter()
        .flat_map(|node| {
            let value = value_in(at.base, node.path.get(at.depth..).unwrap_or_default());
            let Some(children) = &node.children else {
                return vec![across(node, &at.span, content_of(value), None)];
            };
            if node.array && node.array_depth.is_none() && at.span.element.is_none() {
                return match value {
                    Some(Json::Array(elements)) if !elements.is_empty() => element_cells(node, elements, at),
                    _ => vec![across(node, &at.span, content_of(value), Some(text::rows::not_array(&node.key)))],
                };
            }
            if subdocument(value).is_some() {
                cells_of(children, at)
            } else {
                vec![across(node, &at.span, content_of(value), Some(text::rows::not_subdocument(&node.key)))]
            }
        })
        .collect()
}

fn painted(drawn: Option<&DrawnColor>, rules: &[FormatRule]) -> Option<PaintedColor> {
    let drawn = drawn?;
    let rule = rules.iter().find(|each| each.id() == drawn.rule)?;
    Some(PaintedColor { drawn: drawn.clone(), line: formatting_line(rule, drawn) })
}

fn painted_cells(cells: Vec<Cell>, format: &DocumentFormat, rules: &[FormatRule]) -> Vec<Cell> {
    cells
        .into_iter()
        .map(|cell| match painted(color_of_cell(format, &cell), rules) {
            None => cell,
            Some(color) => Cell { color: Some(color), ..cell },
        })
        .collect()
}

/// Feature: table.rows
///
/// The rows of the documents of a page under the columns to draw: each document's number from the first of the query,
/// its height in sub-rows and its cells; with the formatting of the page, the color of each row and cell.
#[must_use]
pub fn rows_of_documents(
    documents: &[Document],
    columns: &[ColumnNode],
    first_number: usize,
    formatting: Option<&RowsFormatting>,
) -> Vec<Row> {
    documents
        .iter()
        .enumerate()
        .map(|(index, document)| {
            let height = row_height(document, columns);
            let span = Span { sub_row: 0, height, element: None };
            let cells = cells_of(columns, &Where { base: document, depth: 0, span });
            let format = formatting.and_then(|formatting| formatting.format.documents.get(index));
            let rules = formatting.map_or(&[][..], |formatting| formatting.rules.as_slice());
            let color = painted(format.and_then(|format| format.row.as_ref()), rules);
            Row {
                number: first_number + index,
                key: row_key_of(document, index),
                height,
                cells: match format {
                    None => cells,
                    Some(format) => painted_cells(cells, format, rules),
                },
                color,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    mod table_rows {
        use super::super::*;
        use crate::connection::testing::{assert_match, from_json};
        use crate::table::detect_columns::columns_of_documents;
        use crate::table::format_table::table_format;
        use crate::table::testing::{condition, people};
        use serde_json::json;

        fn int(value: usize) -> Json {
            json!({ "$numberInt": value.to_string() })
        }

        fn cells_of<'a>(row: &'a Row, column: &str) -> Vec<&'a Cell> {
            row.cells.iter().filter(|cell| cell.column == column).collect()
        }

        fn people_rows() -> Vec<Row> {
            let people = people();
            rows_of_documents(&people, &columns_of_documents(&people, &["items"]), 1, None)
        }

        #[test]
        fn lays_ada_out_on_two_sub_rows_her_other_cells_covering_both() {
            let ada = &people_rows()[0];
            assert_eq!(ada.height, 2);
            let skus: Vec<&CellContent> = cells_of(ada, "items.sku").into_iter().map(|cell| &cell.content).collect();
            assert_eq!(skus, [&CellContent::Value { value: json!("A1") }, &CellContent::Value { value: json!("B2") }]);
            let options: Vec<bool> =
                cells_of(ada, "items.options").into_iter().map(|cell| cell.content == CellContent::Missing).collect();
            assert_eq!(options, [true, false]);
            assert_match(&cells_of(ada, "name"), &json!([{ "subRow": 0, "height": 2 }]));
            assert_match(cells_of(ada, "items.sku")[1], &json!({ "element": { "array": "items", "index": 1 } }));
        }

        #[test]
        fn shows_bob_s_empty_items_once_across_the_group_with_its_note() {
            let bob = &people_rows()[1];
            assert_eq!(bob.height, 1);
            assert_match(
                &cells_of(bob, "items"),
                &json!([{
                    "span": 4,
                    "content": { "kind": "value", "value": [] },
                    "note": "items is not an array of sub-documents here",
                }]),
            );
        }

        #[test]
        fn shows_cy_s_7_across_the_group_on_his_second_sub_row() {
            let cy = &people_rows()[2];
            assert_eq!(cy.height, 2);
            assert_match(
                &cells_of(cy, "items"),
                &json!([{ "subRow": 1, "span": 4, "note": "This element of items is not a sub-document" }]),
            );
        }

        #[test]
        fn shows_unknown_across_the_columns_of_address_for_bob() {
            let people = people();
            let rows = rows_of_documents(&people, &columns_of_documents(&people, &["address"]), 1, None);
            assert_match(
                &cells_of(&rows[1], "address"),
                &json!([{
                    "span": 3,
                    "content": { "kind": "value", "value": "unknown" },
                    "note": "address is not a sub-document here",
                }]),
            );
        }

        #[test]
        fn gives_25_elements_a_height_of_21_the_last_saying_how_many_are_left_out() {
            let items: Vec<Json> = (0..25).map(|index| json!({ "sku": index.to_string() })).collect();
            let many: Document = from_json(json!({ "_id": int(9), "items": items }));
            let page = [many];
            let row = rows_of_documents(&page, &columns_of_documents(&page, &["items"]), 1, None).remove(0);
            assert_eq!(row.height, 21);
            assert_match(
                row.cells.last().unwrap(),
                &json!({ "subRow": 20, "content": { "kind": "more", "count": 5 } }),
            );
        }

        #[test]
        fn numbers_the_rows_from_the_first_document_of_the_query() {
            let people = people();
            let rows = rows_of_documents(&people, &columns_of_documents(&people, &["items"]), 101, None);
            let numbers: Vec<usize> = rows.iter().map(|row| row.number).collect();
            assert_eq!(numbers, [101, 102, 103]);
        }

        #[test]
        fn lays_two_expanded_arrays_side_by_side_filling_under_the_shorter_one() {
            let document: Document = from_json(json!({
                "_id": int(1),
                "items": [{ "sku": "A" }, { "sku": "B" }],
                "payments": [{ "n": int(1) }, { "n": int(2) }, { "n": int(3) }],
            }));
            let page = [document];
            let row = rows_of_documents(&page, &columns_of_documents(&page, &["items", "payments"]), 1, None).remove(0);
            assert_eq!(row.height, 3);
            assert_match(cells_of(&row, "payments.n")[2], &json!({ "subRow": 2 }));
            let filler = row.cells.iter().find(|cell| cell.column.starts_with("items") && cell.sub_row == 2);
            assert_eq!(filler.map(|cell| &cell.content), Some(&CellContent::Filler));
        }

        /// Not an `it` of the TypeScript: the colors and the rows it gave the three people with rules of every kind
        /// (`scripts/fixtures/table-copy.ts`).
        #[test]
        fn lays_out_and_colors_the_three_people_as_the_typescript_does() {
            use crate::connection::testing::assert_json;
            let fixture: Json = serde_json::from_str(include_str!("../../tests/fixtures/table/copy.json")).unwrap();
            let fixture = &fixture["rows"];
            let rules: Vec<FormatRule> = from_json(fixture["rules"].clone());
            let expanded: Vec<String> = from_json(fixture["expanded"].clone());
            let people = people();
            let format = table_format(&rules, &people, false, 0.0);
            assert_json(&format, &fixture["format"]);
            let formatting = RowsFormatting { format, rules };
            let rows = rows_of_documents(&people, &columns_of_documents(&people, &expanded), 41, Some(&formatting));
            assert_json(&rows, &fixture["rows"]);
        }

        #[test]
        fn colors_the_row_of_a_failed_order_and_the_cell_of_a_big_amount_with_the_line_of_the_tooltip() {
            let page: Vec<Document> = vec![
                from_json(json!({ "_id": int(1), "status": "failed", "amount": int(1500) })),
                from_json(json!({ "_id": int(2), "status": "ok", "amount": int(5) })),
            ];
            let columns = columns_of_documents(&page, &[] as &[&str]);
            let rules = vec![
                FormatRule::Condition(condition("r1", "{ status: \"failed\" }", "red", None)),
                FormatRule::Condition(condition("r2", "{ amount: { $gt: 1000 } }", "orange", Some("amount"))),
            ];
            let formatting = RowsFormatting { format: table_format(&rules, &page, false, 0.0), rules };
            let rows = rows_of_documents(&page, &columns, 1, Some(&formatting));
            assert_match(
                &rows[0].color,
                &json!({ "drawn": { "color": "red", "percent": 12 }, "line": "Formatting: { status: \"failed\" } (red)" }),
            );
            let amount = rows[0].cells.iter().find(|cell| cell.column == "amount").unwrap();
            assert_match(&amount.color, &json!({ "drawn": { "color": "orange", "percent": 28 } }));
            assert_eq!(rows[1].color, None);
        }
    }
}
