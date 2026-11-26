//! Ported from `src/features/table/collapse.ts`
//! Feature: table.collapse
//!
//! Puts an expanded sub-document or array back into one column. The paths expanded under it stay remembered, so that
//! expanding it again shows them as they were.

use super::text;
use super::types::{
    SavedColumns, collection_label, collection_of, save_columns_step, start_args, table_plan, text_of, texts_of,
};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};

/// The expanded paths without the one collapsed; those under it are kept.
#[must_use]
pub fn expanded_without(expanded: &[String], key: &str) -> Vec<String> {
    expanded.iter().filter(|each| *each != key).cloned().collect()
}

/// Feature: table.collapse
///
/// One app step that remembers the expanded paths of the collection without `args.key`; `args.expanded` are the paths
/// expanded now.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let place = collection_of(context, &args);
    let key = text_of(&args, "key");
    let expanded = expanded_without(&texts_of(&args, "expanded"), key);
    let step_text = text::plans::collapse_step(key, &collection_label(context, &place));
    let step = save_columns_step(&step_text, &place, SavedColumns::Expanded(expanded));
    Ok(run(table_plan(text::plans::COLLAPSE, vec![step], vec![])))
}

/// Feature: table.collapse.
pub const COLLAPSE: OperationFeature = OperationFeature { id: "table.collapse", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_collapse {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::query::testing::context_of;
        use datardo_shared::feature::first_answers;
        use serde_json::json;

        #[test]
        fn forgets_the_column_collapsed_and_keeps_those_under_it() {
            let outcome = plan(
                &context_of("table.collapse"),
                &first_answers(json!({
                    "database": "shop", "collection": "people", "key": "address",
                    "expanded": ["address", "address.geo"],
                })),
            )
            .unwrap();
            assert_match(
                &outcome,
                &json!({ "plan": { "steps": [
                    { "text": "collapse the column address of c-local / shop / people",
                      "args": { "expanded": ["address.geo"] } },
                ] } }),
            );
        }
    }
}
