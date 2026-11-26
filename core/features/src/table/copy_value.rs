//! Ported from `src/features/table/copy-value.ts`
//! Feature: table.copy-value
//!
//! Copies the value of the selected cell in mongosh syntax: on one line, with its type, whole, never in the short form
//! of the cell. It writes nothing.

use super::text;
use super::types::{start_args, table_plan};
use crate::query::format::{Layout, formatted_value};
use datardo_shared::feature::{After, Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;

/// The text **Copy value** copies: the value as `query.format` writes it, `NumberLong(1204)`, `Double(5)`,
/// `["a", "b"]`.
#[must_use]
pub fn copied_value(value: &Json) -> String {
    formatted_value(value, Layout::OneLine, None)
}

/// Feature: table.copy-value
///
/// No step: the value of `args.value` goes to the clipboard. A cell with no value (`args` without `value`) copies
/// nothing and leaves the clipboard as it was.
///
/// # Errors
/// Never.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let after = match args.get("value") {
        None => vec![],
        Some(value) => vec![After::Copy { text: copied_value(value) }],
    };
    Ok(run(table_plan(text::plans::COPY_VALUE, vec![], after)))
}

/// Feature: table.copy-value.
pub const COPY_VALUE: OperationFeature = OperationFeature { id: "table.copy-value", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_copy_value {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::query::testing::{canonical_date, context_of, int32_value, int64_value};
        use datardo_shared::feature::first_answers;
        use serde_json::json;

        fn copied(args: Json) -> Outcome {
            plan(&context_of("table.copy-value"), &first_answers(args)).unwrap()
        }

        fn copied_text(value: Json, text: &str) {
            assert_match(&copied(json!({ "value": value })), &json!({ "plan": { "after": [{ "text": text }] } }));
        }

        #[test]
        fn copies_the_value_in_mongosh_syntax_with_its_type_never_the_short_form_of_the_cell() {
            assert_match(
                &copied(json!({ "value": "paid" })),
                &json!({ "plan": { "after": [{ "kind": "copy", "text": "\"paid\"" }] } }),
            );
            copied_text(canonical_date("2024-03-15T10:30:00.000Z"), "ISODate(\"2024-03-15T10:30:00.000Z\")");
            copied_text(json!(["a", "b"]), "[\"a\", \"b\"]");
            copied_text(int64_value("1204"), "NumberLong(1204)");
            copied_text(json!({ "$numberDouble": "5.0" }), "Double(5)");
            copied_text(int32_value(42), "42");
        }

        #[test]
        fn copies_the_whole_value_of_a_cut_cell_and_nothing_from_an_empty_cell() {
            let long = "x".repeat(400);
            copied_text(json!(long), &format!("\"{long}\""));
            assert_match(&copied(json!({})), &json!({ "kind": "run", "plan": { "after": [] } }));
        }
    }
}
