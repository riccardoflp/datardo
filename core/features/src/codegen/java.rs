//! Ported from `src/features/codegen/java.ts`
//! Feature: codegen.java
//!
//! The query or the pipeline as code for the synchronous Java driver: `org.bson.Document` built with `.append`, the
//! declarations and the iterable from a `MongoCollection<Document>` named `collection`; a full program is the class
//! `Main` that connects, runs it and prints each document as JSON.

use super::layout::{CODE_WIDTH, LayoutStyle, fits_on_one_line, indentation, laid_out, quoted};
use super::mongosh::iso_text;
use super::nodejs::{DEFAULT_URI, Needs};
use super::source::{
    CaseFirst, CodeQuery, CodeTarget, CodeValue, CollationFields, STRENGTHS, code_value, collation_fields, hex_number,
    hint_of,
};
use datardo_shared::js::{is_integer, utf16_length};
use datardo_shared::js::{is_whole_number_text, js_number_text};
use datardo_shared::json::Json;

const INDENT: &str = "    ";
const LARGEST_INT: f64 = 2_147_483_647.0;
const MOST_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// A number of C# or Java: a whole number beyond an `int` is written with `L`.
#[must_use]
pub fn long_suffixed(value: f64, written: &str) -> String {
    let size = value.abs();
    if is_integer(value) && size > LARGEST_INT && size <= MOST_SAFE_INTEGER {
        format!("{written}L")
    } else {
        written.to_owned()
    }
}

fn number_text(value: f64) -> String {
    if value.is_nan() {
        return "Double.NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Double.POSITIVE_INFINITY" } else { "Double.NEGATIVE_INFINITY" }.to_owned();
    }
    long_suffixed(value, &js_number_text(value))
}

fn using(needs: &mut Needs, name: &'static str, written: String) -> String {
    needs.insert(name);
    written
}

fn scalar_text(value: &CodeValue<'_>, needs: &mut Needs) -> String {
    match value {
        CodeValue::Null => "null".to_owned(),
        CodeValue::Undefined => using(needs, "org.bson.BsonUndefined", "new BsonUndefined()".to_owned()),
        CodeValue::Boolean(flag) => flag.to_string(),
        CodeValue::String(text) | CodeValue::Symbol(text) => quoted(text),
        CodeValue::Number(number) => number_text(*number),
        CodeValue::Long(digits) if is_whole_number_text(digits, true) => format!("{digits}L"),
        CodeValue::Long(digits) => format!("Long.parseLong({})", quoted(digits)),
        CodeValue::Decimal(digits) => {
            using(needs, "org.bson.types.Decimal128", format!("Decimal128.parse({})", quoted(digits)))
        }
        CodeValue::ObjectId(hex) => using(needs, "org.bson.types.ObjectId", format!("new ObjectId({})", quoted(hex))),
        CodeValue::Date(time) => {
            needs.insert("java.time.Instant");
            using(needs, "java.util.Date", format!("Date.from(Instant.parse({}))", quoted(&iso_text(*time))))
        }
        CodeValue::Regex { pattern, options } => using(
            needs,
            "org.bson.BsonRegularExpression",
            format!("new BsonRegularExpression({}, {})", quoted(pattern), quoted(options)),
        ),
        CodeValue::Uuid(text) => {
            needs.insert("java.util.UUID");
            using(needs, "org.bson.BsonBinary", format!("new BsonBinary(UUID.fromString({}))", quoted(text)))
        }
        CodeValue::Binary { base64, subtype } => {
            needs.insert("java.util.Base64");
            using(
                needs,
                "org.bson.types.Binary",
                format!("new Binary((byte) {}, Base64.getDecoder().decode({}))", hex_number(*subtype), quoted(base64)),
            )
        }
        CodeValue::Timestamp { t, i } => using(
            needs,
            "org.bson.BsonTimestamp",
            format!("new BsonTimestamp({}, {})", js_number_text(*t), js_number_text(*i)),
        ),
        CodeValue::MinKey => using(needs, "org.bson.types.MinKey", "new MinKey()".to_owned()),
        CodeValue::MaxKey => using(needs, "org.bson.types.MaxKey", "new MaxKey()".to_owned()),
        CodeValue::Code(code) => using(needs, "org.bson.types.Code", format!("new Code({})", quoted(code))),
        CodeValue::Array(_) | CodeValue::Document(_) => String::new(),
    }
}

/// A document: `new Document("key", value)` and one `.append` per other field, broken before each `.append`.
fn document_text(entries: &[(&String, &Json)], level: usize, needs: &mut Needs) -> String {
    let parts: Vec<String> = entries
        .iter()
        .map(|(key, item)| format!("({}, {})", quoted(key), java_value(item, level + 1, needs)))
        .collect();
    let Some((first, others)) = parts.split_first() else {
        return "new Document()".to_owned();
    };
    let single =
        format!("new Document{first}{}", others.iter().map(|part| format!(".append{part}")).collect::<String>());
    if fits_on_one_line(&single, INDENT, level) {
        return single;
    }
    let pad = indentation(INDENT, level + 1);
    format!("new Document{first}{}", others.iter().map(|part| format!("\n{pad}.append{part}")).collect::<String>())
}

/// A value as Java code, at a level of indentation; the classes it imports are added to `needs`.
#[must_use]
pub fn java_value(json: &Json, level: usize, needs: &mut Needs) -> String {
    match code_value(json) {
        CodeValue::Array(items) => {
            needs.insert("java.util.Arrays");
            let items: Vec<String> = items.iter().map(|item| java_value(item, level + 1, needs)).collect();
            let style = LayoutStyle {
                indent: INDENT.to_owned(),
                open: "Arrays.asList(".to_owned(),
                close: ")".to_owned(),
                spaced: false,
                trailing_comma: false,
            };
            laid_out(&items, level, &style)
        }
        CodeValue::Document(entries) => document_text(&entries, level, needs),
        scalar => scalar_text(&scalar, needs),
    }
}

/// The list of stages: on one line when the whole list, with its indentation, is at most 50 columns long.
const PIPELINE_WIDTH: usize = CODE_WIDTH - 30;

fn pipeline_text(pipeline: &[Json], level: usize, needs: &mut Needs) -> String {
    needs.insert("java.util.List");
    needs.insert("java.util.Arrays");
    let stages: Vec<String> = pipeline.iter().map(|stage| java_value(stage, level + 1, needs)).collect();
    let single = format!("Arrays.asList({})", stages.join(", "));
    if !single.contains('\n') && utf16_length(&indentation(INDENT, level)) + utf16_length(&single) <= PIPELINE_WIDTH {
        return single;
    }
    let pad = indentation(INDENT, level + 1);
    format!(
        "Arrays.asList(\n{}\n{})",
        stages.iter().map(|stage| format!("{pad}{stage}")).collect::<Vec<_>>().join(",\n"),
        indentation(INDENT, level)
    )
}

/// `Collation.builder()…build()` of the Java driver, with the imports of the types of its options.
fn java_collation(collation: &CollationFields, needs: &mut Needs) -> String {
    needs.insert("com.mongodb.client.model.Collation");
    let mut calls = vec![format!(".locale({})", quoted(&collation.locale))];
    if let Some(case_level) = collation.case_level {
        calls.push(format!(".caseLevel({case_level})"));
    }
    if let Some(case_first) = collation.case_first {
        needs.insert("com.mongodb.client.model.CollationCaseFirst");
        let name = match case_first {
            CaseFirst::Upper => "UPPER",
            CaseFirst::Lower => "LOWER",
            CaseFirst::Off => "OFF",
        };
        calls.push(format!(".collationCaseFirst(CollationCaseFirst.{name})"));
    }
    if let Some(strength) = collation.strength {
        needs.insert("com.mongodb.client.model.CollationStrength");
        let name = STRENGTHS[usize::from(strength - 1)].to_uppercase();
        calls.push(format!(".collationStrength(CollationStrength.{name})"));
    }
    if let Some(numeric_ordering) = collation.numeric_ordering {
        calls.push(format!(".numericOrdering({numeric_ordering})"));
    }
    if let Some(shifted) = collation.alternate_shifted {
        needs.insert("com.mongodb.client.model.CollationAlternate");
        let name = if shifted { "SHIFTED" } else { "NON_IGNORABLE" };
        calls.push(format!(".collationAlternate(CollationAlternate.{name})"));
    }
    if let Some(punct) = collation.max_variable_punct {
        needs.insert("com.mongodb.client.model.CollationMaxVariable");
        let name = if punct { "PUNCT" } else { "SPACE" };
        calls.push(format!(".collationMaxVariable(CollationMaxVariable.{name})"));
    }
    if let Some(normalization) = collation.normalization {
        calls.push(format!(".normalization({normalization})"));
    }
    if let Some(backwards) = collation.backwards {
        calls.push(format!(".backwards({backwards})"));
    }
    format!("Collation.builder(){}.build()", calls.concat())
}

fn lines_of(query: &CodeQuery, level: usize, needs: &mut Needs) -> (Vec<String>, String) {
    match query {
        CodeQuery::Aggregate { pipeline } => (
            vec![format!("List<Document> pipeline = {};", pipeline_text(pipeline, level, needs))],
            "collection.aggregate(pipeline)".to_owned(),
        ),
        CodeQuery::Find { filter, projection, sort, collation, hint } => {
            let mut declarations =
                vec![format!("Document filter = {};", java_value(&Json::Object(filter.clone()), level, needs))];
            let mut call = "collection.find(filter)".to_owned();
            if let Some(projection) = projection {
                declarations.push(format!(
                    "Document projection = {};",
                    java_value(&Json::Object(projection.clone()), level, needs)
                ));
                call.push_str(".projection(projection)");
            }
            if let Some(sort) = sort {
                declarations
                    .push(format!("Document sort = {};", java_value(&Json::Object(sort.clone()), level, needs)));
                call.push_str(".sort(sort)");
            }
            if let Some(collation) = collation_fields(collation.as_ref()) {
                declarations.push(format!("Collation collation = {};", java_collation(&collation, needs)));
                call.push_str(".collation(collation)");
            }
            match hint_of(hint.as_ref()) {
                Some(Json::String(name)) => call.push_str(&format!(".hintString({})", quoted(name))),
                Some(keys) => {
                    declarations.push(format!("Document hint = {};", java_value(keys, level, needs)));
                    call.push_str(".hint(hint)");
                }
                None => {}
            }
            (declarations, call)
        }
    }
}

const CLIENT_IMPORTS: [&str; 4] = [
    "com.mongodb.client.MongoClient",
    "com.mongodb.client.MongoClients",
    "com.mongodb.client.MongoCollection",
    "org.bson.Document",
];

/// Feature: codegen.java — the lines, or the whole program, for the Java driver.
#[must_use]
pub fn java_code(query: &CodeQuery, target: &CodeTarget) -> String {
    let mut needs = Needs::new();
    let level = if target.program { 3 } else { 0 };
    let (declarations, call) = lines_of(query, level, &mut needs);
    if !target.program {
        let type_ = match query {
            CodeQuery::Aggregate { .. } => "AggregateIterable<Document>",
            CodeQuery::Find { .. } => "FindIterable<Document>",
        };
        return format!("{}\n\n{type_} results = {call};\n", declarations.join("\n"));
    }
    needs.extend(CLIENT_IMPORTS);
    let pad = indentation(INDENT, level);
    let database = quoted(&target.database);
    let collection = quoted(&target.collection);
    let mut lines: Vec<String> = needs.iter().map(|name| format!("import {name};")).collect();
    lines.extend([
        String::new(),
        "public class Main {".to_owned(),
        "    public static void main(String[] args) {".to_owned(),
        format!("        String uri = System.getenv().getOrDefault(\"MONGODB_URI\", {});", quoted(DEFAULT_URI)),
        "        try (MongoClient client = MongoClients.create(uri)) {".to_owned(),
        format!(
            "            MongoCollection<Document> collection = client.getDatabase({database}).getCollection({collection});"
        ),
        String::new(),
    ]);
    lines.extend(declarations.iter().map(|line| format!("{pad}{line}")));
    lines.extend(
        [
            "",
            &format!("            for (Document doc : {call}) {{"),
            "                System.out.println(doc.toJson());",
            "            }",
            "        }",
            "    }",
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
        assert_fixture, document, empty_find, find_example, find_filter, int, lines, pipeline_example, program,
    };
    use super::*;
    use serde_json::json;

    const FIND_DECLARATIONS: [&str; 5] = [
        "Document filter = new Document(\"status\", \"paid\")",
        "    .append(\"customer\", new ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\"))",
        "    .append(\"createdAt\", new Document(\"$gte\", Date.from(Instant.parse(\"2024-01-01T00:00:00.000Z\"))));",
        "Document projection = new Document(\"total\", 1).append(\"status\", 1);",
        "Document sort = new Document(\"createdAt\", -1);",
    ];

    const FULL_PROGRAM: &str = "import com.mongodb.client.MongoClient;
import com.mongodb.client.MongoClients;
import com.mongodb.client.MongoCollection;
import java.time.Instant;
import java.util.Date;
import org.bson.Document;
import org.bson.types.ObjectId;

public class Main {
    public static void main(String[] args) {
        String uri = System.getenv().getOrDefault(\"MONGODB_URI\", \"mongodb://localhost:27017\");
        try (MongoClient client = MongoClients.create(uri)) {
            MongoCollection<Document> collection = client.getDatabase(\"shop\").getCollection(\"orders\");

            Document filter = new Document(\"status\", \"paid\")
                .append(\"customer\", new ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\"))
                .append(\"createdAt\", new Document(\"$gte\", Date.from(Instant.parse(\"2024-01-01T00:00:00.000Z\"))));
            Document projection = new Document(\"total\", 1).append(\"status\", 1);
            Document sort = new Document(\"createdAt\", -1);

            for (Document doc : collection.find(filter).projection(projection).sort(sort)) {
                System.out.println(doc.toJson());
            }
        }
    }
}
";

    const PIPELINE_LINES: &str = "List<Document> pipeline = Arrays.asList(
    new Document(\"$match\", new Document(\"status\", \"paid\")),
    new Document(\"$group\", new Document(\"_id\", \"$customer\")
            .append(\"total\", new Document(\"$sum\", \"$total\"))
            .append(\"orders\", new Document(\"$sum\", 1))),
    new Document(\"$sort\", new Document(\"total\", -1)),
    new Document(\"$limit\", 10)
);

AggregateIterable<Document> results = collection.aggregate(pipeline);
";

    fn date1() -> Json {
        json!({ "$date": { "$numberLong": "0" } })
    }

    mod codegen_java {
        use super::*;

        #[test]
        fn writes_the_find_example() {
            assert_eq!(
                java_code(&find_example(), &lines()),
                format!(
                    "{}\n\nFindIterable<Document> results = collection.find(filter).projection(projection).sort(sort);\n",
                    FIND_DECLARATIONS.join("\n")
                )
            );
        }

        #[test]
        fn writes_the_find_example_as_a_full_program() {
            assert_eq!(java_code(&find_example(), &program()), FULL_PROGRAM);
        }

        #[test]
        fn writes_the_pipeline_example() {
            assert_eq!(java_code(&pipeline_example(), &lines()), PIPELINE_LINES);
        }

        #[test]
        fn writes_nothing_typed_as_new_document() {
            assert_eq!(
                java_code(&empty_find(), &lines()),
                "Document filter = new Document();\n\nFindIterable<Document> results = collection.find(filter);\n"
            );
        }

        #[test]
        fn ends_a_find_with_a_sort_and_no_projection_with_collection_find_filter_sort_sort() {
            let query = CodeQuery::Find {
                filter: find_filter(),
                projection: None,
                sort: Some(document(json!({ "at": int(1) }))),
                collation: None,
                hint: None,
            };
            assert!(java_code(&query, &lines()).ends_with("collection.find(filter).sort(sort);\n"));
        }

        #[test]
        fn imports_arrays_and_list_for_a_pipeline_and_loops_over_collection_aggregate_pipeline() {
            let code = java_code(&pipeline_example(), &program());
            assert!(code.contains("import java.util.Arrays;\nimport java.util.List;\n"));
            assert!(code.contains("for (Document doc : collection.aggregate(pipeline)) {"));
        }

        #[test]
        fn writes_3000000000_as_3000000000l_and_number_long_5_as_5l() {
            let filter = document(json!({ "a": { "$numberDouble": "3000000000" }, "b": { "$numberLong": "5" } }));
            assert!(
                java_code(
                    &CodeQuery::Find { filter, projection: None, sort: None, collation: None, hint: None },
                    &lines()
                )
                .contains("Document filter = new Document(\"a\", 3000000000L).append(\"b\", 5L);")
            );
        }

        #[test]
        fn writes_each_import_once_in_order_as_text() {
            let filter = json!({ "a": [date1(), date1()], "b": { "$oid": "65f1c0de9a1b2c3d4e5f6a7b" }, "c": [int(1)] });
            let code = java_code(&CodeQuery::Aggregate { pipeline: vec![json!({ "$match": filter })] }, &program());
            let imports: Vec<&str> = code.split('\n').filter(|line| line.starts_with("import ")).collect();
            let mut unique = imports.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(imports, unique);
        }

        #[test]
        fn gives_what_the_typescript_gave_for_each_query_of_the_fixture() {
            assert_fixture("java", java_code);
        }
    }
}
