//! Ported from Mongoster 0.12.0, `src/paste.ts › TreeClipboard.copy` with `cut`
//! Feature: tree.cut
//!
//! Takes the selected nodes to the tree clipboard as `tree.copy` does, to move them with the next **Paste**
//! (`transfer.move`) instead of copying them. Nothing changes in the tree or in a deployment until then; a read-only
//! connection is refused, since nothing can be moved from it.

use super::copy::take;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome};

/// Feature: tree.cut — the selected nodes on the tree clipboard, to move.
///
/// # Errors
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    Ok(take(context, answers, true))
}

/// Feature: tree.cut, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tree.cut", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tree_cut {
    use super::*;
    use crate::tree::copy::testing::{context, on_nodes, plan_of, said};
    use datardo_shared::json::to_json;
    use serde_json::json;

    fn cutting(connection: &str, nodes: serde_json::Value) -> Outcome {
        plan(&context("tree.cut"), &on_nodes(connection, nodes)).unwrap()
    }

    #[test]
    fn says_one_collection_cut_and_changes_nothing_until_it_is_pasted() {
        let cut = plan_of(cutting("c-local", json!([{ "database": "shop", "collection": "orders" }])));
        assert_eq!(said(&cut), "1 collection cut: paste on a database or a connection");
        assert_eq!(cut.steps[0].text(), "put the collection orders of Local › shop on the tree clipboard, to move");
        assert_eq!(to_json(&cut.steps)[0]["args"]["clipboard"]["cut"], true);
        assert!(cut.steps.iter().all(|step| matches!(step, datardo_shared::feature::Step::App(_))));
    }

    #[test]
    fn refuses_a_read_only_connection_and_leaves_the_clipboard_as_it_was() {
        assert_eq!(
            to_json(&cutting("c-prod", json!([{ "database": "shop", "collection": "orders" }]))),
            json!({
                "kind": "refuse",
                "code": "tree.cut/read-only",
                "message": "The connection Production is read-only: nothing can be moved from it.",
            })
        );
    }

    #[test]
    fn refuses_what_copy_refuses_with_the_same_messages() {
        let mixed = cutting("c-local", json!([{ "database": "shop" }, { "database": "shop", "collection": "orders" }]));
        assert_eq!(to_json(&mixed)["code"], "tree.cut/mixed");
        assert_eq!(to_json(&mixed)["message"], "Copy only databases or only collections at a time.");
        assert_eq!(to_json(&cutting("c-local", json!([])))["code"], "tree.cut/no-node");
    }
}
