//! Ported from `src/features/codegen/nodejs.ts`
//! Feature: codegen.nodejs
//!
//! The query or the pipeline as code for the Node.js driver: the declarations of `filter`, `projection`, `sort` or
//! `pipeline`, and the cursor from a connected `MongoClient` named `client`; a full program is an ES module that
//! imports the BSON classes its values use, connects, prints each document and closes the client.

use super::layout::{LayoutStyle, laid_out, quoted};
use super::mongosh::{escaped_slashes, iso_text, javascript_number, key_text};
use super::source::{CodeQuery, CodeTarget, CodeValue, code_value, collation_of, hex_number, hint_of};
use datardo_shared::js::js_number_text;
use datardo_shared::json::Json;
use std::collections::BTreeSet;

const INDENT: &str = "  ";

/// The connection string a program uses when `MONGODB_URI` is not set.
pub const DEFAULT_URI: &str = "mongodb://localhost:27017";

/// What a value needs: the names a program imports, kept in order as text.
pub type Needs = BTreeSet<&'static str>;

fn using(needs: &mut Needs, name: &'static str, written: String) -> String {
    needs.insert(name);
    written
}

fn regex_text(pattern: &str, options: &str, needs: &mut Needs) -> String {
    if options.chars().all(|option| matches!(option, 'i' | 'm' | 's' | 'u')) && !pattern.is_empty() {
        return format!("/{}/{options}", escaped_slashes(pattern));
    }
    using(needs, "BSONRegExp", format!("new BSONRegExp({}, {})", quoted(pattern), quoted(options)))
}

fn scalar_text(value: &CodeValue<'_>, needs: &mut Needs) -> String {
    match value {
        CodeValue::Null => "null".to_owned(),
        CodeValue::Undefined => "undefined".to_owned(),
        CodeValue::Boolean(flag) => flag.to_string(),
        CodeValue::String(text) | CodeValue::Symbol(text) => quoted(text),
        CodeValue::Number(number) => javascript_number(*number),
        CodeValue::Long(digits) => using(needs, "Long", format!("Long.fromString({})", quoted(digits))),
        CodeValue::Decimal(digits) => using(needs, "Decimal128", format!("Decimal128.fromString({})", quoted(digits))),
        CodeValue::ObjectId(hex) => using(needs, "ObjectId", format!("new ObjectId({})", quoted(hex))),
        CodeValue::Date(time) => format!("new Date({})", quoted(&iso_text(*time))),
        CodeValue::Regex { pattern, options } => regex_text(pattern, options, needs),
        CodeValue::Uuid(text) => using(needs, "UUID", format!("new UUID({})", quoted(text))),
        CodeValue::Binary { base64, subtype } => using(
            needs,
            "Binary",
            format!("new Binary(Buffer.from({}, \"base64\"), {})", quoted(base64), hex_number(*subtype)),
        ),
        CodeValue::Timestamp { t, i } => using(
            needs,
            "Timestamp",
            format!("new Timestamp({{ t: {}, i: {} }})", js_number_text(*t), js_number_text(*i)),
        ),
        CodeValue::MinKey => using(needs, "MinKey", "new MinKey()".to_owned()),
        CodeValue::MaxKey => using(needs, "MaxKey", "new MaxKey()".to_owned()),
        CodeValue::Code(code) => using(needs, "Code", format!("new Code({})", quoted(code))),
        CodeValue::Array(_) | CodeValue::Document(_) => String::new(),
    }
}

fn style(open: &str, close: &str, spaced: bool) -> LayoutStyle {
    LayoutStyle {
        indent: INDENT.to_owned(),
        open: open.to_owned(),
        close: close.to_owned(),
        spaced,
        trailing_comma: false,
    }
}

/// A value as Node.js code, at a level of indentation; the BSON classes it uses are added to `needs`.
#[must_use]
pub fn nodejs_value(json: &Json, level: usize, needs: &mut Needs) -> String {
    match code_value(json) {
        CodeValue::Array(items) => {
            let items: Vec<String> = items.iter().map(|item| nodejs_value(item, level + 1, needs)).collect();
            laid_out(&items, level, &style("[", "]", false))
        }
        CodeValue::Document(entries) => {
            let items: Vec<String> = entries
                .iter()
                .map(|(key, item)| format!("{}: {}", key_text(key), nodejs_value(item, level + 1, needs)))
                .collect();
            laid_out(&items, level, &style("{", "}", true))
        }
        scalar => scalar_text(&scalar, needs),
    }
}

/// The declarations and the call that makes the cursor.
fn lines_of(query: &CodeQuery, target: &CodeTarget, needs: &mut Needs) -> (Vec<String>, String) {
    let collection = format!("client.db({}).collection({})", quoted(&target.database), quoted(&target.collection));
    match query {
        CodeQuery::Aggregate { pipeline } => (
            vec![format!("const pipeline = {};", nodejs_value(&Json::Array(pipeline.clone()), 0, needs))],
            format!("{collection}.aggregate(pipeline)"),
        ),
        CodeQuery::Find { filter, projection, sort, collation, hint } => {
            let mut declarations =
                vec![format!("const filter = {};", nodejs_value(&Json::Object(filter.clone()), 0, needs))];
            let mut options: Vec<&str> = Vec::new();
            if let Some(projection) = projection {
                declarations
                    .push(format!("const projection = {};", nodejs_value(&Json::Object(projection.clone()), 0, needs)));
                options.push("projection");
            }
            if let Some(sort) = sort {
                declarations.push(format!("const sort = {};", nodejs_value(&Json::Object(sort.clone()), 0, needs)));
                options.push("sort");
            }
            if let Some(collation) = collation_of(collation.as_ref()) {
                declarations
                    .push(format!("const collation = {};", nodejs_value(&Json::Object(collation.clone()), 0, needs)));
                options.push("collation");
            }
            if let Some(hint) = hint_of(hint.as_ref()) {
                declarations.push(format!("const hint = {};", nodejs_value(hint, 0, needs)));
                options.push("hint");
            }
            let second = if options.is_empty() { String::new() } else { format!(", {{ {} }}", options.join(", ")) };
            (declarations, format!("{collection}.find(filter{second})"))
        }
    }
}

/// Feature: codegen.nodejs — the lines, or the whole program, for the Node.js driver.
#[must_use]
pub fn nodejs_code(query: &CodeQuery, target: &CodeTarget) -> String {
    let mut needs = Needs::new();
    let (declarations, call) = lines_of(query, target, &mut needs);
    if !target.program {
        return format!("{}\n\nconst cursor = {call};\n", declarations.join("\n"));
    }
    let imports = std::iter::once("MongoClient").chain(needs.iter().copied()).collect::<Vec<_>>().join(", ");
    let mut lines = vec![
        format!("import {{ {imports} }} from \"mongodb\";"),
        String::new(),
        format!("const client = new MongoClient(process.env.MONGODB_URI ?? {});", quoted(DEFAULT_URI)),
        String::new(),
    ];
    lines.extend(declarations);
    lines.extend(
        [
            "",
            "try {",
            &format!("  const cursor = {call};"),
            "  for await (const doc of cursor) {",
            "    console.log(doc);",
            "  }",
            "} finally {",
            "  await client.close();",
            "}",
            "",
        ]
        .map(str::to_owned),
    );
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::testing::{
        assert_fixture, document, empty_find, find_example, find_filter, lines, pipeline_example, program,
    };
    use super::*;
    use serde_json::json;

    const FIND_LINES: &str = "const filter = {
  status: \"paid\",
  customer: new ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\"),
  createdAt: { $gte: new Date(\"2024-01-01T00:00:00.000Z\") }
};
const projection = { total: 1, status: 1 };
const sort = { createdAt: -1 };
";

    const PIPELINE_LINES: &str = "const pipeline = [
  { $match: { status: \"paid\" } },
  {
    $group: { _id: \"$customer\", total: { $sum: \"$total\" }, orders: { $sum: 1 } }
  },
  { $sort: { total: -1 } },
  { $limit: 10 }
];

const cursor = client.db(\"shop\").collection(\"orders\").aggregate(pipeline);
";

    mod codegen_nodejs {
        use super::*;

        #[test]
        fn writes_the_find_example() {
            assert_eq!(
                nodejs_code(&find_example(), &lines()),
                format!(
                    "{FIND_LINES}\nconst cursor = client.db(\"shop\").collection(\"orders\").find(filter, {{ projection, sort }});\n"
                )
            );
        }

        #[test]
        fn writes_the_find_example_as_a_full_program_of_20_lines() {
            let code = nodejs_code(&find_example(), &program());
            assert!(code.starts_with(&format!(
                "import {{ MongoClient, ObjectId }} from \"mongodb\";\n\nconst client = new MongoClient(process.env.MONGODB_URI ?? \"mongodb://localhost:27017\");\n\n{FIND_LINES}"
            )));
            assert!(code.ends_with("} finally {\n  await client.close();\n}\n"));
            let all: Vec<&str> = code.split('\n').collect();
            let shown = &all[..all.len() - 1];
            assert_eq!(shown.len(), 20);
            let start = shown.iter().position(|line| *line == "try {").unwrap() + 1;
            let end = shown.iter().position(|line| *line == "} finally {").unwrap();
            assert_eq!(
                &shown[start..end],
                [
                    "  const cursor = client.db(\"shop\").collection(\"orders\").find(filter, { projection, sort });",
                    "  for await (const doc of cursor) {",
                    "    console.log(doc);",
                    "  }",
                ]
            );
        }

        #[test]
        fn writes_the_pipeline_example() {
            assert_eq!(nodejs_code(&pipeline_example(), &lines()), PIPELINE_LINES);
        }

        #[test]
        fn writes_nothing_typed_as_a_filter_of() {
            assert_eq!(
                nodejs_code(&empty_find(), &lines()),
                "const filter = {};\n\nconst cursor = client.db(\"shop\").collection(\"orders\").find(filter);\n"
            );
        }

        #[test]
        fn imports_mongo_client_bson_reg_exp_decimal128_long_in_that_order() {
            let filter = document(json!({
                "a": { "$numberLong": "5" },
                "b": { "$numberDecimal": "0.10" },
                "c": { "$regularExpression": { "pattern": "^a", "options": "x" } }
            }));
            let code = nodejs_code(
                &CodeQuery::Find { filter, projection: None, sort: None, collation: None, hint: None },
                &program(),
            );
            assert_eq!(
                code.split('\n').next().unwrap(),
                "import { MongoClient, BSONRegExp, Decimal128, Long } from \"mongodb\";"
            );
        }

        #[test]
        fn ends_a_find_with_a_projection_and_no_sort_with_find_filter_projection() {
            let query = CodeQuery::Find {
                filter: find_filter(),
                projection: Some(document(json!({ "total": 1 }))),
                sort: None,
                collation: None,
                hint: None,
            };
            assert!(nodejs_code(&query, &lines()).ends_with(".find(filter, { projection });\n"));
        }

        /// The TypeScript parses the code with Babel's parser; here it is the code the TypeScript gave, which parsed.
        #[test]
        fn writes_lines_and_programs_that_parse_as_an_es_module() {
            assert_fixture("nodejs", nodejs_code);
        }
    }
}
