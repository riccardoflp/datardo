//! Ported from `src/features/table/copy-text.ts`
//! Feature: table.copy-text
//!
//! Writes documents in each of the formats `table.copy-as` offers: mongosh, Extended JSON, JSON Lines, JSON, YAML, an
//! insert command, CSV. Every type is kept in the formats that go back into a collection.

use super::copy::csv::{csv_table, csv_text};
use super::copy::plain::{copied_extended_json, plain_value};
use super::copy::yaml::yaml_of;
use super::types::{ColumnNode, Document};
use crate::query::format::{Layout, formatted_value};
use datardo_shared::js::{js_entries, json_quoted, json_text};
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};

/// A format of a copy, by the variant of its command.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum CopyFormat {
    Mongosh,
    ExtendedJson,
    JsonLines,
    Json,
    Yaml,
    InsertCommand,
    Csv,
}

/// The formats a copy offers, by the variant of their command.
pub const COPY_FORMATS: [CopyFormat; 7] = [
    CopyFormat::Mongosh,
    CopyFormat::ExtendedJson,
    CopyFormat::JsonLines,
    CopyFormat::Json,
    CopyFormat::Yaml,
    CopyFormat::InsertCommand,
    CopyFormat::Csv,
];

impl CopyFormat {
    /// The format's name, as the commands and the arguments write it: `extended-json`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mongosh => "mongosh",
            Self::ExtendedJson => "extended-json",
            Self::JsonLines => "json-lines",
            Self::Json => "json",
            Self::Yaml => "yaml",
            Self::InsertCommand => "insert-command",
            Self::Csv => "csv",
        }
    }

    /// The format of a name, or `None`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        COPY_FORMATS.into_iter().find(|format| format.name() == name)
    }
}

/// The formats of one document, in the order of the menu.
pub const ONE_DOCUMENT_FORMATS: [CopyFormat; 5] =
    [CopyFormat::Mongosh, CopyFormat::ExtendedJson, CopyFormat::Json, CopyFormat::Yaml, CopyFormat::InsertCommand];

/// The formats of several documents, in the order of the menu.
pub const SEVERAL_DOCUMENTS_FORMATS: [CopyFormat; 7] = [
    CopyFormat::Mongosh,
    CopyFormat::ExtendedJson,
    CopyFormat::JsonLines,
    CopyFormat::Json,
    CopyFormat::Yaml,
    CopyFormat::InsertCommand,
    CopyFormat::Csv,
];

/// A value as `JSON.stringify(value, null, 2)` writes it, at a depth of indentation.
fn indented(value: &Json, depth: usize) -> String {
    let inside = "  ".repeat(depth + 1);
    let closing = "  ".repeat(depth);
    match value {
        Json::Array(items) if !items.is_empty() => {
            let written: Vec<String> =
                items.iter().map(|item| format!("{inside}{}", indented(item, depth + 1))).collect();
            format!("[\n{}\n{closing}]", written.join(",\n"))
        }
        Json::Object(fields) if !fields.is_empty() => {
            let written: Vec<String> = js_entries(fields)
                .into_iter()
                .map(|(key, item)| format!("{inside}{}: {}", json_quoted(key), indented(item, depth + 1)))
                .collect();
            format!("{{\n{}\n{closing}}}", written.join(",\n"))
        }
        _ => json_text(value),
    }
}

fn insert_text(collection: &str, documents: &[Document]) -> String {
    let name = json_quoted(collection);
    match documents {
        [only] => format!(
            "db.getCollection({name}).insertOne({});",
            formatted_value(&Json::Object(only.clone()), Layout::Indented, None)
        ),
        _ => format!(
            "db.getCollection({name}).insertMany({});",
            formatted_value(&documents_value(documents), Layout::Indented, None)
        ),
    }
}

fn documents_value(documents: &[Document]) -> Json {
    Json::Array(documents.iter().cloned().map(Json::Object).collect())
}

/// Feature: table.copy-text
///
/// The text of documents in a format: one document as itself, several as the form for several (an array, a list, one
/// line each). `collection` names the collection of the insert commands; `columns`, the columns drawn, make the CSV.
#[must_use]
pub fn copy_text(documents: &[Document], format: CopyFormat, collection: &str, columns: &[ColumnNode]) -> String {
    let value = match documents {
        [only] => Json::Object(only.clone()),
        _ => documents_value(documents),
    };
    match format {
        CopyFormat::Mongosh => formatted_value(&value, Layout::Indented, None),
        CopyFormat::ExtendedJson => indented(&copied_extended_json(&value), 0),
        CopyFormat::JsonLines => documents
            .iter()
            .map(|document| format!("{}\n", json_text(&copied_extended_json(&Json::Object(document.clone())))))
            .collect(),
        CopyFormat::Json => indented(&to_json(&plain_value(&value, false)), 0),
        CopyFormat::Yaml => {
            if documents.is_empty() {
                "[]\n".to_owned()
            } else {
                yaml_of(&plain_value(&value, true))
            }
        }
        CopyFormat::InsertCommand => insert_text(collection, documents),
        CopyFormat::Csv => csv_text(&csv_table(documents, columns)),
    }
}

#[cfg(test)]
mod tests {
    mod table_copy_text {
        use super::super::*;
        use crate::connection::testing::from_json;
        use crate::query::parse::parsed_value;
        use crate::query::testing::every_type;
        use crate::table::detect_columns::columns_of_documents;
        use serde_json::json;

        fn document(value: Json) -> Document {
            from_json(value)
        }

        fn int(value: i32) -> Json {
            json!({ "$numberInt": value.to_string() })
        }

        /// The order of the tests, as canonical Extended JSON.
        fn order() -> Document {
            document(json!({
                "_id": { "$oid": "65f1c0de65f1c0de65f1c0de" },
                "status": "paid",
                "total": { "$numberDouble": "42.5" },
                "createdAt": { "$date": { "$numberLong": "1710498600000" } },
                "tags": ["a", "b"],
            }))
        }

        const MONGOSH: &str = "{\n  _id: ObjectId(\"65f1c0de65f1c0de65f1c0de\"),\n  status: \"paid\",\n  total: 42.5,\n  createdAt: ISODate(\"2024-03-15T10:30:00.000Z\"),\n  tags: [\n    \"a\",\n    \"b\"\n  ]\n}";

        pub(crate) fn two() -> Vec<Document> {
            vec![
                document(json!({ "_id": int(1), "status": "new" })),
                document(json!({ "_id": int(2), "status": "paid", "tags": ["x"] })),
            ]
        }

        #[test]
        fn writes_one_document_in_each_format() {
            let order = [order()];
            assert_eq!(copy_text(&order, CopyFormat::Mongosh, "orders", &[]), MONGOSH);
            assert_eq!(
                copy_text(&order, CopyFormat::ExtendedJson, "orders", &[]),
                "{\n  \"_id\": {\n    \"$oid\": \"65f1c0de65f1c0de65f1c0de\"\n  },\n  \"status\": \"paid\",\n  \"total\": 42.5,\n  \"createdAt\": {\n    \"$date\": \"2024-03-15T10:30:00.000Z\"\n  },\n  \"tags\": [\n    \"a\",\n    \"b\"\n  ]\n}"
            );
            assert_eq!(
                copy_text(&order, CopyFormat::Json, "orders", &[]),
                "{\n  \"_id\": \"65f1c0de65f1c0de65f1c0de\",\n  \"status\": \"paid\",\n  \"total\": 42.5,\n  \"createdAt\": \"2024-03-15T10:30:00.000Z\",\n  \"tags\": [\n    \"a\",\n    \"b\"\n  ]\n}"
            );
            assert_eq!(
                copy_text(&order, CopyFormat::Yaml, "orders", &[]),
                "_id: \"65f1c0de65f1c0de65f1c0de\"\nstatus: paid\ntotal: 42.5\ncreatedAt: 2024-03-15T10:30:00.000Z\ntags:\n  - a\n  - b\n"
            );
            assert_eq!(
                copy_text(&order, CopyFormat::InsertCommand, "orders", &[]),
                format!("db.getCollection(\"orders\").insertOne({MONGOSH});")
            );
        }

        #[test]
        fn writes_two_documents_as_json_lines_yaml_and_insert_many() {
            assert_eq!(
                copy_text(&two(), CopyFormat::JsonLines, "orders", &[]),
                "{\"_id\":1,\"status\":\"new\"}\n{\"_id\":2,\"status\":\"paid\",\"tags\":[\"x\"]}\n"
            );
            assert_eq!(
                copy_text(&two(), CopyFormat::Yaml, "orders", &[]),
                "- _id: 1\n  status: new\n- _id: 2\n  status: paid\n  tags:\n    - x\n"
            );
            assert_eq!(
                copy_text(&two(), CopyFormat::InsertCommand, "orders", &[]),
                "db.getCollection(\"orders\").insertMany([\n  {\n    _id: 1,\n    status: \"new\"\n  },\n  {\n    _id: 2,\n    status: \"paid\",\n    tags: [\n      \"x\"\n    ]\n  }\n]);"
            );
        }

        #[test]
        fn writes_csv_with_one_line_per_element_of_an_expanded_array_each_ending_with_cr_lf() {
            let mut documents = two();
            documents
                .push(document(json!({ "_id": int(3), "status": "a, b", "items": [{ "sku": "A" }, { "sku": "B" }] })));
            let columns = columns_of_documents(&documents, &["items"]);
            assert_eq!(
                copy_text(&documents, CopyFormat::Csv, "orders", &columns),
                "_id,status,tags,items.sku\r\n1,new,,\r\n2,paid,\"[\"\"x\"\"]\",\r\n3,\"a, b\",,A\r\n3,\"a, b\",,B\r\n"
            );
        }

        #[test]
        fn writes_a_decimal128_as_a_json_number_only_when_it_holds_it_as_written() {
            let prices =
                [document(json!({ "price": { "$numberDecimal": "12.50" }, "n": { "$numberDecimal": "12.5" } }))];
            assert_eq!(
                copy_text(&prices, CopyFormat::Json, "orders", &[]),
                "{\n  \"price\": \"12.50\",\n  \"n\": 12.5\n}"
            );
            assert_eq!(copy_text(&prices, CopyFormat::Yaml, "orders", &[]), "price: \"12.50\"\nn: 12.5\n");
        }

        #[test]
        fn keeps_the_types_of_the_numbers_in_mongosh_and_extended_json() {
            let numbers = [document(json!({
                "big": { "$numberLong": "9007199254740993" },
                "a": { "$numberInt": "5" },
                "b": { "$numberLong": "5" },
                "c": { "$numberDouble": "5.0" },
                "d": { "$numberDouble": "5.5" },
            }))];
            assert_eq!(
                copy_text(&numbers, CopyFormat::Mongosh, "orders", &[]),
                "{\n  big: NumberLong(\"9007199254740993\"),\n  a: 5,\n  b: NumberLong(5),\n  c: Double(5),\n  d: 5.5\n}"
            );
            let extended: Json =
                serde_json::from_str(&copy_text(&numbers, CopyFormat::ExtendedJson, "orders", &[])).unwrap();
            assert_eq!(
                extended,
                json!({
                    "big": { "$numberLong": "9007199254740993" },
                    "a": 5,
                    "b": { "$numberLong": "5" },
                    "c": { "$numberDouble": "5.0" },
                    "d": 5.5,
                })
            );
            assert!(copy_text(&numbers, CopyFormat::Json, "orders", &[]).contains("\"big\": \"9007199254740993\""));
        }

        #[test]
        fn writes_a_note_of_two_lines_as_a_block_in_yaml_a_string_yes_and_a_key_yes_in_quotes() {
            let note = [document(json!({ "note": "line one\nline two" }))];
            assert_eq!(copy_text(&note, CopyFormat::Yaml, "orders", &[]), "note: |-\n  line one\n  line two\n");
            assert!(copy_text(&note, CopyFormat::Mongosh, "orders", &[]).contains("\"line one\\nline two\""));
            assert_eq!(
                copy_text(&[document(json!({ "yes": "yes" }))], CopyFormat::Yaml, "orders", &[]),
                "\"yes\": \"yes\"\n"
            );
        }

        #[test]
        fn names_the_collection_as_it_is() {
            let first = two().remove(0);
            assert!(
                copy_text(&[first], CopyFormat::InsertCommand, "my-orders", &[])
                    .starts_with("db.getCollection(\"my-orders\").insertOne(")
            );
        }

        /// Not an `it` of the TypeScript: the texts it wrote for pages of every type, of the three people and of odd
        /// texts and numbers, in each format (`scripts/fixtures/table-copy.ts`).
        #[test]
        fn writes_in_each_format_what_the_typescript_writes() {
            let fixture: Json = serde_json::from_str(include_str!("../../tests/fixtures/table/copy.json")).unwrap();
            for page in fixture["copies"].as_array().unwrap() {
                let documents: Vec<Document> = from_json(page["documents"].clone());
                let columns: Vec<ColumnNode> = from_json(page["columns"].clone());
                for (format, expected) in page["texts"].as_object().unwrap() {
                    let format = CopyFormat::from_name(format).unwrap();
                    let written = copy_text(&documents, format, "my \"orders\"", &columns);
                    assert_eq!(written, expected.as_str().unwrap(), "{} in {}", page["name"], format.name());
                }
            }
        }

        #[test]
        fn gives_mongosh_that_query_parse_reads_back_with_every_type_m10() {
            let every = document(every_type().clone());
            let written = copy_text(&[every], CopyFormat::Mongosh, "orders", &[]);
            assert_eq!(parsed_value(&written, 0.0, &String::new), Ok(every_type().clone()));
        }
    }
}
