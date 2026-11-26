//! Ported from `src/features/transfer/csv-write.ts`
//! Feature: transfer.csv-write
//!
//! How documents become the rows and cells of a CSV export, the same way the table shows them: one column per leaf of
//! the table's columns, one row per document, and one row per element of an expanded array, the document's other
//! values repeated on each of those rows.

use super::types::{is_plain_object, is_subdocument, is_wrapper};
use datardo_shared::js::{
    LAST_TIME, is_js_space, iso_string, js_entries, js_keys, js_number_text, json_text, json_to_number, string_of,
};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// A column of the table (`table.columns`): its path, its dotted key, and its columns when it is expanded.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CsvColumn {
    /// The names of the fields from the document down to the column's value.
    pub path: Vec<String>,
    /// The path joined with dots, the header of the column.
    pub key: String,
    /// Some document has an array of sub-documents here: expanded, it gives one row per element.
    pub array: bool,
    /// The columns of an expanded column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<CsvColumn>>,
}

impl CsvColumn {
    /// The number of leaves under the column: one for a column that is not expanded.
    fn leaf_count(&self) -> usize {
        self.children.as_ref().map_or(1, |children| children.iter().map(Self::leaf_count).sum())
    }
}

/// The value at `path`, or `None` (missing) when a step is absent or its parent is not a sub-document.
fn value_at<'a>(source: Option<&'a Json>, path: &[String]) -> Option<&'a Json> {
    path.iter().try_fold(source?, |current, step| if is_subdocument(current) { current.get(step) } else { None })
}

/// The leaf columns, in order: a column that is not expanded is one leaf.
#[must_use]
pub fn leaf_columns(columns: &[CsvColumn]) -> Vec<&CsvColumn> {
    columns
        .iter()
        .flat_map(|column| match &column.children {
            None => vec![column],
            Some(children) => leaf_columns(children),
        })
        .collect()
}

/// The columns of documents with nothing expanded: the top-level fields as they come, `_id` first.
#[must_use]
pub fn plain_columns(documents: &[Json]) -> Vec<CsvColumn> {
    let mut keys: Vec<&String> = Vec::new();
    for document in documents {
        for key in document.as_object().map(js_keys).unwrap_or_default() {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    let ordered: Vec<&String> = if keys.iter().any(|key| key.as_str() == "_id") {
        keys.iter()
            .copied()
            .filter(|key| key.as_str() == "_id")
            .chain(keys.iter().copied().filter(|key| key.as_str() != "_id"))
            .collect()
    } else {
        keys
    };
    ordered
        .into_iter()
        .map(|key| CsvColumn { path: vec![key.clone()], key: key.clone(), array: false, children: None })
        .collect()
}

/// A value of a document at its column: at the row of an array's element, or at every row (`None`). `column` is `None`
/// for the mark that only says how many rows an expanded array gives.
struct Placed<'a> {
    at: Option<usize>,
    column: Option<usize>,
    value: Option<&'a Json>,
}

/// The values of a document, each at its column and at its row when it belongs to an element of an expanded array.
/// `first` is where the first leaf of the first of `nodes` is.
fn walk<'a>(
    nodes: &[CsvColumn],
    first: usize,
    source: Option<&'a Json>,
    base: usize,
    at: Option<usize>,
    placed: &mut Vec<Placed<'a>>,
) {
    let mut first = first;
    for node in nodes {
        let value = value_at(source, node.path.get(base..).unwrap_or_default());
        let children = node.children.as_deref();
        let elements = value.and_then(Json::as_array);
        match (children, elements) {
            (Some(children), _) if value.is_some_and(is_subdocument) => walk(children, first, source, base, at, placed),
            (Some(children), Some(elements)) if node.array && at.is_none() && !elements.is_empty() => {
                for (index, element) in elements.iter().enumerate() {
                    if is_subdocument(element) {
                        walk(children, first, Some(element), node.path.len(), Some(index), placed);
                    } else {
                        placed.push(Placed { at: Some(index), column: Some(first), value: Some(element) });
                    }
                }
                placed.push(Placed { at: Some(elements.len() - 1), column: None, value: None });
            }
            (Some(_), Some(elements)) if node.array && elements.is_empty() => {}
            _ => placed.push(Placed { at, column: Some(first), value }),
        }
        first += node.leaf_count();
    }
}

/// The header, then the rows of each document: one, or one per element of its expanded arrays.
#[must_use]
pub fn csv_table(documents: &[Json], columns: &[CsvColumn]) -> Vec<Vec<String>> {
    let leaves = leaf_columns(columns);
    let mut table: Vec<Vec<String>> = vec![leaves.iter().map(|leaf| leaf.key.clone()).collect()];
    for document in documents {
        let mut placed = Vec::new();
        walk(columns, 0, Some(document), 0, None, &mut placed);
        let count = placed.iter().map(|each| each.at.unwrap_or(0) + 1).max().unwrap_or(1).max(1);
        let mut rows: Vec<Vec<String>> = vec![vec![String::new(); leaves.len()]; count];
        for Placed { at, column, value } in &placed {
            let Some(column) = *column else {
                continue;
            };
            let cell = csv_value(*value);
            let targets: &mut [Vec<String>] = match at {
                None => &mut rows,
                Some(at) => rows.get_mut(*at..*at + 1).unwrap_or_default(),
            };
            for target in targets {
                // A column with no leaves (expanded, its columns hidden) writes past the last one, as JavaScript's
                // arrays grow when a cell beyond their end is set.
                if target.len() <= column {
                    target.resize(column + 1, String::new());
                }
                if let Some(slot) = target.get_mut(column) {
                    slot.clone_from(&cell);
                }
            }
        }
        table.extend(rows);
    }
    table
}

/// The wrappers whose cell is their inner text.
const INNER_TEXT: [&str; 5] = ["$oid", "$numberDecimal", "$numberLong", "$numberInt", "$numberDouble"];

/// A date of Extended JSON as ISO text: given as text, or as `$numberLong` milliseconds.
fn date_text(inner: &Json, whole: &Json) -> String {
    if let Json::String(text) = inner {
        return text.clone();
    }
    let milliseconds = if is_plain_object(inner) { json_to_number(inner.get("$numberLong")) } else { f64::NAN };
    if milliseconds.is_finite()
        && milliseconds.abs() <= LAST_TIME
        && let Some(text) = iso_string(milliseconds)
    {
        return text;
    }
    json_text(whole)
}

/// The text of a cell for a value of relaxed Extended JSON, as a spreadsheet reads it; `None` is a value that is
/// missing.
#[must_use]
pub fn csv_value(value: Option<&Json>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    match value {
        Json::Null => return String::new(),
        Json::String(text) => return text.clone(),
        Json::Number(number) => return js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::Bool(flag) => return flag.to_string(),
        _ => {}
    }
    let first = value.as_object().and_then(|object| js_entries(object).into_iter().next());
    if let Some((key, inner)) = first.filter(|_| is_wrapper(value)) {
        if INNER_TEXT.contains(&key.as_str()) {
            return string_of(Some(inner));
        }
        if key.as_str() == "$date" {
            return date_text(inner, value);
        }
    }
    json_text(value)
}

/// One cell as CSV: quoted when it holds `"`, `,`, CR or LF, or starts or ends with white space.
fn csv_cell(cell: &str) -> String {
    let quoted = cell.contains(['"', ',', '\r', '\n'])
        || cell.chars().next().is_some_and(is_js_space)
        || cell.chars().next_back().is_some_and(is_js_space);
    if quoted { format!("\"{}\"", cell.replace('"', "\"\"")) } else { cell.to_owned() }
}

/// The text of a table: cells joined by `,`, every row ending with CRLF.
#[must_use]
pub fn to_csv<R: AsRef<[String]>>(table: &[R]) -> String {
    table
        .iter()
        .map(|row| format!("{}\r\n", row.as_ref().iter().map(|cell| csv_cell(cell)).collect::<Vec<_>>().join(",")))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use serde_json::json;

    pub(crate) fn column(key: &str, array: bool, children: Option<Vec<CsvColumn>>) -> CsvColumn {
        CsvColumn { path: key.split('.').map(str::to_owned).collect(), key: key.to_owned(), array, children }
    }

    fn expanded() -> Vec<CsvColumn> {
        vec![
            column("_id", false, None),
            column("name", false, None),
            column("address", false, Some(vec![column("address.city", false, None)])),
            column("items", true, Some(vec![column("items.sku", false, None), column("items.qty", false, None)])),
        ]
    }

    fn table(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|row| row.iter().map(|cell| (*cell).to_owned()).collect()).collect()
    }

    fn fixture() -> Json {
        serde_json::from_str(include_str!("../../tests/fixtures/transfer/csv.json")).unwrap()
    }

    mod transfer_csv_write {
        use super::*;

        #[test]
        fn writes_each_value_of_the_table_of_examples_as_its_cell() {
            assert_eq!(csv_value(Some(&json!({ "$date": { "$numberLong": "0" } }))), "1970-01-01T00:00:00.000Z");
            assert_eq!(csv_value(Some(&json!({ "a": 1 }))), r#"{"a":1}"#);
            assert_eq!(csv_value(Some(&json!([1, "x"]))), r#"[1,"x"]"#);
            assert_eq!(csv_value(Some(&json!({ "$oid": "64b000000000000000000001" }))), "64b000000000000000000001");
            assert_eq!(csv_value(Some(&json!({ "$numberDecimal": "1.50" }))), "1.50");
            assert_eq!(csv_value(Some(&Json::Null)), "");
            assert_eq!(csv_value(Some(&json!(true))), "true");
            assert_eq!(to_csv(&table(&[&["a", "b"], &["1", "x,y"]])), "a,b\r\n1,\"x,y\"\r\n");
            assert_eq!(to_csv(&table(&[&[" padded"]])), "\" padded\"\r\n");
            assert_eq!(to_csv(&table(&[&["say \"hi\""]])), "\"say \"\"hi\"\"\"\r\n");
        }

        #[test]
        fn gives_one_row_per_element_of_an_expanded_array_the_other_values_repeated() {
            let document = json!({ "_id": 1, "name": "a", "address": { "city": "Rome" }, "items": [{ "sku": "x", "qty": 1 }, { "sku": "y" }] });
            assert_eq!(
                csv_table(&[document], &expanded()),
                table(&[
                    &["_id", "name", "address.city", "items.sku", "items.qty"],
                    &["1", "a", "Rome", "x", "1"],
                    &["1", "a", "Rome", "y", ""],
                ])
            );
        }

        #[test]
        fn gives_three_documents_four_rows_with_nothing_expanded() {
            let documents = [json!({ "_id": 1 }), json!({ "_id": 2, "b": "x" }), json!({ "_id": 3 })];
            assert_eq!(csv_table(&documents, &plain_columns(&documents)).len(), 4);
        }

        #[test]
        fn gives_a_document_whose_expanded_array_is_empty_one_row_its_columns_empty() {
            assert_eq!(
                csv_table(&[json!({ "_id": 1, "name": "a", "items": [] })], &expanded()),
                table(&[&["_id", "name", "address.city", "items.sku", "items.qty"], &["1", "a", "", "", ""]])
            );
        }

        #[test]
        fn leaves_out_a_hidden_column_and_follows_the_order_chosen() {
            let chosen = [column("name", false, None), column("_id", false, None)];
            assert_eq!(
                csv_table(&[json!({ "_id": 1, "name": "a", "secret": "s" })], &chosen),
                table(&[&["name", "_id"], &["a", "1"]])
            );
        }

        #[test]
        fn writes_the_cells_and_tables_the_typescript_wrote() {
            let fixture = fixture();
            for case in fixture["cells"].as_array().unwrap() {
                let value: Json = serde_json::from_str(case["value"].as_str().unwrap()).unwrap();
                assert_eq!(csv_value(Some(&value)), case["cell"].as_str().unwrap(), "{value}");
            }
            for case in fixture["csvTexts"].as_array().unwrap() {
                let rows: Vec<Vec<String>> = serde_json::from_value(case["table"].clone()).unwrap();
                assert_eq!(to_csv(&rows), case["text"].as_str().unwrap(), "{rows:?}");
            }
            for case in fixture["csvWriteTables"].as_array().unwrap() {
                let documents = case["documents"].as_array().unwrap();
                let columns: Vec<CsvColumn> = serde_json::from_value(case["columns"].clone()).unwrap();
                let expected: Vec<Vec<String>> = serde_json::from_value(case["table"].clone()).unwrap();
                assert_eq!(csv_table(documents, &columns), expected, "{columns:?}");
            }
            let plain = &fixture["csvWriteTables"][1];
            let columns: Vec<CsvColumn> = serde_json::from_value(plain["columns"].clone()).unwrap();
            assert_eq!(plain_columns(plain["documents"].as_array().unwrap()), columns);
        }
    }
}
