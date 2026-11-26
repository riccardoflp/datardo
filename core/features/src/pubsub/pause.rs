//! Ported from `src/features/pubsub/pause.ts`
//! Feature: pubsub.pause
//!
//! Holds the new messages without unsubscribing, so that the list stands still while it is read. Nothing is sent to
//! the server: the subscriptions stay. **Pause** reads **Resume (42)** while paused, with the number of messages held,
//! as in Mongoster's Watch tab (`src/webview/watch.ts`). The pause is not kept with the tab.

use super::keep::{paused_kept, resumed_kept};
use super::text;
use super::types::{PubSubPage, page_connection_of};
use datardo_shared::feature::{Answers, AppStep, Context, Decided, NO_DANGER, Outcome, Plan, Step, Undo, args_of, run};
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Pause, or resume.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum PauseVariant {
    Pause,
    Resume,
}

/// What the button of the toolbar reads: **Pause**, **Resume (3)**, or **Resume** when nothing is held.
#[must_use]
pub fn pause_label(page: &PubSubPage) -> String {
    if !page.kept.paused {
        return text::pause::PAUSE.to_owned();
    }
    let held = page.kept.held.len();
    if held == 0 { text::pause::RESUME.to_owned() } else { text::pause::resume_held(held as f64) }
}

/// Whether **Pause** is offered: the page has a subscription, or is paused.
#[must_use]
pub fn is_pause_offered(page: &PubSubPage) -> bool {
    !page.fields.subscriptions.is_empty() || page.kept.paused
}

/// Feature: pubsub.pause — `'resume'` (the command `pubsub.pause:resume`) resumes; anything else pauses.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let variant = if args_of(answers) == &Json::from("resume") { PauseVariant::Resume } else { PauseVariant::Pause };
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let steps = connection
        .map(|connection| {
            let (text, action) = match variant {
                PauseVariant::Pause => (text::pause::pause_step(&connection.saved.name), "pubsub.pause"),
                PauseVariant::Resume => (text::pause::resume_step(&connection.saved.name), "pubsub.resume"),
            };
            vec![Step::App(AppStep {
                text,
                on_failure: None,
                group: None,
                action: action.to_owned(),
                args: json!({ "connection": connection.saved.id }),
            })]
        })
        .unwrap_or_default();
    Ok(run(Plan {
        title: match variant {
            PauseVariant::Pause => text::pause::PAUSE_TITLE,
            PauseVariant::Resume => text::pause::RESUME_TITLE,
        }
        .to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::pause::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// The page once `pubsub.pause` ran.
#[must_use]
pub fn paused_page(page: &PubSubPage) -> PubSubPage {
    PubSubPage { kept: paused_kept(&page.kept), fields: page.fields.clone() }
}

/// The page once `pubsub.resume` ran: the held messages join the list, with the times they arrived.
#[must_use]
pub fn resumed_page(page: &PubSubPage) -> PubSubPage {
    PubSubPage { kept: resumed_kept(&page.kept), fields: page.fields.clone() }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::reconnect::{disconnected_page, reconnected_page};
    use crate::pubsub::testing::{
        NOW, OFFSET, cache_local, listening_to_orders as listening, plan_of, pubsub_context, pubsub_state, with_arrived,
    };
    use crate::pubsub::types::{Row, opened_page};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;

    mod pubsub_pause {
        use super::*;

        #[test]
        fn holds_three_messages_while_paused_no_row_is_added_and_the_button_reads_resume_3() {
            let paused = with_arrived(&paused_page(&listening()), 3, NOW);
            assert_eq!(paused.kept.listed, vec![]);
            assert_eq!(pause_label(&paused), "Resume (3)");
            assert_eq!(pause_label(&listening()), "Pause");
        }

        #[test]
        fn adds_the_three_rows_on_resume_with_the_times_they_arrived_not_the_time_of_the_resume() {
            let resumed = resumed_page(&with_arrived(&paused_page(&listening()), 3, NOW - 60_000.0));
            assert_eq!(
                resumed
                    .kept
                    .listed
                    .iter()
                    .map(|row| if let Row::Message(message) = row { message.received_at } else { 0.0 })
                    .collect::<Vec<_>>(),
                vec![NOW - 60_000.0, NOW - 59_999.0, NOW - 59_998.0]
            );
        }

        #[test]
        fn sends_no_command_to_the_server_one_app_step_pause_the_messages_of_the_pub_sub_page_of_cache_local() {
            let context = pubsub_context("pubsub.pause", pubsub_state(vec![listening()]), &cache_local());
            assert_eq!(
                to_json(&plan_of(plan(&context, &Answers::new())).steps),
                json!([{
                    "kind": "app",
                    "text": "pause the messages of the Pub/Sub page of Cache local",
                    "action": "pubsub.pause",
                    "args": { "connection": "c-cache" },
                }])
            );
            assert_eq!(
                plan_of(plan(&context, &first_answers(json!("resume")))).steps[0].text(),
                "resume the messages of the Pub/Sub page of Cache local"
            );
        }

        #[test]
        fn is_no_longer_paused_once_a_page_disconnected_while_paused_is_connected_again_and_the_held_messages_are_listed()
         {
            let held = with_arrived(&paused_page(&listening()), 2, NOW);
            let back = reconnected_page(&disconnected_page(&held, NOW + 10.0), NOW + 20.0);
            assert!(!back.kept.paused);
            assert_eq!(back.kept.listed.iter().filter(|row| matches!(row, Row::Message(_))).count(), 2);
        }

        #[test]
        fn is_not_kept_with_the_tab_a_restored_page_listens() {
            assert!(!opened_page(cache_local().saved.id, OFFSET).kept.paused);
        }
    }
}
