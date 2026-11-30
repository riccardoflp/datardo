//! Ported from `src/features/codegen/python.ts`
//! Feature: codegen.python
//!
//! The query or the pipeline as code for PyMongo: the declarations of `query`, `projection`, `sort` (a list of pairs)
//! or `pipeline`, and the cursor from a `MongoClient` named `client`; a full program imports what its values need,
//! connects, and prints each document.

use super::layout::{LayoutStyle, laid_out, quoted};
use super::nodejs::{DEFAULT_URI, Needs};
use super::source::{CodeQuery, CodeTarget, CodeValue, code_value, collation_of, hint_of};
use crate::chart::types::JsonDocument;
use datardo_shared::js::date_parts;
use datardo_shared::js::js_entries;
use datardo_shared::js::{is_whole_number_text, js_number_text};
use datardo_shared::json::Json;
use std::cmp::Ordering;

const INDENT: &str = "    ";
const DATE_IMPORT: &str = "from datetime import datetime, timezone";
const BINARY_IMPORT: &str = "from bson.binary import Binary";

fn using(needs: &mut Needs, line: &'static str, written: String) -> String {
    needs.insert(line);
    written
}

fn number_text(value: f64) -> String {
    if value.is_nan() {
        return "float(\"nan\")".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "float(\"inf\")" } else { "float(\"-inf\")" }.to_owned();
    }
    js_number_text(value)
}

/// A date: the time only when it is not midnight UTC, the microseconds only when it has milliseconds.
fn date_text(time: f64) -> String {
    let Some(date) = date_parts(time) else {
        return "datetime(NaN, NaN, NaN, NaN, NaN, NaN, NaN, tzinfo=timezone.utc)".to_owned();
    };
    let mut parts = vec![date.year.to_string(), date.month.to_string(), date.day.to_string()];
    if date.hours != 0 || date.minutes != 0 || date.seconds != 0 || date.milliseconds != 0 {
        parts.extend([date.hours.to_string(), date.minutes.to_string(), date.seconds.to_string()]);
    }
    if date.milliseconds != 0 {
        parts.push((date.milliseconds * 1000).to_string());
    }
    format!("datetime({}, tzinfo=timezone.utc)", parts.join(", "))
}

fn scalar_text(value: &CodeValue<'_>, needs: &mut Needs) -> String {
    match value {
        CodeValue::Null | CodeValue::Undefined => "None".to_owned(),
        CodeValue::Boolean(flag) => if *flag { "True" } else { "False" }.to_owned(),
        CodeValue::String(text) | CodeValue::Symbol(text) => quoted(text),
        CodeValue::Number(number) => number_text(*number),
        CodeValue::Long(digits) => {
            let written = if is_whole_number_text(digits, true) { digits.clone() } else { quoted(digits) };
            using(needs, "from bson.int64 import Int64", format!("Int64({written})"))
        }
        CodeValue::Decimal(digits) => {
            using(needs, "from bson.decimal128 import Decimal128", format!("Decimal128({})", quoted(digits)))
        }
        CodeValue::ObjectId(hex) => using(needs, "from bson import ObjectId", format!("ObjectId({})", quoted(hex))),
        CodeValue::Date(time) => using(needs, DATE_IMPORT, date_text(*time)),
        CodeValue::Regex { pattern, options } => {
            using(needs, "from bson.regex import Regex", format!("Regex({}, {})", quoted(pattern), quoted(options)))
        }
        CodeValue::Uuid(text) => {
            needs.insert("from uuid import UUID");
            using(needs, BINARY_IMPORT, format!("Binary.from_uuid(UUID({}))", quoted(text)))
        }
        CodeValue::Binary { base64, subtype } => {
            needs.insert("import base64");
            using(
                needs,
                BINARY_IMPORT,
                format!("Binary(base64.b64decode({}), {})", quoted(base64), js_number_text(*subtype)),
            )
        }
        CodeValue::Timestamp { t, i } => using(
            needs,
            "from bson.timestamp import Timestamp",
            format!("Timestamp({}, {})", js_number_text(*t), js_number_text(*i)),
        ),
        CodeValue::MinKey => using(needs, "from bson.min_key import MinKey", "MinKey()".to_owned()),
        CodeValue::MaxKey => using(needs, "from bson.max_key import MaxKey", "MaxKey()".to_owned()),
        CodeValue::Code(code) => using(needs, "from bson.code import Code", format!("Code({})", quoted(code))),
        CodeValue::Array(_) | CodeValue::Document(_) => String::new(),
    }
}

fn style(open: &str, close: &str) -> LayoutStyle {
    LayoutStyle {
        indent: INDENT.to_owned(),
        open: open.to_owned(),
        close: close.to_owned(),
        spaced: false,
        trailing_comma: false,
    }
}

/// A value as Python code, at a level of indentation; the import lines it needs are added to `needs`.
#[must_use]
pub fn python_value(json: &Json, level: usize, needs: &mut Needs) -> String {
    match code_value(json) {
        CodeValue::Array(items) => {
            let items: Vec<String> = items.iter().map(|item| python_value(item, level + 1, needs)).collect();
            laid_out(&items, level, &style("[", "]"))
        }
        CodeValue::Document(entries) => {
            let items: Vec<String> = entries
                .iter()
                .map(|(key, item)| format!("{}: {}", quoted(key), python_value(item, level + 1, needs)))
                .collect();
            laid_out(&items, level, &style("{", "}"))
        }
        scalar => scalar_text(&scalar, needs),
    }
}

/// A sort as PyMongo's list of pairs, in the order of its fields: `[("createdAt", -1)]`.
fn sort_list(sort: &JsonDocument, needs: &mut Needs) -> String {
    let pairs: Vec<String> = js_entries(sort)
        .into_iter()
        .map(|(key, value)| format!("({}, {})", quoted(key), python_value(value, 1, needs)))
        .collect();
    laid_out(&pairs, 0, &style("[", "]"))
}

fn lines_of(query: &CodeQuery, collection: &str, needs: &mut Needs) -> (Vec<String>, String) {
    match query {
        CodeQuery::Aggregate { pipeline } => (
            vec![format!("pipeline = {}", python_value(&Json::Array(pipeline.clone()), 0, needs))],
            format!("{collection}.aggregate(pipeline)"),
        ),
        CodeQuery::Find { filter, projection, sort, collation, hint } => {
            let mut declarations = vec![format!("query = {}", python_value(&Json::Object(filter.clone()), 0, needs))];
            let mut args = vec!["query"];
            if let Some(projection) = projection {
                declarations
                    .push(format!("projection = {}", python_value(&Json::Object(projection.clone()), 0, needs)));
                args.push("projection");
            }
            if let Some(sort) = sort {
                declarations.push(format!("sort = {}", sort_list(sort, needs)));
                args.push("sort=sort");
            }
            if let Some(collation) = collation_of(collation.as_ref()) {
                declarations.push(format!("collation = {}", python_value(&Json::Object(collation.clone()), 0, needs)));
                args.push("collation=collation");
            }
            if let Some(hint) = hint_of(hint.as_ref()) {
                // PyMongo takes the keys of an index as it takes a sort: a list of (key, direction) pairs.
                let written = match hint {
                    Json::Object(keys) => sort_list(keys, needs),
                    name => python_value(name, 0, needs),
                };
                declarations.push(format!("hint = {written}"));
                args.push("hint=hint");
            }
            (declarations, format!("{collection}.find({})", args.join(", ")))
        }
    }
}

/// Code units in order, `import` lines before `from` lines.
fn import_order(a: &&str, b: &&str) -> Ordering {
    a.starts_with("from").cmp(&b.starts_with("from")).then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
}

/// Whether an import line is of the standard library: `^(import base64|from (datetime|uuid) )`.
fn is_standard_library(line: &str) -> bool {
    line.starts_with("import base64") || line.starts_with("from datetime ") || line.starts_with("from uuid ")
}

/// Feature: codegen.python — the lines, or the whole program, for PyMongo.
#[must_use]
pub fn python_code(query: &CodeQuery, target: &CodeTarget) -> String {
    let mut needs = Needs::new();
    let collection = if target.program {
        "collection".to_owned()
    } else {
        format!("client[{}][{}]", quoted(&target.database), quoted(&target.collection))
    };
    let (declarations, call) = lines_of(query, &collection, &mut needs);
    if !target.program {
        return format!("{}\n\ncursor = {call}\n", declarations.join("\n"));
    }
    let mut standard: Vec<&str> = needs.iter().copied().filter(|line| is_standard_library(line)).collect();
    standard.sort_by(import_order);
    let mut driver: Vec<&str> = needs.iter().copied().filter(|line| !is_standard_library(line)).collect();
    driver.sort_by(import_order);
    let mut lines: Vec<String> = vec!["import os".to_owned()];
    lines.extend(standard.into_iter().map(str::to_owned));
    lines.extend([String::new(), "from pymongo import MongoClient".to_owned()]);
    lines.extend(driver.into_iter().map(str::to_owned));
    lines.extend([
        String::new(),
        format!("client = MongoClient(os.environ.get(\"MONGODB_URI\", {}))", quoted(DEFAULT_URI)),
        format!("collection = client[{}][{}]", quoted(&target.database), quoted(&target.collection)),
        String::new(),
    ]);
    lines.extend(declarations);
    lines.extend([String::new(), format!("for doc in {call}:"), "    print(doc)".to_owned(), String::new()]);
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::testing::{
        assert_fixture, document, empty_find, find_example, find_filter, int, lines, pipeline_example, program,
    };
    use super::*;
    use serde_json::json;

    const DECLARATIONS: &str = "query = {
    \"status\": \"paid\",
    \"customer\": ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\"),
    \"createdAt\": {\"$gte\": datetime(2024, 1, 1, tzinfo=timezone.utc)}
}
projection = {\"total\": 1, \"status\": 1}
sort = [(\"createdAt\", -1)]
";

    fn full_program() -> String {
        format!(
            "import os
from datetime import datetime, timezone

from pymongo import MongoClient
from bson import ObjectId

client = MongoClient(os.environ.get(\"MONGODB_URI\", \"mongodb://localhost:27017\"))
collection = client[\"shop\"][\"orders\"]

{DECLARATIONS}
for doc in collection.find(query, projection, sort=sort):
    print(doc)
"
        )
    }

    const PIPELINE_LINES: &str = "pipeline = [
    {\"$match\": {\"status\": \"paid\"}},
    {
        \"$group\": {\"_id\": \"$customer\", \"total\": {\"$sum\": \"$total\"}, \"orders\": {\"$sum\": 1}}
    },
    {\"$sort\": {\"total\": -1}},
    {\"$limit\": 10}
]

cursor = client[\"shop\"][\"orders\"].aggregate(pipeline)
";

    mod codegen_python {
        use super::*;

        #[test]
        fn writes_the_find_example() {
            assert_eq!(
                python_code(&find_example(), &lines()),
                format!("{DECLARATIONS}\ncursor = client[\"shop\"][\"orders\"].find(query, projection, sort=sort)\n")
            );
        }

        #[test]
        fn writes_the_find_example_as_a_full_program() {
            assert_eq!(python_code(&find_example(), &program()), full_program());
        }

        #[test]
        fn writes_the_pipeline_example() {
            assert_eq!(python_code(&pipeline_example(), &lines()), PIPELINE_LINES);
        }

        #[test]
        fn writes_nothing_typed_as_a_query_of_and_an_empty_pipeline_as() {
            assert_eq!(
                python_code(&empty_find(), &lines()),
                "query = {}\n\ncursor = client[\"shop\"][\"orders\"].find(query)\n"
            );
            let code = python_code(&CodeQuery::Aggregate { pipeline: Vec::new() }, &lines());
            assert_eq!(code.split('\n').next().unwrap(), "pipeline = []");
        }

        #[test]
        fn ends_a_find_with_a_sort_and_no_projection_with_find_query_sort_sort() {
            let query = CodeQuery::Find {
                filter: find_filter(),
                projection: None,
                sort: Some(document(json!({ "at": int(1) }))),
                collation: None,
                hint: None,
            };
            assert!(python_code(&query, &lines()).ends_with(".find(query, sort=sort)\n"));
        }

        #[test]
        fn writes_a_sort_as_a_list_of_pairs_in_the_order_of_its_fields() {
            let sort = document(json!({ "status": int(1), "createdAt": int(-1) }));
            let code = python_code(
                &CodeQuery::Find {
                    filter: document(json!({})),
                    projection: None,
                    sort: Some(sort),
                    collation: None,
                    hint: None,
                },
                &lines(),
            );
            assert!(code.contains("sort = [(\"status\", 1), (\"createdAt\", -1)]\n"));
        }

        #[test]
        fn puts_the_imports_of_the_standard_library_first_then_those_of_the_driver() {
            let filter = document(json!({
                "n": { "$numberLong": "7" },
                "u": { "$binary": { "base64": "OyQRAeK7QlWMr0E2xWapYg==", "subType": "04" } },
                "b": { "$binary": { "base64": "AQID", "subType": "00" } }
            }));
            let code = python_code(
                &CodeQuery::Find { filter, projection: None, sort: None, collation: None, hint: None },
                &program(),
            );
            assert_eq!(
                code.split('\n').take(8).collect::<Vec<_>>(),
                [
                    "import os",
                    "import base64",
                    "from uuid import UUID",
                    "",
                    "from pymongo import MongoClient",
                    "from bson.binary import Binary",
                    "from bson.int64 import Int64",
                    "",
                ]
            );
        }

        #[test]
        fn writes_true_false_and_null_as_true_false_and_none() {
            let filter = document(json!({ "a": true, "b": false, "c": null }));
            let code = python_code(
                &CodeQuery::Find { filter, projection: None, sort: None, collation: None, hint: None },
                &lines(),
            );
            assert!(code.contains("query = {\"a\": True, \"b\": False, \"c\": None}"));
        }

        #[test]
        fn gives_what_the_typescript_gave_for_each_query_of_the_fixture() {
            assert_fixture("python", python_code);
        }
    }
}
