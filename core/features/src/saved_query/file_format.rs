//! Ported from `src/features/saved-query/file-format.ts`
//! Feature: saved-query.file-format. The text of a file of the queries folder: JSON that reads well and gives small
//! differences in git, byte for byte what Mongoster 0.8.0 writes for the same query (its `serializeProjectQuery`, its
//! decision D15). The fields are in a fixed order; the texts are the mongosh the user typed, never parsed or
//! formatted; a text of several lines is an array of lines. Nothing in it belongs to one machine: no connection
//! string, no identifier, no time.

use super::types::{QueryFile, QueryText};
use datardo_shared::js::{js_trim, json_text_indented};
use datardo_shared::json::{Json, JsonObject};

/// A text of one line as a string, of several lines as an array of lines, whatever line breaks it had.
#[must_use]
pub fn text_value(text: &str) -> Json {
    let lines = text.replace("\r\n", "\n").replace('\r', "\n");
    if lines.contains('\n') { Json::Array(lines.split('\n').map(Json::from).collect()) } else { Json::String(lines) }
}

fn query_fields(query: &QueryText) -> JsonObject {
    let mut fields = JsonObject::new();
    match query {
        QueryText::Pipeline(pipeline) => {
            let stages = pipeline
                .stages
                .iter()
                .map(|stage| {
                    let mut written = JsonObject::new();
                    written.insert("stage".to_owned(), Json::from(js_trim(&stage.name)));
                    written.insert("body".to_owned(), text_value(js_trim(&stage.body)));
                    if !stage.enabled {
                        written.insert("enabled".to_owned(), Json::Bool(false));
                    }
                    Json::Object(written)
                })
                .collect();
            fields.insert("pipeline".to_owned(), Json::Array(stages));
        }
        QueryText::Find(find) => {
            // Mongoster 0.11.0's `FIND_KEYS`: a find without a collation and a hint is written as before them.
            let texts = [
                ("filter", &find.filter),
                ("sort", &find.sort),
                ("projection", &find.projection),
                ("collation", &find.collation),
                ("hint", &find.hint),
            ];
            for (field, text) in texts {
                let text = js_trim(text);
                if !text.is_empty() {
                    fields.insert(field.to_owned(), text_value(text));
                }
            }
            if fields.is_empty() {
                fields.insert("filter".to_owned(), Json::from("{}"));
            }
        }
    }
    fields
}

/// Feature: saved-query.file-format — the text of the file of a saved query, ending with one line break.
#[must_use]
pub fn query_file_text(query: &QueryFile) -> String {
    let description = query.description.as_deref().map_or("", js_trim);
    let connection = query.connection.as_deref().map_or("", js_trim);
    let mut file = JsonObject::new();
    file.insert("name".to_owned(), Json::from(query.name.as_str()));
    if !description.is_empty() {
        file.insert("description".to_owned(), text_value(description));
    }
    if !connection.is_empty() {
        file.insert("connection".to_owned(), Json::from(connection));
    }
    file.insert("database".to_owned(), Json::from(query.database.as_str()));
    file.insert("collection".to_owned(), Json::from(query.collection.as_str()));
    for (field, value) in query_fields(&query.query) {
        file.insert(field, value);
    }
    format!("{}\n", json_text_indented(&Json::Object(file)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_file_format {
        use super::super::*;
        use crate::saved_query::parse_file::parsed_query_file;
        use crate::saved_query::testing::{find, pipeline};
        use crate::saved_query::types::FindText;

        /// The files Mongoster 0.8.0 wrote with its own `serializeProjectQuery`, kept byte for byte.
        const TOTALS_BY_CUSTOMER: &str =
            include_str!("../../../../test/fixtures/saved-query/mongoster-0.8.0/shop/orders/totals-by-customer.json");
        const PAID_THIS_MONTH: &str =
            include_str!("../../../../test/fixtures/saved-query/mongoster-0.8.0/shop/orders/paid-this-month.json");
        const ALL: &str = include_str!("../../../../test/fixtures/saved-query/mongoster-0.8.0/shop/orders/all.json");
        const MINE: &str = include_str!("../../../../test/fixtures/saved-query/mongoster-0.8.0/misc/mine.json");
        /// The files Mongoster 0.11.0's `serializeProjectQuery` wrote for the finds *Mario* and *Italian*.
        const MARIO: &str =
            include_str!("../../../../test/fixtures/saved-query/mongoster-0.11.0/shop/people/mario.json");
        const ITALIAN: &str =
            include_str!("../../../../test/fixtures/saved-query/mongoster-0.11.0/shop/people/italian.json");

        fn of_people(name: &str, query: QueryText) -> QueryFile {
            QueryFile { name: name.to_owned(), collection: "people".to_owned(), query, ..all() }
        }

        fn mario() -> QueryFile {
            let find =
                FindText::new("{ name: \"mario\" }", "", "").with_options("{ locale: \"it\", strength: 1 }", "by_city");
            of_people("Mario", QueryText::Find(find))
        }

        fn italian() -> QueryFile {
            of_people("Italian", QueryText::Find(FindText::new("", "", "").with_options("{ locale: \"it\" }", "")))
        }

        fn paid_this_month() -> QueryFile {
            QueryFile {
                name: "Paid this month".to_owned(),
                description: Some("Orders paid since the first of the month".to_owned()),
                connection: None,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                query: find(
                    "{\n  status: \"paid\",\n  createdAt: { $gte: ISODate(\"2024-03-01\") }\n}",
                    "{ createdAt: -1 }",
                    "",
                ),
            }
        }

        fn totals_by_customer() -> QueryFile {
            QueryFile {
                name: "Totals by customer".to_owned(),
                description: None,
                connection: Some("Production".to_owned()),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                query: pipeline(&[
                    ("$match", "{ status: \"paid\" }", true),
                    ("$group", "{\n  _id: \"$customer\",\n  total: { $sum: \"$total\" }\n}", true),
                    ("$sort", "{ total: -1 }", false),
                ]),
            }
        }

        fn all() -> QueryFile {
            QueryFile {
                name: "All".to_owned(),
                description: None,
                connection: None,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                query: find("", "", ""),
            }
        }

        fn parsed(text: &str) -> Json {
            serde_json::from_str(text).unwrap()
        }

        #[test]
        fn gives_the_three_worked_examples_exactly_their_files_byte_for_byte_with_n_line_ends_and_one_at_the_end() {
            assert_eq!(
                query_file_text(&paid_this_month()),
                [
                    "{",
                    "  \"name\": \"Paid this month\",",
                    "  \"description\": \"Orders paid since the first of the month\",",
                    "  \"database\": \"shop\",",
                    "  \"collection\": \"orders\",",
                    "  \"filter\": [",
                    "    \"{\",",
                    "    \"  status: \\\"paid\\\",\",",
                    "    \"  createdAt: { $gte: ISODate(\\\"2024-03-01\\\") }\",",
                    "    \"}\"",
                    "  ],",
                    "  \"sort\": \"{ createdAt: -1 }\"",
                    "}",
                    "",
                ]
                .join("\n")
            );
            assert_eq!(query_file_text(&totals_by_customer()), TOTALS_BY_CUSTOMER);
            assert_eq!(
                query_file_text(&all()),
                "{\n  \"name\": \"All\",\n  \"database\": \"shop\",\n  \"collection\": \"orders\",\n  \"filter\": \"{}\"\n}\n"
            );
        }

        #[test]
        fn gives_back_the_same_query_from_a_file_it_wrote_and_the_same_bytes_when_written_again() {
            for query in [paid_this_month(), totals_by_customer(), all()] {
                let text = query_file_text(&query);
                let read = parsed_query_file(&text);
                assert!(read.is_ok());
                assert_eq!(query_file_text(&read.unwrap()), text);
            }
            let read = parsed_query_file(&query_file_text(&totals_by_customer()));
            assert_eq!(read, Ok(totals_by_customer()));
        }

        #[test]
        fn writes_the_bytes_mongoster_0_8_0_writes_for_the_same_query() {
            assert_eq!(query_file_text(&paid_this_month()), PAID_THIS_MONTH);
            assert_eq!(query_file_text(&all()), ALL);
            let mine = parsed_query_file(MINE).unwrap();
            assert_eq!(query_file_text(&mine), MINE);
        }

        #[test]
        fn gives_the_finds_mario_and_italian_exactly_their_files() {
            assert_eq!(
                query_file_text(&mario()),
                [
                    "{",
                    "  \"name\": \"Mario\",",
                    "  \"database\": \"shop\",",
                    "  \"collection\": \"people\",",
                    "  \"filter\": \"{ name: \\\"mario\\\" }\",",
                    "  \"collation\": \"{ locale: \\\"it\\\", strength: 1 }\",",
                    "  \"hint\": \"by_city\"",
                    "}",
                    "",
                ]
                .join("\n")
            );
            assert_eq!(
                parsed(&query_file_text(&italian())),
                serde_json::json!({ "name": "Italian", "database": "shop", "collection": "people", "collation": "{ locale: \"it\" }" })
            );
        }

        #[test]
        fn writes_the_bytes_mongoster_0_11_0_writes_for_a_find_with_a_collation_and_a_hint() {
            assert_eq!(query_file_text(&mario()), MARIO);
            assert_eq!(query_file_text(&italian()), ITALIAN);
            for file in [MARIO, ITALIAN] {
                assert_eq!(query_file_text(&parsed_query_file(file).unwrap()), file);
            }
        }

        #[test]
        fn writes_a_find_without_a_collation_and_a_hint_as_before_them_also_when_they_are_blank() {
            let blank = FindText::new("{ a: 1 }", "{ b: -1 }", "").with_options("  ", "");
            let before = query_file_text(&QueryFile { query: find("{ a: 1 }", "{ b: -1 }", ""), ..all() });
            assert_eq!(query_file_text(&QueryFile { query: QueryText::Find(blank), ..all() }), before);
            assert!(!before.contains("collation") && !before.contains("hint"));
        }

        #[test]
        fn writes_a_filter_as_typed_with_its_single_quotes_and_its_comment() {
            let filter = "{ _id: ObjectId('65f1c0de9a1b2c3d4e5f6a7b') } // mine";
            let text = query_file_text(&QueryFile { query: find(filter, "", ""), ..all() });
            assert_eq!(parsed(&text)["filter"], filter);
        }

        #[test]
        fn writes_a_filter_typed_with_r_n_line_ends_as_an_array_of_lines_with_no_r_in_them() {
            let text = query_file_text(&QueryFile { query: find("{\r\n  a: 1\r\n}", "", ""), ..all() });
            assert_eq!(parsed(&text)["filter"], serde_json::json!(["{", "  a: 1", "}"]));
            assert!(!text.contains("\\r"));
            assert!(!text.contains('\r'));
        }

        #[test]
        fn holds_no_connection_string_password_or_identifier_of_a_connection_and_no_time() {
            let text = query_file_text(&paid_this_month());
            let keys: Vec<String> = parsed(&text).as_object().unwrap().keys().cloned().collect();
            assert_eq!(keys, ["name", "description", "database", "collection", "filter", "sort"]);
            for word in ["mongodb://", "c-local", "version", "\"at\""] {
                assert!(!text.contains(word), "{word}");
            }
        }

        #[test]
        fn writes_a_sort_or_a_projection_alone_without_an_empty_filter() {
            assert_eq!(
                parsed(&query_file_text(&QueryFile { query: find("", "", "{ total: 1 }"), ..all() })),
                serde_json::json!({
                    "name": "All",
                    "database": "shop",
                    "collection": "orders",
                    "projection": "{ total: 1 }",
                })
            );
        }
    }
}
