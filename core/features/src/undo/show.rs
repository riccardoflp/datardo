//! Ported from `src/features/undo/show.ts`
//! Feature: undo.show — the **Undo history** page: the recorded operations of every connection, newest first, with
//! what each one did and the space it takes; from here an operation is undone, inspected or removed.

use super::text::page_text;
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run,
};

/// Feature: undo.show. Opening the page: no step; what follows shows the one **Undo history** tab of the app.
///
/// # Errors
/// Never.
pub fn plan(_context: &Context, _answers: &Answers) -> Decided<Outcome> {
    Ok(run(Plan {
        title: page_text::TITLE.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: page_text::OPENS_NOTHING.to_owned() },
        publishes: false,
        after: vec![After::Open { page: "undo".to_owned(), at: None }],
    }))
}

/// Feature: undo.show, the opening of the page.
pub const OPEN: OperationFeature = OperationFeature { id: "undo.show", plan };

#[cfg(test)]
mod tests {
    use crate::undo::state::history::{UndoEvent, reduce_undo};
    use crate::undo::testing::{entry, undo_with};
    use datardo_shared::state::undo::OperationId;
    use serde_json::json;

    mod undo_show {
        use super::*;

        #[test]
        fn keeps_the_filter_of_the_page() {
            let kept = reduce_undo(undo_with(vec![entry(&json!({}))]), &UndoEvent::Filtered { filter: "cache".into() });
            assert_eq!(kept.filter, "cache");
        }

        #[test]
        fn expands_a_row_with_what_undoing_does() {
            let opened = reduce_undo(
                undo_with(vec![entry(&json!({}))]),
                &UndoEvent::Expanded { operation: Some(OperationId::from("op-1")) },
            );
            assert_eq!(opened.expanded, Some(OperationId::from("op-1")));
        }
    }
}
