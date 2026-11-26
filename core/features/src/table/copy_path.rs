//! Ported from `src/features/table/copy-path.ts`
//! Feature: table.copy-path
//!
//! Copies the dotted path of the field of a cell or of a column, as a query uses it: `items.sku`, with no position for
//! an element of an expanded array. It writes nothing.

use super::text;
use super::types::{start_args, table_plan, text_of};
use datardo_shared::feature::{After, Answers, Context, Decided, OperationFeature, Outcome, run};

/// Feature: table.copy-path
///
/// No step: the key of the column, `args.key`, goes to the clipboard without quotes.
///
/// # Errors
/// Never.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let key = text_of(&args, "key");
    let after = if key.is_empty() { vec![] } else { vec![After::Copy { text: key.to_owned() }] };
    Ok(run(table_plan(text::plans::COPY_PATH, vec![], after)))
}

/// Feature: table.copy-path.
pub const COPY_PATH: OperationFeature = OperationFeature { id: "table.copy-path", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_copy_path {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::query::testing::context_of;
        use datardo_shared::feature::first_answers;
        use serde_json::json;

        #[test]
        fn copies_the_key_of_the_column_without_quotes_and_without_a_position() {
            let copied =
                |key: &str| plan(&context_of("table.copy-path"), &first_answers(json!({ "key": key }))).unwrap();
            assert_match(
                &copied("address.city"),
                &json!({ "plan": { "after": [{ "kind": "copy", "text": "address.city" }] } }),
            );
            assert_match(&copied("items.sku"), &json!({ "plan": { "after": [{ "text": "items.sku" }] } }));
        }
    }
}
