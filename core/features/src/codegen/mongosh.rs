//! Ported from `src/features/codegen/mongosh.ts`
//! Feature: codegen.mongosh
//!
//! The query or the pipeline as a statement of mongosh: `db.getCollection("orders").find(…)`, the values in mongosh
//! syntax laid out in 80 columns; a full program says the database first with `use("shop");`.

use super::layout::{LayoutStyle, laid_out, quoted};
use super::source::{CodeQuery, CodeTarget, CodeValue, code_value, collation_of, hint_of};
use datardo_shared::js::iso_string;
use datardo_shared::js::js_number_text;
use datardo_shared::json::Json;

const INDENT: &str = "  ";

/// A key as mongosh writes it: without quotes when it is an identifier.
#[must_use]
pub fn key_text(key: &str) -> String {
    let mut characters = key.chars();
    let identifier = characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '$');
    if identifier { key.to_owned() } else { quoted(key) }
}

/// A number as JavaScript writes it: `NaN`, `Infinity`, `-Infinity` for the special ones.
#[must_use]
pub fn javascript_number(value: f64) -> String {
    js_number_text(value)
}

/// A regular expression's pattern as the body of a `/…/` literal: each `/` escaped, its escapes kept.
#[must_use]
pub fn escaped_slashes(pattern: &str) -> String {
    let mut escaped = String::with_capacity(pattern.len());
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                escaped.push('\\');
                if let Some(next) = characters.next() {
                    escaped.push(next);
                }
            }
            '/' => escaped.push_str("\\/"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// A date as its text of ISO 8601 in UTC, to the millisecond.
#[must_use]
pub fn iso_text(time: f64) -> String {
    iso_string(time).unwrap_or_default()
}

fn scalar_text(value: &CodeValue<'_>) -> String {
    match value {
        CodeValue::Null => "null".to_owned(),
        CodeValue::Undefined => "undefined".to_owned(),
        CodeValue::Boolean(flag) => flag.to_string(),
        CodeValue::String(text) | CodeValue::Symbol(text) => quoted(text),
        CodeValue::Number(number) => javascript_number(*number),
        CodeValue::Long(digits) => format!("NumberLong({})", quoted(digits)),
        CodeValue::Decimal(digits) => format!("NumberDecimal({})", quoted(digits)),
        CodeValue::ObjectId(hex) => format!("ObjectId({})", quoted(hex)),
        CodeValue::Date(time) => format!("ISODate({})", quoted(&iso_text(*time))),
        CodeValue::Regex { pattern, options } => format!("/{}/{options}", escaped_slashes(pattern)),
        CodeValue::Uuid(text) => format!("UUID({})", quoted(text)),
        CodeValue::Binary { base64, subtype } => format!("BinData({}, {})", js_number_text(*subtype), quoted(base64)),
        CodeValue::Timestamp { t, i } => {
            format!("Timestamp({{ t: {}, i: {} }})", js_number_text(*t), js_number_text(*i))
        }
        CodeValue::MinKey => "MinKey()".to_owned(),
        CodeValue::MaxKey => "MaxKey()".to_owned(),
        CodeValue::Code(code) => format!("Code({})", quoted(code)),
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

/// A value in mongosh syntax, at a level of indentation.
#[must_use]
pub fn mongosh_value(json: &Json, level: usize) -> String {
    match code_value(json) {
        CodeValue::Array(items) => laid_out(
            &items.iter().map(|item| mongosh_value(item, level + 1)).collect::<Vec<_>>(),
            level,
            &style("[", "]", false),
        ),
        CodeValue::Document(entries) => laid_out(
            &entries
                .iter()
                .map(|(key, item)| format!("{}: {}", key_text(key), mongosh_value(item, level + 1)))
                .collect::<Vec<_>>(),
            level,
            &style("{", "}", true),
        ),
        scalar => scalar_text(&scalar),
    }
}

/// Feature: codegen.mongosh — the statement, or the whole program, for mongosh.
#[must_use]
pub fn mongosh_code(query: &CodeQuery, target: &CodeTarget) -> String {
    let collection = format!("db.getCollection({})", quoted(&target.collection));
    let call = match query {
        CodeQuery::Aggregate { pipeline } => {
            format!("{collection}.aggregate({})", mongosh_value(&Json::Array(pipeline.clone()), 0))
        }
        CodeQuery::Find { filter, projection, sort, collation, hint } => {
            let mut args = vec![mongosh_value(&Json::Object(filter.clone()), 0)];
            if let Some(projection) = projection {
                args.push(mongosh_value(&Json::Object(projection.clone()), 0));
            }
            let mut call = format!("{collection}.find({})", args.join(", "));
            if let Some(sort) = sort {
                call.push_str(&format!(".sort({})", mongosh_value(&Json::Object(sort.clone()), 0)));
            }
            if let Some(collation) = collation_of(collation.as_ref()) {
                call.push_str(&format!(".collation({})", mongosh_value(&Json::Object(collation.clone()), 0)));
            }
            if let Some(hint) = hint_of(hint.as_ref()) {
                call.push_str(&format!(".hint({})", mongosh_value(hint, 0)));
            }
            call
        }
    };
    if target.program { format!("use({});\n\n{call};\n", quoted(&target.database)) } else { format!("{call};\n") }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::testing::{
        assert_fixture, empty_find, find_example, find_filter, lines, pipeline_example, program,
    };
    use super::*;
    use serde_json::json;

    const FIND_TEXT: &str = "db.getCollection(\"orders\").find({
  status: \"paid\",
  customer: ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\"),
  createdAt: { $gte: ISODate(\"2024-01-01T00:00:00.000Z\") }
}, { total: 1, status: 1 }).sort({ createdAt: -1 });
";

    const PIPELINE_TEXT: &str = "db.getCollection(\"orders\").aggregate([
  { $match: { status: \"paid\" } },
  {
    $group: { _id: \"$customer\", total: { $sum: \"$total\" }, orders: { $sum: 1 } }
  },
  { $sort: { total: -1 } },
  { $limit: 10 }
]);
";

    mod codegen_mongosh {
        use super::*;

        #[test]
        fn writes_the_find_example() {
            assert_eq!(mongosh_code(&find_example(), &lines()), FIND_TEXT);
        }

        #[test]
        fn writes_the_find_example_as_a_full_program_after_use_shop() {
            assert_eq!(mongosh_code(&find_example(), &program()), format!("use(\"shop\");\n\n{FIND_TEXT}"));
        }

        #[test]
        fn writes_the_pipeline_example() {
            assert_eq!(mongosh_code(&pipeline_example(), &lines()), PIPELINE_TEXT);
        }

        #[test]
        fn writes_nothing_typed_as_a_find_of() {
            assert_eq!(mongosh_code(&empty_find(), &lines()), "db.getCollection(\"orders\").find({});\n");
        }

        #[test]
        fn gives_find_one_argument_when_there_is_a_sort_and_no_projection() {
            let query = CodeQuery::Find {
                filter: json!({ "status": "paid" }).as_object().cloned().unwrap(),
                projection: None,
                sort: json!({ "at": { "$numberInt": "1" } }).as_object().cloned(),
                collation: None,
                hint: None,
            };
            assert_eq!(
                mongosh_code(&query, &lines()),
                "db.getCollection(\"orders\").find({ status: \"paid\" }).sort({ at: 1 });\n"
            );
        }

        #[test]
        fn reaches_any_collection_with_get_collection() {
            let query =
                CodeQuery::Find { filter: find_filter(), projection: None, sort: None, collation: None, hint: None };
            let target = CodeTarget { collection: "my-coll.2024".to_owned(), ..lines() };
            assert!(mongosh_code(&query, &target).starts_with("db.getCollection(\"my-coll.2024\").find("));
        }

        /// The TypeScript parses the code with Babel's parser; here it is the code the TypeScript gave, which parsed.
        #[test]
        fn writes_text_that_parses_as_javascript() {
            assert_fixture("mongosh", mongosh_code);
        }
    }

    #[test]
    fn escapes_each_slash_and_keeps_the_escapes() {
        assert_eq!(escaped_slashes("a/b\\/c\\d\\"), "a\\/b\\/c\\d\\");
        assert_eq!(key_text("$gt"), "$gt");
        assert_eq!(key_text("a b"), "\"a b\"");
        assert_eq!(key_text("é"), "\"é\"");
        assert_eq!(key_text(""), "\"\"");
    }
}
