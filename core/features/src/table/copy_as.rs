//! Ported from `src/features/table/copy-as.ts`
//! Feature: table.copy-as
//!
//! Copies the document of a row, or the selected documents, to the clipboard in one of several formats, to paste them
//! into a query, a playground, the insert dialog, a file or another tool. It writes nothing.

use super::copy_text::{CopyFormat, ONE_DOCUMENT_FORMATS, SEVERAL_DOCUMENTS_FORMATS, copy_text};
use super::text;
use super::types::{ColumnNode, Document, start_args, table_plan, text_of};
use crate::query::mongosh::ejson::subdocument;
use datardo_shared::feature::{After, Answers, Context, Decided, OperationFeature, Outcome, ask, run};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use serde::Serialize;

/// A format offered, with its label and description, as the menus show it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct OfferedFormat {
    /// The format.
    pub format: CopyFormat,
    /// Its label.
    pub label: &'static str,
    /// Its description.
    pub description: &'static str,
}

/// The label and the description of a format for one document; CSV, offered for several only, has those of several.
fn one_format(format: CopyFormat) -> (&'static str, &'static str) {
    use text::formats::one;
    match format {
        CopyFormat::Mongosh => (one::mongosh::LABEL, one::mongosh::DESCRIPTION),
        CopyFormat::ExtendedJson => (one::extended_json::LABEL, one::extended_json::DESCRIPTION),
        CopyFormat::Json => (one::json::LABEL, one::json::DESCRIPTION),
        CopyFormat::Yaml => (one::yaml::LABEL, one::yaml::DESCRIPTION),
        CopyFormat::InsertCommand => (one::insert_command::LABEL, one::insert_command::DESCRIPTION),
        CopyFormat::JsonLines | CopyFormat::Csv => several_format(format),
    }
}

/// The label and the description of a format for several documents.
fn several_format(format: CopyFormat) -> (&'static str, &'static str) {
    use text::formats::several;
    match format {
        CopyFormat::Mongosh => (several::mongosh::LABEL, several::mongosh::DESCRIPTION),
        CopyFormat::ExtendedJson => (several::extended_json::LABEL, several::extended_json::DESCRIPTION),
        CopyFormat::JsonLines => (several::json_lines::LABEL, several::json_lines::DESCRIPTION),
        CopyFormat::Json => (several::json::LABEL, several::json::DESCRIPTION),
        CopyFormat::Yaml => (several::yaml::LABEL, several::yaml::DESCRIPTION),
        CopyFormat::InsertCommand => (several::insert_command::LABEL, several::insert_command::DESCRIPTION),
        CopyFormat::Csv => (several::csv::LABEL, several::csv::DESCRIPTION),
    }
}

/// The formats offered for a number of documents, with their labels and descriptions, in the order of the menu.
#[must_use]
pub fn formats_for(count: usize) -> Vec<OfferedFormat> {
    let several = count > 1;
    let formats: &[CopyFormat] = if several { &SEVERAL_DOCUMENTS_FORMATS } else { &ONE_DOCUMENT_FORMATS };
    formats
        .iter()
        .map(|format| {
            let (label, description) = if several { several_format(*format) } else { one_format(*format) };
            OfferedFormat { format: *format, label, description }
        })
        .collect()
}

fn format_question(count: usize) -> Question {
    Question {
        title: text::formats::TITLE.to_owned(),
        text: None,
        button: text::formats::COPY.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "format".to_owned(),
            label: text::formats::TITLE.to_owned(),
            choices: formats_for(count)
                .into_iter()
                .map(|each| Choice {
                    value: each.format.name().to_owned(),
                    label: each.label.to_owned(),
                    description: Some(each.description.to_owned()),
                    color: None,
                    element: None,
                })
                .collect(),
            default: None,
        })],
        element: None,
        about: None,
        key: None,
    }
}

/// Feature: table.copy-as
///
/// No step: the text of `table.copy-text` goes to the clipboard. `args.documents` are the documents in the order of the
/// table, `args.format` the format chosen (asked when absent, from Go to), `args.collection` the collection's name and
/// `args.columns` the columns drawn, for CSV.
///
/// # Errors
/// When `args.columns` is a list that is not of columns.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let documents: Vec<Document> = match args.get("documents") {
        Some(Json::Array(items)) => items.iter().filter_map(|each| subdocument(Some(each)).cloned()).collect(),
        _ => Vec::new(),
    };
    let chosen = match answers.get("format") {
        None | Some(Json::Null) => args.get("format"),
        given => given,
    };
    let Some(format) = chosen.and_then(Json::as_str).and_then(CopyFormat::from_name) else {
        return Ok(ask(format_question(documents.len())));
    };
    let columns: Vec<ColumnNode> = match args.get("columns") {
        Some(Json::Array(items)) => serde_json::from_value(Json::Array(items.clone()))?,
        _ => Vec::new(),
    };
    let copied = copy_text(&documents, format, text_of(&args, "collection"), &columns);
    Ok(run(table_plan(text::plans::COPY_AS, vec![], vec![After::Copy { text: copied }])))
}

/// Feature: table.copy-as.
pub const COPY_AS: OperationFeature = OperationFeature { id: "table.copy-as", plan };

#[cfg(test)]
mod tests {
    mod table_copy_as {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::query::testing::context_of;
        use datardo_shared::feature::first_answers;
        use serde_json::json;

        fn order() -> Json {
            json!({
                "_id": { "$oid": "65f1c0de65f1c0de65f1c0de" },
                "status": "paid",
                "total": { "$numberDouble": "42.5" },
                "createdAt": { "$date": { "$numberLong": "1710498600000" } },
                "tags": ["a", "b"],
            })
        }

        fn two() -> Json {
            json!([
                { "_id": { "$numberInt": "1" }, "status": "new" },
                { "_id": { "$numberInt": "2" }, "status": "paid", "tags": ["x"] },
            ])
        }

        const MONGOSH: &str = "{\n  _id: ObjectId(\"65f1c0de65f1c0de65f1c0de\"),\n  status: \"paid\",\n  total: 42.5,\n  createdAt: ISODate(\"2024-03-15T10:30:00.000Z\"),\n  tags: [\n    \"a\",\n    \"b\"\n  ]\n}";

        #[test]
        fn asks_the_format_from_go_to_with_the_five_formats_for_one_document_and_the_seven_for_several() {
            let one = plan(&context_of("table.copy-as"), &first_answers(json!({ "documents": [order()] }))).unwrap();
            assert_match(&one, &json!({ "kind": "ask", "question": { "title": "Copy as" } }));
            let Outcome::Ask { question } = &one else { panic!("expected a question") };
            let Field::PickOne(field) = &question.fields[0] else { panic!("expected a choice") };
            assert_eq!(field.choices.len(), 5);
            let several = plan(&context_of("table.copy-as"), &first_answers(json!({ "documents": two() }))).unwrap();
            let Outcome::Ask { question } = several else { panic!("expected a question") };
            let Field::PickOne(field) = &question.fields[0] else { panic!("expected a choice") };
            assert_eq!(field.choices.len(), 7);
        }

        #[test]
        fn copies_the_text_of_table_copy_text_and_writes_nothing() {
            let args = json!({ "documents": [order()], "format": "mongosh", "collection": "orders" });
            let outcome = plan(&context_of("table.copy-as"), &first_answers(args)).unwrap();
            assert_match(
                &outcome,
                &json!({ "kind": "run", "plan": { "steps": [], "after": [{ "kind": "copy", "text": MONGOSH }] } }),
            );
        }
    }
}
