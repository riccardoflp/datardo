//! Ported from `src/features/table/expand.ts`
//! Feature: table.expand
//!
//! Shows the fields of a sub-document as columns of their own, and the elements of an array of sub-documents as
//! sub-rows, without changing the query. The expanded paths are remembered for the collection of the connection.

use super::text;
use super::types::{
    SavedColumns, collection_label, collection_of, save_columns_step, start_args, table_plan, text_of, texts_of,
};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;

/// The expanded paths with those added, in the order they were expanded, each once.
#[must_use]
pub fn expanded_with(expanded: &[String], added: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(expanded.len() + added.len());
    for each in expanded.iter().chain(added) {
        if !kept.contains(each) {
            kept.push(each.clone());
        }
    }
    kept
}

/// Feature: table.expand
///
/// One app step that remembers the expanded paths of the collection with `args.key` added, or with `args.below` too for
/// all levels (the expandable paths under it in the page, `expandable_below`). `args.expanded` are the paths expanded
/// now.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let place = collection_of(context, &args);
    let key = text_of(&args, "key");
    let below = texts_of(&args, "below");
    let all_levels = args.get("allLevels") == Some(&Json::Bool(true));
    let mut added = vec![key.to_owned()];
    if all_levels {
        added.extend(below);
    }
    let expanded = expanded_with(&texts_of(&args, "expanded"), &added);
    let label = collection_label(context, &place);
    let step_text =
        if all_levels { text::plans::expand_all_step(key, &label) } else { text::plans::expand_step(key, &label) };
    let step = save_columns_step(&step_text, &place, SavedColumns::Expanded(expanded));
    Ok(run(table_plan(text::plans::EXPAND, vec![step], vec![])))
}

/// Feature: table.expand.
pub const EXPAND: OperationFeature = OperationFeature { id: "table.expand", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_expand {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::query::testing::context_of;
        use datardo_shared::feature::first_answers;
        use serde_json::json;

        #[test]
        fn remembers_address_expanded_for_local_shop_people_in_one_app_step() {
            let outcome = plan(
                &context_of("table.expand"),
                &first_answers(json!({ "database": "shop", "collection": "people", "key": "address", "expanded": [] })),
            )
            .unwrap();
            assert_match(
                &outcome,
                &json!({
                    "kind": "run",
                    "plan": { "steps": [{
                        "kind": "app",
                        "action": "table.save-columns",
                        "text": "expand the column address of c-local / shop / people",
                        "args": { "expanded": ["address"] },
                    }] },
                }),
            );
        }

        #[test]
        fn expands_all_levels() {
            let outcome = plan(
                &context_of("table.expand"),
                &first_answers(json!({
                    "database": "shop", "collection": "people", "key": "address", "below": ["address.geo"],
                    "allLevels": true, "expanded": [],
                })),
            )
            .unwrap();
            assert_match(
                &outcome,
                &json!({ "plan": { "steps": [{
                    "text": "expand the column address and all its levels of c-local / shop / people",
                    "args": { "expanded": ["address", "address.geo"] },
                }] } }),
            );
        }
    }
}
