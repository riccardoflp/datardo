//! Ported from `src/features/pubsub/clear.ts`
//! Feature: pubsub.clear
//!
//! Empties the list of messages, with the messages a pause holds, to start watching from now. Nothing is sent to the
//! server: the subscriptions, the filter and the pause stay. No confirmation, as **Clear** of the Watch changes page;
//! the messages are kept nowhere else, so it cannot be undone.

use super::keep::cleared_kept;
use super::text;
use super::types::{PubSubPage, page_connection_of};
use datardo_shared::feature::{Answers, AppStep, Context, Decided, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::state::connections::saved_connection;
use serde_json::json;

/// Whether **Clear** is offered: the list or the held messages are not empty.
#[must_use]
pub fn is_clear_offered(page: &PubSubPage) -> bool {
    !page.kept.listed.is_empty() || !page.kept.held.is_empty()
}

/// Feature: pubsub.clear — the app step `clear the messages of the Pub/Sub page of Cache local`.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let steps = connection
        .map(|connection| {
            vec![Step::App(AppStep {
                text: text::clear::step(&connection.saved.name),
                on_failure: None,
                group: None,
                action: "pubsub.clear".to_owned(),
                args: json!({ "connection": connection.saved.id }),
            })]
        })
        .unwrap_or_default();
    Ok(run(Plan {
        title: text::clear::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::clear::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// The page once `pubsub.clear` ran: no message listed or held, every count of **Subscriptions** back to 0, nothing
/// selected or inspected. The subscriptions, the filter and the pause stay.
#[must_use]
pub fn cleared_page(page: &PubSubPage) -> PubSubPage {
    let mut after = page.clone();
    after.fields.inspected = None;
    after.kept = cleared_kept(&page.kept);
    for each in &mut after.fields.subscriptions {
        each.received = 0;
    }
    after.fields.selected = vec![];
    after
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::pause::{pause_label, paused_page};
    use crate::pubsub::testing::{
        NOW, cache_local, listening_to_orders as listening, plan_of, pubsub_context, pubsub_state, with_arrived,
    };

    mod pubsub_clear {
        use super::*;

        #[test]
        fn leaves_none_of_1_204_listed_and_42_held_and_the_button_reads_resume_with_no_number_when_paused() {
            let page = with_arrived(&paused_page(&with_arrived(&listening(), 1204, NOW)), 42, NOW);
            assert_eq!((page.kept.listed.len(), page.kept.held.len()), (1204, 42));
            let mut selected = page.clone();
            selected.fields.selected = vec![3];
            selected.fields.inspected = Some(3);
            let cleared = cleared_page(&selected);
            assert_eq!((cleared.kept.listed.len(), cleared.kept.held.len(), cleared.fields.selected.len()), (0, 0, 0));
            assert_eq!(cleared.fields.inspected, None);
            assert_eq!(pause_label(&cleared), "Resume");
        }

        #[test]
        fn keeps_the_page_subscribed_the_next_message_published_is_listed_and_the_counts_are_back_to_0() {
            let mut counted = listening();
            counted.fields.subscriptions[0].received = 7;
            let cleared = cleared_page(&with_arrived(&counted, 7, NOW));
            assert_eq!(cleared.fields.subscriptions, listening().fields.subscriptions);
            assert_eq!(with_arrived(&cleared, 1, NOW).kept.listed.len(), 1);
        }

        #[test]
        fn sends_nothing_to_the_server_one_app_step() {
            let context = pubsub_context("pubsub.clear", pubsub_state(vec![listening()]), &cache_local());
            let steps = plan_of(plan(&context, &Answers::new())).steps;
            assert_eq!(
                steps.iter().map(|step| (matches!(step, Step::App(_)), step.text().to_owned())).collect::<Vec<_>>(),
                vec![(true, "clear the messages of the Pub/Sub page of Cache local".to_owned())]
            );
        }
    }
}
