//! Ported from `src/features/playground/results.ts`
//! Feature: playground.results
//!
//! What a run returned, under the editor: the documents as a table or as text, a single value, the lines the script
//! printed, or the error with its line. The results of a run stay in the tab until the next run, and are not kept
//! when the tab closes or Datardo restarts. Ported from Mongoster's `src/webview/playground.ts`,
//! `src/playground/resultPanel.ts` and `src/playground/shell.ts` (`result`, `serialize`, `toPlaygroundError`).
//!
//! The window draws the results; here are the read of **Table** and **JSON**, how a run ends ([`ending`]), what a
//! value is a document ([`table`]) and the value of a run ([`value`]).

pub mod ending;
pub mod table;
pub mod value;

use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::Json;

/// The read **Table** and **JSON** send: `{ tab, layout }`, kept for the next runs of every playground.
pub const LAYOUT_READ_ID: &str = "playground.results:layout";

fn layout_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.layout".to_owned(), args: args.clone() }))
}

fn answers_nothing(_replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::Null)
}

/// `playground.results:layout`: the layout chosen; it answers nothing.
pub const LAYOUT_READ: ReadFeature =
    ReadFeature { id: LAYOUT_READ_ID, request: layout_request, parse: answers_nothing, after: None };

#[cfg(test)]
mod tests {
    mod playground_results {
        use super::super::ending::script_line;
        use super::super::value::{LastValue, result_value};
        use super::super::*;
        use crate::playground::runtime::printing::{PrintLayout, Printed, printed_line};
        use datardo_shared::state::playgrounds::RunValue;
        use serde_json::json;

        fn order(n: usize) -> Json {
            json!({ "_id": { "$numberInt": n.to_string() }, "item": "pen" })
        }

        fn documents_of(value: &RunValue) -> (usize, bool) {
            let RunValue::Documents { documents, more } = value else { panic!("Expected documents") };
            (documents.len(), *more)
        }

        #[test]
        fn keeps_the_first_200_documents_of_a_cursor_of_201_and_says_there_are_others() {
            let value = result_value(LastValue::Cursor { documents: (0..201).map(order).collect() });
            assert_eq!(documents_of(&value), (200, true));
        }

        #[test]
        fn takes_an_array_of_2_documents_and_a_cursor_of_1_document_as_documents() {
            let two = result_value(LastValue::Value { value: json!([order(1), order(2)]) });
            assert_eq!(documents_of(&two), (2, false));
            let one = result_value(LastValue::Cursor { documents: vec![order(1)] });
            assert_eq!(documents_of(&one), (1, false));
            assert_eq!(documents_of(&result_value(LastValue::Cursor { documents: Vec::new() })), (0, false));
        }

        #[test]
        fn keeps_a_value_and_a_value_that_cannot_be_bson_as_its_text() {
            assert_eq!(result_value(LastValue::Value { value: json!(1204) }), RunValue::Value { value: json!(1204) });
            assert_eq!(
                result_value(LastValue::Text { text: "[Function total]".to_owned() }),
                RunValue::Text { text: "[Function total]".to_owned() }
            );
            assert_eq!(
                printed_line(&[Printed::Function { name: String::new() }], PrintLayout::Line),
                "[Function anonymous]"
            );
        }

        #[test]
        fn writes_printjson_on_its_own_lines() {
            let printed =
                printed_line(&[Printed::Value { value: json!({ "b": { "$numberInt": "1" } }) }], PrintLayout::Pretty);
            assert_eq!(printed, "{ b: 1 }");
        }

        #[test]
        fn gives_an_error_the_line_of_the_script() {
            assert_eq!(script_line(Some(2), 3), Some(4));
        }
    }
}
