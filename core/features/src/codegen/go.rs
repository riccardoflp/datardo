//! Ported from `src/features/codegen/go.ts`
//! Feature: codegen.go
//!
//! The query or the pipeline as code for version 2 of the Go driver: `bson.D` documents and `bson.A` arrays indented
//! with tabs, the declarations and the cursor from a collection named `collection` and a context named `ctx`, then the
//! small functions its values need; a full program connects, runs it, reads every result and prints each.

use super::layout::{LayoutStyle, hex_byte, indentation, laid_out, quoted};
use super::nodejs::DEFAULT_URI;
use super::source::{
    CaseFirst, CodeQuery, CodeTarget, CodeValue, CollationFields, base64_bytes, code_value, collation_fields,
    hex_number, hint_of, parse_hex_int,
};
use datardo_shared::js::date_parts;
use datardo_shared::js::js_entries;
use datardo_shared::js::{is_whole_number_text, js_number_text};
use datardo_shared::json::Json;
use std::collections::BTreeSet;

const INDENT: &str = "\t";

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A function a value may need, written after the code; in the order of their names, `decimal128` first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum GoFunction {
    /// `decimal128`, for a Decimal128.
    Decimal128,
    /// `objectID`, for an ObjectId.
    ObjectId,
}

impl GoFunction {
    /// Its name, as the code calls it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Decimal128 => "decimal128",
            Self::ObjectId => "objectID",
        }
    }

    /// Its text.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::ObjectId => {
                "func objectID(hex string) bson.ObjectID {\n\tid, err := bson.ObjectIDFromHex(hex)\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\treturn id\n}"
            }
            Self::Decimal128 => {
                "func decimal128(s string) bson.Decimal128 {\n\td, err := bson.ParseDecimal128(s)\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\treturn d\n}"
            }
        }
    }
}

/// What Go code needs: the packages of the standard library it imports, and the functions it calls.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct GoNeeds {
    /// The packages of the standard library.
    pub imports: BTreeSet<&'static str>,
    /// The functions.
    pub functions: BTreeSet<GoFunction>,
}

fn number_text(value: f64, needs: &mut GoNeeds) -> String {
    if value.is_finite() {
        return js_number_text(value);
    }
    needs.imports.insert("math");
    if value.is_nan() {
        "math.NaN()"
    } else if value > 0.0 {
        "math.Inf(1)"
    } else {
        "math.Inf(-1)"
    }
    .to_owned()
}

fn bytes_text(bytes: &[String]) -> String {
    format!("[]byte{{{}}}", bytes.join(", "))
}

fn date_text(time: f64) -> String {
    let Some(date) = date_parts(time) else {
        return "bson.NewDateTimeFromTime(time.Date(NaN, time., NaN, NaN, NaN, NaN, NaN, time.UTC))".to_owned();
    };
    let month = usize::try_from(date.month).ok().and_then(|month| MONTHS.get(month.wrapping_sub(1))).unwrap_or(&"");
    let parts = [
        date.year.to_string(),
        format!("time.{month}"),
        date.day.to_string(),
        date.hours.to_string(),
        date.minutes.to_string(),
        date.seconds.to_string(),
        (u64::from(date.milliseconds) * 1_000_000).to_string(),
        "time.UTC".to_owned(),
    ];
    format!("bson.NewDateTimeFromTime(time.Date({}))", parts.join(", "))
}

/// The bytes of a UUID's text, each as `Number.parseInt` of two of its hexadecimal digits reads it.
fn uuid_bytes(text: &str) -> Vec<String> {
    let hex: Vec<u16> = text.encode_utf16().filter(|unit| *unit != u16::from(b'-')).collect();
    hex.chunks(2).take(hex.len() / 2).map(|pair| hex_number(parse_hex_int(&String::from_utf16_lossy(pair)))).collect()
}

fn scalar_text(value: &CodeValue<'_>, needs: &mut GoNeeds) -> String {
    match value {
        CodeValue::Null => "nil".to_owned(),
        CodeValue::Undefined => "bson.Undefined{}".to_owned(),
        CodeValue::Boolean(flag) => flag.to_string(),
        CodeValue::String(text) | CodeValue::Symbol(text) => quoted(text),
        CodeValue::Number(number) => number_text(*number, needs),
        CodeValue::Long(digits) if is_whole_number_text(digits, true) => format!("int64({digits})"),
        CodeValue::Long(_) => "int64(0)".to_owned(),
        CodeValue::Decimal(digits) => {
            needs.functions.insert(GoFunction::Decimal128);
            format!("decimal128({})", quoted(digits))
        }
        CodeValue::ObjectId(hex) => {
            needs.functions.insert(GoFunction::ObjectId);
            format!("objectID({})", quoted(hex))
        }
        CodeValue::Date(time) => {
            needs.imports.insert("time");
            date_text(*time)
        }
        CodeValue::Regex { pattern, options } => {
            format!("bson.Regex{{Pattern: {}, Options: {}}}", quoted(pattern), quoted(options))
        }
        CodeValue::Uuid(text) => format!("bson.Binary{{Subtype: 0x04, Data: {}}}", bytes_text(&uuid_bytes(text))),
        CodeValue::Binary { base64, subtype } => {
            let bytes: Vec<String> = base64_bytes(base64).into_iter().map(|byte| hex_byte(u32::from(byte))).collect();
            format!("bson.Binary{{Subtype: {}, Data: {}}}", hex_number(*subtype), bytes_text(&bytes))
        }
        CodeValue::Timestamp { t, i } => {
            format!("bson.Timestamp{{T: {}, I: {}}}", js_number_text(*t), js_number_text(*i))
        }
        CodeValue::MinKey => "bson.MinKey{}".to_owned(),
        CodeValue::MaxKey => "bson.MaxKey{}".to_owned(),
        CodeValue::Code(code) => format!("bson.JavaScript({})", quoted(code)),
        CodeValue::Array(_) | CodeValue::Document(_) => String::new(),
    }
}

fn style(open: &str) -> LayoutStyle {
    LayoutStyle {
        indent: INDENT.to_owned(),
        open: open.to_owned(),
        close: "}".to_owned(),
        spaced: false,
        trailing_comma: true,
    }
}

/// A document as `bson.D`, its fields in order.
fn document_text(entries: &[(&String, &Json)], level: usize, needs: &mut GoNeeds) -> String {
    let items: Vec<String> = entries
        .iter()
        .map(|(key, item)| format!("{{Key: {}, Value: {}}}", quoted(key), go_value(item, level + 1, needs)))
        .collect();
    laid_out(&items, level, &style("bson.D{"))
}

/// A value as Go code, at a level of indentation; the imports and functions it needs are added to `needs`.
#[must_use]
pub fn go_value(json: &Json, level: usize, needs: &mut GoNeeds) -> String {
    match code_value(json) {
        CodeValue::Array(items) => {
            let items: Vec<String> = items.iter().map(|item| go_value(item, level + 1, needs)).collect();
            laid_out(&items, level, &style("bson.A{"))
        }
        CodeValue::Document(entries) => document_text(&entries, level, needs),
        scalar => scalar_text(&scalar, needs),
    }
}

/// `&options.Collation{Locale: "it", …}` of the Go driver.
fn go_collation(collation: &CollationFields) -> String {
    let mut fields = vec![format!("Locale: {}", quoted(&collation.locale))];
    if let Some(case_level) = collation.case_level {
        fields.push(format!("CaseLevel: {case_level}"));
    }
    if let Some(case_first) = collation.case_first {
        let name = match case_first {
            CaseFirst::Upper => "upper",
            CaseFirst::Lower => "lower",
            CaseFirst::Off => "off",
        };
        fields.push(format!("CaseFirst: {}", quoted(name)));
    }
    if let Some(strength) = collation.strength {
        fields.push(format!("Strength: {strength}"));
    }
    if let Some(numeric_ordering) = collation.numeric_ordering {
        fields.push(format!("NumericOrdering: {numeric_ordering}"));
    }
    if let Some(shifted) = collation.alternate_shifted {
        fields.push(format!("Alternate: {}", quoted(if shifted { "shifted" } else { "non-ignorable" })));
    }
    if let Some(punct) = collation.max_variable_punct {
        fields.push(format!("MaxVariable: {}", quoted(if punct { "punct" } else { "space" })));
    }
    if let Some(normalization) = collation.normalization {
        fields.push(format!("Normalization: {normalization}"));
    }
    if let Some(backwards) = collation.backwards {
        fields.push(format!("Backwards: {backwards}"));
    }
    format!("&options.Collation{{{}}}", fields.join(", "))
}

fn lines_of(query: &CodeQuery, level: usize, needs: &mut GoNeeds) -> (Vec<String>, String) {
    let (filter, projection, sort, collation, hint) = match query {
        CodeQuery::Aggregate { pipeline } => {
            let stages: Vec<String> = pipeline.iter().map(|stage| go_value(stage, level + 1, needs)).collect();
            let pipeline = laid_out(&stages, level, &style("mongo.Pipeline{"));
            return (vec![format!("pipeline := {pipeline}")], "collection.Aggregate(ctx, pipeline)".to_owned());
        }
        CodeQuery::Find { filter, projection, sort, collation, hint } => (filter, projection, sort, collation, hint),
    };
    let mut declarations = vec![format!("filter := {}", document_text(&js_entries(filter), level, needs))];
    let mut setters: Vec<&str> = Vec::new();
    if let Some(projection) = projection {
        declarations.push(format!("projection := {}", go_value(&Json::Object(projection.clone()), level, needs)));
        setters.push(".SetProjection(projection)");
    }
    if let Some(sort) = sort {
        declarations.push(format!("sort := {}", go_value(&Json::Object(sort.clone()), level, needs)));
        setters.push(".SetSort(sort)");
    }
    if let Some(collation) = collation_fields(collation.as_ref()) {
        declarations.push(format!("collation := {}", go_collation(&collation)));
        setters.push(".SetCollation(collation)");
    }
    if let Some(hint) = hint_of(hint.as_ref()) {
        declarations.push(format!("hint := {}", go_value(hint, level, needs)));
        setters.push(".SetHint(hint)");
    }
    if setters.is_empty() {
        return (declarations, "collection.Find(ctx, filter)".to_owned());
    }
    declarations.push(format!("opts := options.Find(){}", setters.concat()));
    (declarations, "collection.Find(ctx, filter, opts)".to_owned())
}

/// The functions the code uses, `decimal128` before `objectID`, after an empty line.
fn functions_text(needs: &GoNeeds) -> String {
    if needs.functions.is_empty() {
        return String::new();
    }
    let texts: Vec<&str> = needs.functions.iter().map(|function| function.text()).collect();
    format!("\n{}\n", texts.join("\n\n"))
}

const DRIVER_PACKAGES: [&str; 3] = [
    "go.mongodb.org/mongo-driver/v2/bson",
    "go.mongodb.org/mongo-driver/v2/mongo",
    "go.mongodb.org/mongo-driver/v2/mongo/options",
];

fn main_lines(target: &CodeTarget, declarations: &[String], call: &str) -> Vec<String> {
    let pad = indentation(INDENT, 1);
    let mut lines: Vec<String> = [
        "func main() {",
        "\turi := os.Getenv(\"MONGODB_URI\")",
        "\tif uri == \"\" {",
        &format!("\t\turi = {}", quoted(DEFAULT_URI)),
        "\t}",
        "\tclient, err := mongo.Connect(options.Client().ApplyURI(uri))",
        "\tif err != nil {",
        "\t\tpanic(err)",
        "\t}",
        "\tctx := context.Background()",
        "\tdefer client.Disconnect(ctx)",
        &format!(
            "\tcollection := client.Database({}).Collection({})",
            quoted(&target.database),
            quoted(&target.collection)
        ),
        "",
    ]
    .map(str::to_owned)
    .to_vec();
    lines.extend(declarations.iter().map(|line| format!("{pad}{line}")));
    lines.extend(
        [
            "",
            &format!("\tcursor, err := {call}"),
            "\tif err != nil {",
            "\t\tpanic(err)",
            "\t}",
            "\tvar results []bson.M",
            "\tif err := cursor.All(ctx, &results); err != nil {",
            "\t\tpanic(err)",
            "\t}",
            "\tfor _, doc := range results {",
            "\t\tfmt.Println(doc)",
            "\t}",
            "}",
        ]
        .map(str::to_owned),
    );
    lines
}

/// Feature: codegen.go — the lines, or the whole program, for version 2 of the Go driver.
#[must_use]
pub fn go_code(query: &CodeQuery, target: &CodeTarget) -> String {
    let mut needs = GoNeeds::default();
    let (declarations, call) = lines_of(query, usize::from(target.program), &mut needs);
    if !target.program {
        return format!("{}\n\ncursor, err := {call}\n{}", declarations.join("\n"), functions_text(&needs));
    }
    let mut standard: BTreeSet<&str> = ["context", "fmt", "os"].into();
    standard.extend(needs.imports.iter().copied());
    let mut lines = vec!["package main".to_owned(), String::new(), "import (".to_owned()];
    lines.extend(standard.iter().map(|name| format!("\t{}", quoted(name))));
    lines.push(String::new());
    lines.extend(DRIVER_PACKAGES.iter().map(|name| format!("\t{}", quoted(name))));
    lines.extend([")".to_owned(), String::new()]);
    lines.extend(main_lines(target, &declarations, &call));
    lines.push(functions_text(&needs));
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::testing::{
        assert_fixture, date, document, empty_find, find_example, find_filter, int, lines, pipeline_example, program,
    };
    use super::*;
    use serde_json::json;

    const OBJECT_ID_FUNCTION: &str = "func objectID(hex string) bson.ObjectID {
\tid, err := bson.ObjectIDFromHex(hex)
\tif err != nil {
\t\tpanic(err)
\t}
\treturn id
}
";

    fn find_lines() -> String {
        format!(
            "filter := bson.D{{
\t{{Key: \"status\", Value: \"paid\"}},
\t{{Key: \"customer\", Value: objectID(\"65f1c0de9a1b2c3d4e5f6a7b\")}},
\t{{Key: \"createdAt\", Value: bson.D{{
\t\t{{Key: \"$gte\", Value: bson.NewDateTimeFromTime(time.Date(2024, time.January, 1, 0, 0, 0, 0, time.UTC))}},
\t}}}},
}}
projection := bson.D{{{{Key: \"total\", Value: 1}}, {{Key: \"status\", Value: 1}}}}
sort := bson.D{{{{Key: \"createdAt\", Value: -1}}}}
opts := options.Find().SetProjection(projection).SetSort(sort)

cursor, err := collection.Find(ctx, filter, opts)

{OBJECT_ID_FUNCTION}"
        )
    }

    fn full_program() -> String {
        format!(
            "package main

import (
\t\"context\"
\t\"fmt\"
\t\"os\"
\t\"time\"

\t\"go.mongodb.org/mongo-driver/v2/bson\"
\t\"go.mongodb.org/mongo-driver/v2/mongo\"
\t\"go.mongodb.org/mongo-driver/v2/mongo/options\"
)

func main() {{
\turi := os.Getenv(\"MONGODB_URI\")
\tif uri == \"\" {{
\t\turi = \"mongodb://localhost:27017\"
\t}}
\tclient, err := mongo.Connect(options.Client().ApplyURI(uri))
\tif err != nil {{
\t\tpanic(err)
\t}}
\tctx := context.Background()
\tdefer client.Disconnect(ctx)
\tcollection := client.Database(\"shop\").Collection(\"orders\")

\tfilter := bson.D{{
\t\t{{Key: \"status\", Value: \"paid\"}},
\t\t{{Key: \"customer\", Value: objectID(\"65f1c0de9a1b2c3d4e5f6a7b\")}},
\t\t{{Key: \"createdAt\", Value: bson.D{{
\t\t\t{{Key: \"$gte\", Value: bson.NewDateTimeFromTime(time.Date(2024, time.January, 1, 0, 0, 0, 0, time.UTC))}},
\t\t}}}},
\t}}
\tprojection := bson.D{{{{Key: \"total\", Value: 1}}, {{Key: \"status\", Value: 1}}}}
\tsort := bson.D{{{{Key: \"createdAt\", Value: -1}}}}
\topts := options.Find().SetProjection(projection).SetSort(sort)

\tcursor, err := collection.Find(ctx, filter, opts)
\tif err != nil {{
\t\tpanic(err)
\t}}
\tvar results []bson.M
\tif err := cursor.All(ctx, &results); err != nil {{
\t\tpanic(err)
\t}}
\tfor _, doc := range results {{
\t\tfmt.Println(doc)
\t}}
}}

{OBJECT_ID_FUNCTION}"
        )
    }

    const PIPELINE_LINES: &str = "pipeline := mongo.Pipeline{
\tbson.D{{Key: \"$match\", Value: bson.D{{Key: \"status\", Value: \"paid\"}}}},
\tbson.D{
\t\t{Key: \"$group\", Value: bson.D{
\t\t\t{Key: \"_id\", Value: \"$customer\"},
\t\t\t{Key: \"total\", Value: bson.D{{Key: \"$sum\", Value: \"$total\"}}},
\t\t\t{Key: \"orders\", Value: bson.D{{Key: \"$sum\", Value: 1}}},
\t\t}},
\t},
\tbson.D{{Key: \"$sort\", Value: bson.D{{Key: \"total\", Value: -1}}}},
\tbson.D{{Key: \"$limit\", Value: 10}},
}

cursor, err := collection.Aggregate(ctx, pipeline)
";

    /// The packages a full program imports, without the tabs.
    fn imports(code: &str) -> Vec<String> {
        let start = code.find("import (\n").unwrap() + "import (\n".len();
        let end = code.find("\n)").unwrap();
        code[start..end].split('\n').map(|line| line.trim().to_owned()).collect()
    }

    fn find(filter: Json) -> CodeQuery {
        CodeQuery::Find { filter: document(filter), projection: None, sort: None, collation: None, hint: None }
    }

    mod codegen_go {
        use super::*;

        #[test]
        fn writes_the_find_example_indented_with_tabs() {
            assert_eq!(go_code(&find_example(), &lines()), find_lines());
        }

        #[test]
        fn writes_the_find_example_as_a_full_program() {
            assert_eq!(go_code(&find_example(), &program()), full_program());
        }

        #[test]
        fn writes_the_pipeline_example() {
            assert_eq!(go_code(&pipeline_example(), &lines()), PIPELINE_LINES);
        }

        #[test]
        fn writes_nothing_typed_as_bson_d() {
            assert_eq!(
                go_code(&empty_find(), &lines()),
                "filter := bson.D{}\n\ncursor, err := collection.Find(ctx, filter)\n"
            );
        }

        #[test]
        fn declares_opts_with_only_a_sort_and_no_opts_with_neither() {
            let sorted = CodeQuery::Find {
                filter: find_filter(),
                projection: None,
                sort: Some(document(json!({ "at": int(1) }))),
                collation: None,
                hint: None,
            };
            assert!(go_code(&sorted, &lines()).contains("opts := options.Find().SetSort(sort)\n"));
            assert!(!go_code(&find(json!({ "a": "b" })), &lines()).contains("opts"));
        }

        #[test]
        fn imports_context_fmt_math_os_and_time_in_that_order_then_the_driver() {
            let filter = json!({ "at": date("2024-01-01T00:00:00.000Z"), "n": { "$numberDouble": "NaN" } });
            assert_eq!(
                imports(&go_code(&find(filter), &program())),
                [
                    "\"context\"",
                    "\"fmt\"",
                    "\"math\"",
                    "\"os\"",
                    "\"time\"",
                    "",
                    "\"go.mongodb.org/mongo-driver/v2/bson\"",
                    "\"go.mongodb.org/mongo-driver/v2/mongo\"",
                    "\"go.mongodb.org/mongo-driver/v2/mongo/options\"",
                ]
            );
        }

        #[test]
        fn does_not_import_time_without_a_date() {
            assert!(!imports(&go_code(&find(json!({ "a": 1 })), &program())).contains(&"\"time\"".to_owned()));
        }

        #[test]
        fn puts_a_comma_after_the_last_item_of_every_broken_value() {
            for query in [find_example(), pipeline_example()] {
                let code = go_code(&query, &lines());
                let values: Vec<&str> = code[..code.find("\n\ncursor").unwrap()].split('\n').collect();
                let closing: Vec<&str> = values
                    .iter()
                    .enumerate()
                    .filter(|(_, line)| line.trim().starts_with('}'))
                    .map(|(index, _)| if index == 0 { "" } else { values[index - 1] })
                    .collect();
                assert!(!closing.is_empty());
                for last_item in closing {
                    assert!(last_item.ends_with(','), "{last_item}");
                }
            }
        }

        #[test]
        fn gives_what_the_typescript_gave_for_each_query_of_the_fixture() {
            assert_fixture("go", go_code);
        }
    }
}
