//! Ported from `src/features/saved-query/parse-file.ts`
//! Feature: saved-query.parse-file. Reads one file of the queries folder, or says what is wrong with it, as
//! Mongoster's `parseProjectQuery` does: each message completes *Datardo skipped the saved query <file>:*. The texts
//! are not parsed as mongosh here: a filter that is not valid mongosh is listed, and refused when it runs. Fields the
//! format does not name are ignored. The file comes from outside (T5): its size is limited before it is read
//! (`saved-query.read-folder`), and only the fields of the format are looked at.

use super::text;
use super::types::{FindText, PipelineText, QueryFile, QueryText, Stage, is_empty_find};
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, JsonObject};

/// A saved query read from its file, or the message that says why it is not one.
pub type ParsedQueryFile = Result<QueryFile, String>;

/// Why a file is not a saved query: its message.
type FileProblem = String;

fn lines(fields: &JsonObject, field: &str, where_: &str) -> Result<String, FileProblem> {
    match fields.get(field) {
        None | Some(Json::Null) => Ok(String::new()),
        Some(Json::String(value)) => Ok(value.clone()),
        Some(Json::Array(items)) if items.iter().all(Json::is_string) => {
            Ok(items.iter().filter_map(Json::as_str).collect::<Vec<_>>().join("\n"))
        }
        Some(_) => Err(text::file::not_lines(field, where_)),
    }
}

fn required(fields: &JsonObject, field: &str) -> Result<String, FileProblem> {
    match fields.get(field).and_then(Json::as_str).map(js_trim) {
        Some(value) if !value.is_empty() => Ok(value.to_owned()),
        _ => Err(text::file::missing(field)),
    }
}

/// `/^\$\w+$/u`: `$` and one or more of `A`–`Z`, `a`–`z`, `0`–`9` and `_`.
fn is_stage_name(name: &str) -> bool {
    name.strip_prefix('$').is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|character| character.is_ascii_alphanumeric() || character == '_')
    })
}

#[allow(clippy::cast_precision_loss)]
fn stage_of(value: &Json, index: usize) -> Result<Stage, FileProblem> {
    let number = (index + 1) as f64;
    let where_ = text::file::of_stage(number);
    let Json::Object(value) = value else {
        return Err(text::file::stage_not_object(number));
    };
    let name = value.get("stage").and_then(Json::as_str).map_or("", js_trim);
    if !is_stage_name(name) {
        return Err(text::file::stage_name(&where_));
    }
    let enabled = match value.get("enabled") {
        None => true,
        Some(Json::Bool(enabled)) => *enabled,
        Some(_) => return Err(text::file::enabled(&where_)),
    };
    Ok(Stage { name: name.to_owned(), body: lines(value, "body", &where_)?, enabled })
}

fn query_of(fields: &JsonObject) -> Result<QueryText, FileProblem> {
    let find = FindText {
        filter: lines(fields, "filter", "")?,
        sort: lines(fields, "sort", "")?,
        projection: lines(fields, "projection", "")?,
        // Empty once trimmed, they count as missing, as in a file written before they existed.
        collation: js_trim(&lines(fields, "collation", "")?).to_owned(),
        hint: js_trim(&lines(fields, "hint", "")?).to_owned(),
    };
    let Some(pipeline) = fields.get("pipeline") else {
        return Ok(QueryText::Find(find));
    };
    if !is_empty_find(&find) {
        return Err(text::file::BOTH.to_owned());
    }
    let Json::Array(stages) = pipeline else {
        return Err(text::file::PIPELINE_NOT_ARRAY.to_owned());
    };
    let stages = stages.iter().enumerate().map(|(index, stage)| stage_of(stage, index)).collect::<Result<_, _>>()?;
    Ok(QueryText::Pipeline(PipelineText { stages }))
}

fn connection_of(fields: &JsonObject) -> Result<Option<String>, FileProblem> {
    match fields.get("connection") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(connection)) => {
            let connection = js_trim(connection);
            Ok((!connection.is_empty()).then(|| connection.to_owned()))
        }
        Some(_) => Err(text::file::CONNECTION.to_owned()),
    }
}

fn query_file_of(fields: &JsonObject) -> Result<QueryFile, FileProblem> {
    let name = required(fields, "name")?;
    let database = required(fields, "database")?;
    let collection = required(fields, "collection")?;
    let description = js_trim(&lines(fields, "description", "")?).to_owned();
    let connection = connection_of(fields)?;
    Ok(QueryFile {
        name,
        description: (!description.is_empty()).then_some(description),
        connection,
        database,
        collection,
        query: query_of(fields)?,
    })
}

fn json_of(file: &str) -> Result<Json, FileProblem> {
    // The reason is serde_json's: the words of JavaScript's `SyntaxError` are the engine's own.
    serde_json::from_str(file.strip_prefix('\u{FEFF}').unwrap_or(file))
        .map_err(|error| text::file::not_json(&error.to_string()))
}

/// Feature: saved-query.parse-file — the saved query of a file's text, or what is wrong with it.
pub fn parsed_query_file(file: &str) -> ParsedQueryFile {
    match json_of(file)? {
        Json::Object(fields) => query_file_of(&fields),
        _ => Err(text::file::NOT_OBJECT.to_owned()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_parse_file {
        use super::super::*;
        use crate::saved_query::testing::{find, pipeline};

        const TOTALS_BY_CUSTOMER: &str =
            include_str!("../../../../test/fixtures/saved-query/mongoster-0.8.0/shop/orders/totals-by-customer.json");

        fn message_of(text: &str) -> String {
            match parsed_query_file(text) {
                Ok(_) => "read".to_owned(),
                Err(message) => message,
            }
        }

        const BASE: &str = r#""name":"n","database":"d","collection":"c""#;

        fn with_base(more: &str) -> String {
            format!("{{{BASE},{more}}}")
        }

        fn file(name: &str, database: &str, collection: &str, query: QueryText) -> QueryFile {
            QueryFile {
                name: name.to_owned(),
                description: None,
                connection: None,
                database: database.to_owned(),
                collection: collection.to_owned(),
                query,
            }
        }

        #[test]
        fn gives_each_row_of_the_table_exactly_its_message() {
            let invalid = message_of(r#"{ name: "x" }"#);
            let reason = invalid.strip_prefix("not valid JSON: ").unwrap();
            assert!(reason.chars().next().is_some_and(|character| !character.is_whitespace()));
            assert_eq!(message_of("[]"), "it must be a JSON object.");
            assert_eq!(message_of(r#""text""#), "it must be a JSON object.");
            assert_eq!(
                message_of(r#"{"database":"d","collection":"c"}"#),
                r#""name" is missing: it must be a non-empty string."#
            );
            assert_eq!(
                message_of(r#"{"name":"  ","database":"d","collection":"c"}"#),
                r#""name" is missing: it must be a non-empty string."#
            );
            assert_eq!(
                message_of(r#"{"name":3,"database":"d","collection":"c"}"#),
                r#""name" is missing: it must be a non-empty string."#
            );
            assert_eq!(
                message_of(r#"{"name":"n","collection":"c"}"#),
                r#""database" is missing: it must be a non-empty string."#
            );
            assert_eq!(message_of(&with_base(r#""filter":1"#)), r#""filter" must be a string or an array of lines."#);
            assert_eq!(message_of(&with_base(r#""sort":1"#)), r#""sort" must be a string or an array of lines."#);
            assert_eq!(
                message_of(&with_base(r#""projection":[1]"#)),
                r#""projection" must be a string or an array of lines."#
            );
            assert_eq!(
                message_of(&with_base(r#""description":1"#)),
                r#""description" must be a string or an array of lines."#
            );
            assert_eq!(message_of(&with_base(r#""connection":3"#)), r#""connection" must be a string."#);
            assert_eq!(
                message_of(&with_base(r#""filter":"{}","pipeline":[]"#)),
                r#"it has both a "pipeline" and "filter", "sort", "projection", "collation" or "hint": keep one or the other."#
            );
            assert_eq!(message_of(&with_base(r#""pipeline":{}"#)), r#""pipeline" must be an array of stages."#);
            assert_eq!(
                message_of(&with_base(r#""pipeline":["$match"]"#)),
                r#"stage 1 of "pipeline" must be an object with "stage" and "body"."#
            );
            assert_eq!(
                message_of(&with_base(r#""pipeline":[{"stage":"match","body":"{}"}]"#)),
                r#""stage" of stage 1 must be a stage name such as "$match"."#
            );
            assert_eq!(
                message_of(&with_base(r#""pipeline":[{"stage":"$match","body":"{}","enabled":"no"}]"#)),
                r#""enabled" of stage 1 must be true or false."#
            );
            assert_eq!(
                message_of(&with_base(r#""pipeline":[{"stage":"$match","body":1}]"#)),
                r#""body" of stage 1 must be a string or an array of lines."#
            );
        }

        #[test]
        fn gives_the_four_worked_examples_their_results() {
            assert_eq!(
                parsed_query_file(r#"{"name":"a","database":"shop","collection":"orders"}"#),
                Ok(file("a", "shop", "orders", find("", "", "")))
            );
            assert_eq!(
                parsed_query_file(TOTALS_BY_CUSTOMER),
                Ok(QueryFile {
                    connection: Some("Production".to_owned()),
                    ..file(
                        "Totals by customer",
                        "shop",
                        "orders",
                        pipeline(&[
                            ("$match", "{ status: \"paid\" }", true),
                            ("$group", "{\n  _id: \"$customer\",\n  total: { $sum: \"$total\" }\n}", true),
                            ("$sort", "{ total: -1 }", false),
                        ]),
                    )
                })
            );
            assert_eq!(
                message_of(r#"{"name":"a","database":"shop"}"#),
                r#""collection" is missing: it must be a non-empty string."#
            );
            assert_eq!(message_of("[]"), "it must be a JSON object.");
        }

        #[test]
        fn reads_a_file_saved_with_a_byte_order_mark() {
            assert!(
                parsed_query_file("\u{FEFF}{\"name\":\"a\",\"database\":\"shop\",\"collection\":\"orders\"}").is_ok()
            );
        }

        #[test]
        fn gives_a_filter_written_as_an_array_of_lines_on_three_lines() {
            let read = parsed_query_file(&with_base(r#""filter":["{", "  a: 1", "}"]"#)).unwrap();
            assert_eq!(read.query, find("{\n  a: 1\n}", "", ""));
        }

        #[test]
        fn reads_the_collation_and_the_hint_of_the_file_mario_and_a_blank_hint_as_none() {
            let mario = r#"{"name":"Mario","database":"shop","collection":"people","filter":"{ name: \"mario\" }","collation":"{ locale: \"it\", strength: 1 }","hint":"by_city"}"#;
            let expected =
                FindText::new("{ name: \"mario\" }", "", "").with_options("{ locale: \"it\", strength: 1 }", "by_city");
            assert_eq!(parsed_query_file(mario), Ok(file("Mario", "shop", "people", QueryText::Find(expected))));
            let blank = parsed_query_file(r#"{"name":"a","database":"shop","collection":"orders","hint":"  "}"#);
            assert_eq!(blank, Ok(file("a", "shop", "orders", find("", "", ""))));
            let lines =
                parsed_query_file(&with_base(r#""collation":["{","  locale: \"it\"","}"],"hint":[" a_1 "]"#)).unwrap();
            assert_eq!(
                lines.query,
                QueryText::Find(FindText::new("", "", "").with_options("{\n  locale: \"it\"\n}", "a_1"))
            );
        }

        #[test]
        fn gives_the_messages_of_the_rows_that_name_the_collation_and_the_hint() {
            assert_eq!(message_of(&with_base(r#""hint":1"#)), r#""hint" must be a string or an array of lines."#);
            assert_eq!(
                message_of(&with_base(r#""collation":{}"#)),
                r#""collation" must be a string or an array of lines."#
            );
            let both = r#"it has both a "pipeline" and "filter", "sort", "projection", "collation" or "hint": keep one or the other."#;
            assert_eq!(message_of(&with_base(r#""pipeline":[],"collation":"{ locale: \"it\" }""#)), both);
            assert_eq!(message_of(&with_base(r#""pipeline":[],"hint":"a_1""#)), both);
            assert_eq!(message_of(&with_base(r#""pipeline":[],"hint":"  ""#)), "read");
        }

        #[test]
        fn reads_a_file_with_an_extra_field_which_is_ignored() {
            let read = parsed_query_file(&with_base(r#""owner":"ada""#));
            assert_eq!(read, Ok(file("n", "d", "c", find("", "", ""))));
        }

        #[test]
        fn reads_a_filter_that_is_not_valid_mongosh_as_it_is_it_is_refused_only_when_it_runs() {
            let read = parsed_query_file(&with_base(r#""filter":"{ a: ""#)).unwrap();
            assert_eq!(read.query, find("{ a: ", "", ""));
        }

        #[test]
        fn drops_the_spaces_around_the_name_the_database_and_the_collection_and_an_empty_connection() {
            let read = parsed_query_file(
                r#"{"name":" X ","database":" d ","collection":" c ","connection":"  ","sort":null}"#,
            );
            assert_eq!(read, Ok(file("X", "d", "c", find("", "", ""))));
        }

        #[test]
        fn reads_a_pipeline_that_is_empty_as_a_pipeline_and_a_stage_without_enabled_as_enabled() {
            let empty = parsed_query_file(&with_base(r#""pipeline":[]"#)).unwrap();
            assert_eq!(empty.query, pipeline(&[]));
            let one = parsed_query_file(&with_base(r#""pipeline":[{"stage":" $limit ","body":"5"}]"#)).unwrap();
            assert_eq!(one.query, pipeline(&[("$limit", "5", true)]));
        }
    }
}
