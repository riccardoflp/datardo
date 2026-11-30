//! Ported from `src/features/codegen/csharp.ts`
//! Feature: codegen.csharp
//!
//! The query or the pipeline as code for the .NET driver: `BsonDocument` values, the declarations and the results from
//! an `IMongoCollection<BsonDocument>` named `collection`; a full program is made of top-level statements that connect,
//! run it and print each document.

use super::java::long_suffixed;
use super::layout::{CODE_WIDTH, fits_on_one_line, indentation, quoted};
use super::nodejs::DEFAULT_URI;
use super::source::{
    CaseFirst, CodeQuery, CodeTarget, CodeValue, CollationFields, STRENGTHS, code_value, collation_fields, hex_number,
    hint_of,
};
use datardo_shared::js::{date_parts, utf16_length};
use datardo_shared::js::{is_whole_number_text, js_number_text};
use datardo_shared::json::Json;

const INDENT: &str = "    ";

fn number_text(value: f64) -> String {
    if value.is_nan() {
        return "double.NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "double.PositiveInfinity" } else { "double.NegativeInfinity" }.to_owned();
    }
    long_suffixed(value, &js_number_text(value))
}

fn date_text(time: f64) -> String {
    let Some(date) = date_parts(time) else {
        return "new DateTime(NaN, NaN, NaN, NaN, NaN, NaN, DateTimeKind.Utc).AddMilliseconds(NaN)".to_owned();
    };
    let base = format!(
        "new DateTime({}, {}, {}, {}, {}, {}, DateTimeKind.Utc)",
        date.year, date.month, date.day, date.hours, date.minutes, date.seconds
    );
    if date.milliseconds == 0 { base } else { format!("{base}.AddMilliseconds({})", date.milliseconds) }
}

fn scalar_text(value: &CodeValue<'_>) -> String {
    match value {
        CodeValue::Null => "BsonNull.Value".to_owned(),
        CodeValue::Undefined => "BsonUndefined.Value".to_owned(),
        CodeValue::Boolean(flag) => flag.to_string(),
        CodeValue::String(text) | CodeValue::Symbol(text) => quoted(text),
        CodeValue::Number(number) => number_text(*number),
        CodeValue::Long(digits) if is_whole_number_text(digits, true) => format!("{digits}L"),
        CodeValue::Long(digits) => format!("long.Parse({})", quoted(digits)),
        CodeValue::Decimal(digits) => format!("Decimal128.Parse({})", quoted(digits)),
        CodeValue::ObjectId(hex) => format!("new ObjectId({})", quoted(hex)),
        CodeValue::Date(time) => date_text(*time),
        CodeValue::Regex { pattern, options } => {
            format!("new BsonRegularExpression({}, {})", quoted(pattern), quoted(options))
        }
        CodeValue::Uuid(text) => {
            format!("new BsonBinaryData(Guid.Parse({}), GuidRepresentation.Standard)", quoted(text))
        }
        CodeValue::Binary { base64, subtype } => format!(
            "new BsonBinaryData(Convert.FromBase64String({}), (BsonBinarySubType){})",
            quoted(base64),
            hex_number(*subtype)
        ),
        CodeValue::Timestamp { t, i } => format!("new BsonTimestamp({}, {})", js_number_text(*t), js_number_text(*i)),
        CodeValue::MinKey => "BsonMinKey.Value".to_owned(),
        CodeValue::MaxKey => "BsonMaxKey.Value".to_owned(),
        CodeValue::Code(code) => format!("new BsonJavaScript({})", quoted(code)),
        CodeValue::Array(_) | CodeValue::Document(_) => String::new(),
    }
}

/// An initializer: on one line when it fits, otherwise with `{` and `}` on their own lines.
fn initializer(head: &str, items: &[String], level: usize) -> String {
    let single = format!("{head} {{ {} }}", items.join(", "));
    if fits_on_one_line(&single, INDENT, level) {
        return single;
    }
    let pad = indentation(INDENT, level + 1);
    let end = indentation(INDENT, level);
    let lines = items.iter().map(|item| format!("{pad}{item}")).collect::<Vec<_>>().join(",\n");
    format!("{head}\n{end}{{\n{lines}\n{end}}}")
}

/// A value as C# code, at a level of indentation.
#[must_use]
pub fn csharp_value(json: &Json, level: usize) -> String {
    match code_value(json) {
        CodeValue::Array(items) => {
            if items.is_empty() {
                return "new BsonArray()".to_owned();
            }
            let items: Vec<String> = items.iter().map(|item| csharp_value(item, level + 1)).collect();
            initializer("new BsonArray", &items, level)
        }
        CodeValue::Document(entries) => match entries.as_slice() {
            [] => "new BsonDocument()".to_owned(),
            // A document of one field is written with the constructor of two arguments.
            [(key, item)] => format!("new BsonDocument({}, {})", quoted(key), csharp_value(item, level)),
            _ => {
                let items: Vec<String> = entries
                    .iter()
                    .map(|(key, item)| format!("{{ {}, {} }}", quoted(key), csharp_value(item, level + 1)))
                    .collect();
                initializer("new BsonDocument", &items, level)
            }
        },
        scalar => scalar_text(&scalar),
    }
}

/// The array of stages: on one line when the whole array is at most 65 columns long.
const PIPELINE_WIDTH: usize = CODE_WIDTH - 15;

fn pipeline_text(pipeline: &[Json]) -> String {
    let stages: Vec<String> = pipeline.iter().map(|stage| csharp_value(stage, 1)).collect();
    let single = format!("new[] {{ {} }}", stages.join(", "));
    if !single.contains('\n') && utf16_length(&single) <= PIPELINE_WIDTH {
        return single;
    }
    let lines = stages.iter().map(|stage| format!("{INDENT}{stage}")).collect::<Vec<_>>().join(",\n");
    format!("new[]\n{{\n{lines}\n}}")
}

fn lines_of(query: &CodeQuery) -> (Vec<String>, String) {
    match query {
        CodeQuery::Aggregate { pipeline } => (
            vec![format!("var pipeline = {};", pipeline_text(pipeline))],
            "collection.Aggregate<BsonDocument>(pipeline).ToList()".to_owned(),
        ),
        CodeQuery::Find { filter, projection, sort, collation, hint } => {
            let mut declarations = vec![format!("var filter = {};", csharp_value(&Json::Object(filter.clone()), 0))];
            // The fluent find has no collation or hint of its own: they go in the options of Find.
            let mut options = Vec::new();
            if let Some(collation) = collation_fields(collation.as_ref()) {
                options.push(format!("Collation = {}", csharp_collation(&collation)));
            }
            if let Some(hint) = hint_of(hint.as_ref()) {
                options.push(format!("Hint = {}", csharp_value(hint, 0)));
            }
            let mut call = if options.is_empty() {
                "collection.Find(filter)".to_owned()
            } else {
                declarations.push(format!("var options = new FindOptions {{ {} }};", options.join(", ")));
                "collection.Find(filter, options)".to_owned()
            };
            if let Some(sort) = sort {
                declarations.push(format!("var sort = {};", csharp_value(&Json::Object(sort.clone()), 0)));
                call.push_str(".Sort(sort)");
            }
            if let Some(projection) = projection {
                declarations.push(format!("var projection = {};", csharp_value(&Json::Object(projection.clone()), 0)));
                call.push_str(".Project(projection)");
            }
            (declarations, format!("{call}.ToList()"))
        }
    }
}

/// `new Collation("it", strength: …)` of the .NET driver.
fn csharp_collation(collation: &CollationFields) -> String {
    let mut args = vec![quoted(&collation.locale)];
    if let Some(case_level) = collation.case_level {
        args.push(format!("caseLevel: {case_level}"));
    }
    if let Some(case_first) = collation.case_first {
        let name = match case_first {
            CaseFirst::Upper => "Upper",
            CaseFirst::Lower => "Lower",
            CaseFirst::Off => "Off",
        };
        args.push(format!("caseFirst: CollationCaseFirst.{name}"));
    }
    if let Some(strength) = collation.strength {
        args.push(format!("strength: CollationStrength.{}", STRENGTHS[usize::from(strength - 1)]));
    }
    if let Some(numeric_ordering) = collation.numeric_ordering {
        args.push(format!("numericOrdering: {numeric_ordering}"));
    }
    if let Some(shifted) = collation.alternate_shifted {
        args.push(format!("alternate: CollationAlternate.{}", if shifted { "Shifted" } else { "NonIgnorable" }));
    }
    if let Some(punct) = collation.max_variable_punct {
        args.push(format!("maxVariable: CollationMaxVariable.{}", if punct { "Punctuation" } else { "Space" }));
    }
    if let Some(normalization) = collation.normalization {
        args.push(format!("normalization: {normalization}"));
    }
    if let Some(backwards) = collation.backwards {
        args.push(format!("backwards: {backwards}"));
    }
    format!("new Collation({})", args.join(", "))
}

/// Feature: codegen.csharp — the lines, or the whole program, for the .NET driver.
#[must_use]
pub fn csharp_code(query: &CodeQuery, target: &CodeTarget) -> String {
    let (declarations, call) = lines_of(query);
    if !target.program {
        return format!("{}\n\nvar results = {call};\n", declarations.join("\n"));
    }
    let mut lines = vec![
        "using MongoDB.Bson;".to_owned(),
        "using MongoDB.Driver;".to_owned(),
        String::new(),
        format!("var uri = Environment.GetEnvironmentVariable(\"MONGODB_URI\") ?? {};", quoted(DEFAULT_URI)),
        "var client = new MongoClient(uri);".to_owned(),
        format!(
            "var collection = client.GetDatabase({}).GetCollection<BsonDocument>({});",
            quoted(&target.database),
            quoted(&target.collection)
        ),
        String::new(),
    ];
    lines.extend(declarations);
    lines.extend(
        ["", &format!("foreach (var doc in {call})"), "{", "    Console.WriteLine(doc);", "}", ""].map(str::to_owned),
    );
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::testing::{
        assert_fixture, date, document, empty_find, find_example, find_filter, lines, pipeline_example, program,
    };
    use super::*;
    use serde_json::json;

    const DECLARATIONS: &str = "var filter = new BsonDocument
{
    { \"status\", \"paid\" },
    { \"customer\", new ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\") },
    { \"createdAt\", new BsonDocument(\"$gte\", new DateTime(2024, 1, 1, 0, 0, 0, DateTimeKind.Utc)) }
};
var sort = new BsonDocument(\"createdAt\", -1);
var projection = new BsonDocument { { \"total\", 1 }, { \"status\", 1 } };
";

    fn full_program() -> String {
        format!(
            "using MongoDB.Bson;
using MongoDB.Driver;

var uri = Environment.GetEnvironmentVariable(\"MONGODB_URI\") ?? \"mongodb://localhost:27017\";
var client = new MongoClient(uri);
var collection = client.GetDatabase(\"shop\").GetCollection<BsonDocument>(\"orders\");

{DECLARATIONS}
foreach (var doc in collection.Find(filter).Sort(sort).Project(projection).ToList())
{{
    Console.WriteLine(doc);
}}
"
        )
    }

    const PIPELINE_LINES: &str = "var pipeline = new[]
{
    new BsonDocument(\"$match\", new BsonDocument(\"status\", \"paid\")),
    new BsonDocument(\"$group\", new BsonDocument
    {
        { \"_id\", \"$customer\" },
        { \"total\", new BsonDocument(\"$sum\", \"$total\") },
        { \"orders\", new BsonDocument(\"$sum\", 1) }
    }),
    new BsonDocument(\"$sort\", new BsonDocument(\"total\", -1)),
    new BsonDocument(\"$limit\", 10)
};

var results = collection.Aggregate<BsonDocument>(pipeline).ToList();
";

    fn find(filter: Json) -> CodeQuery {
        CodeQuery::Find { filter: document(filter), projection: None, sort: None, collation: None, hint: None }
    }

    mod codegen_csharp {
        use super::*;

        #[test]
        fn writes_the_find_example() {
            assert_eq!(
                csharp_code(&find_example(), &lines()),
                format!(
                    "{DECLARATIONS}\nvar results = collection.Find(filter).Sort(sort).Project(projection).ToList();\n"
                )
            );
        }

        #[test]
        fn writes_the_find_example_as_a_full_program() {
            assert_eq!(csharp_code(&find_example(), &program()), full_program());
        }

        #[test]
        fn writes_the_pipeline_example() {
            assert_eq!(csharp_code(&pipeline_example(), &lines()), PIPELINE_LINES);
        }

        #[test]
        fn writes_nothing_typed_as_new_bson_document() {
            assert_eq!(
                csharp_code(&empty_find(), &lines()),
                "var filter = new BsonDocument();\n\nvar results = collection.Find(filter).ToList();\n"
            );
        }

        #[test]
        fn ends_a_find_with_a_projection_and_no_sort_with_project_projection_to_list() {
            let query = CodeQuery::Find {
                filter: find_filter(),
                projection: Some(document(json!({ "total": 1 }))),
                sort: None,
                collation: None,
                hint: None,
            };
            assert!(csharp_code(&query, &lines()).ends_with("collection.Find(filter).Project(projection).ToList();\n"));
        }

        #[test]
        fn writes_null_as_bson_null_value() {
            assert!(
                csharp_code(&find(json!({ "a": null })), &lines())
                    .contains("var filter = new BsonDocument(\"a\", BsonNull.Value);")
            );
        }

        #[test]
        fn adds_the_milliseconds_of_a_date_with_add_milliseconds_and_nothing_without() {
            let code = |iso: &str| csharp_code(&find(json!({ "a": date(iso) })), &lines());
            assert!(
                code("2024-03-01T10:20:30.123Z")
                    .contains("new DateTime(2024, 3, 1, 10, 20, 30, DateTimeKind.Utc).AddMilliseconds(123)")
            );
            assert!(!code("2024-03-01T10:20:30.000Z").contains("AddMilliseconds"));
        }

        #[test]
        fn writes_a_uuid_with_guid_representation_standard() {
            let uuid = json!({ "$binary": { "base64": "OyQRAeK7QlWMr0E2xWapYg==", "subType": "04" } });
            assert!(csharp_code(&find(json!({ "u": uuid })), &lines()).contains(
                "new BsonBinaryData(Guid.Parse(\"3b241101-e2bb-4255-8caf-4136c566a962\"), GuidRepresentation.Standard)"
            ));
        }

        #[test]
        fn gives_what_the_typescript_gave_for_each_query_of_the_fixture() {
            assert_fixture("csharp", csharp_code);
        }
    }
}
