//! Notifications (`runner.notify`) and refusals (`runner.refuse`) as the runner sends them: each is a line of the Log
//! and a notification, and the same message within 30 seconds counts on the one shown instead of adding another.
//! Ported from `src/runner/notify.ts`.

use crate::log::{LogEntry, write_log};
use crate::ports::{Clock, StateHolder};
use datardo_shared::feature::{Level, NotificationAction, StartedBy};
use datardo_shared::ids::{FeatureId, RefusalCode};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::{LogKind, Notification, RunnerEvent};

/// The same message within 30 seconds is counted, not repeated (Datardo's choice).
pub const REPEAT_WINDOW_MS: f64 = 30_000.0;

/// What a notification says.
#[derive(Clone, PartialEq, Debug)]
pub struct Notice {
    /// The feature it is about.
    pub feature: String,
    /// Its kind.
    pub level: Level,
    /// Its text.
    pub text: String,
    /// What **Details** shows.
    pub details: Option<String>,
    /// Its buttons; two at most are shown.
    pub actions: Option<Vec<NotificationAction>>,
    /// The connection's name, for its line of the Log.
    pub connection: Option<String>,
    /// The element the notification carries, when a feature draws it.
    pub element: Option<String>,
}

impl Notice {
    /// A notice with its feature, level and text.
    #[must_use]
    pub fn new(feature: impl Into<String>, level: Level, text: impl Into<String>) -> Self {
        Self {
            feature: feature.into(),
            level,
            text: text.into(),
            details: None,
            actions: None,
            connection: None,
            element: None,
        }
    }

    /// The same notice, with what **Details** shows.
    #[must_use]
    pub fn with_details(self, details: impl Into<String>) -> Self {
        Self { details: Some(details.into()), ..self }
    }
}

/// Writes the notice in the Log and shows it, or counts it on the same one shown within 30 seconds.
pub fn notify(state: &dyn StateHolder, clock: &dyn Clock, notice: Notice) {
    write_log(
        state,
        clock,
        vec![
            LogEntry::new(notice.feature.clone(), LogKind::Notification, notice.text.clone())
                .on(notice.connection.clone()),
        ],
    );
    show_notification(state, clock, notice);
}

/// A refusal (`runner.refuse`): `[<feature>] refused: <code>` and the message in the Log, and a notification of the
/// kind *warning* whose **Details** is the code, for a person. A refusal to a tool of the MCP server is its error, and
/// that of a scheduled task's run is logged in its run log and notified by `task.notify`, not by a notification of its
/// own.
pub fn report_refusal(
    state: &dyn StateHolder,
    clock: &dyn Clock,
    feature: &FeatureId,
    code: &RefusalCode,
    message: &str,
    audience: StartedBy,
) {
    write_log(
        state,
        clock,
        vec![LogEntry::new(feature.as_str(), LogKind::Refusal, format!("refused: {} {message}", code.as_str()))],
    );
    if audience == StartedBy::User {
        show_notification(
            state,
            clock,
            Notice::new(feature.as_str(), Level::Warning, message).with_details(code.as_str()),
        );
    }
}

/// Shows a notification already written in the Log: a refusal's line is its own.
fn show_notification(state: &dyn StateHolder, clock: &dyn Clock, notice: Notice) {
    let current = state.get();
    let runner = &current.runner;
    let now = clock.now();
    let same = runner
        .notifications
        .iter()
        .find(|item| item.level == notice.level && item.text == notice.text && now - item.time <= REPEAT_WINDOW_MS);
    let notification = Notification {
        id: same.map_or_else(|| format!("notification-{}", runner.logged), |same| same.id.clone()),
        level: notice.level,
        text: notice.text,
        feature: Some(FeatureId::from(notice.feature.as_str())),
        details: notice.details,
        actions: notice.actions.map(|actions| actions.into_iter().take(2).collect()),
        element: notice.element,
        count: same.map_or(0, |same| same.count) + 1,
        time: now,
        log_line: Some(runner.logged),
    };
    state.dispatch(AppEvent::Runner(RunnerEvent::Notified { notification }));
}

/// Keeps a value until Datardo quits, under a key (an `After` of kind `remember`).
pub fn remember(state: &dyn StateHolder, key: &str, value: Json) {
    state.dispatch(AppEvent::Runner(RunnerEvent::Remembered { key: key.to_owned(), value }));
}

/// The parts of `test/unit/runner/notify.test.ts` the runner does; what the window draws of them stays in TypeScript.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::start::StartOptions;
    use crate::testing::{Harness, Options, harness, intent, json_of};
    use datardo_shared::bridge::IntentResult;
    use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, RunnableFeature, refuse};
    use datardo_shared::target::Target;
    use serde_json::json;

    fn notice(level: Level, text: &str) -> Notice {
        Notice::new("test.feature", level, text)
    }

    fn send(test: &Harness, notice: Notice) {
        test.runner.notify(notice);
    }

    mod runner_notify {
        use super::*;

        #[test]
        fn has_a_kind_its_text_and_at_most_two_actions() {
            let test = harness(Options::default());
            let action = NotificationAction {
                label: "Undo".into(),
                element: None,
                feature: FeatureId::from("undo.run"),
                target: Target::App,
                args: None,
            };
            let actions = Some(vec![action.clone(), action.clone(), action]);
            send(&test, Notice { actions, ..notice(Level::Success, "Deleted 3 keys.") });
            let shown = json_of(&test.state().runner.notifications[0]);
            assert_eq!(shown["level"], "success");
            assert_eq!(shown["text"], "Deleted 3 keys.");
            assert_eq!(shown["actions"].as_array().unwrap().len(), 2);
        }

        #[test]
        fn counts_the_same_message_within_30_seconds_on_the_one_shown() {
            let test = harness(Options::default());
            send(&test, notice(Level::Warning, "Same."));
            test.advance(10_000.0);
            send(&test, notice(Level::Warning, "Same."));
            send(&test, notice(Level::Warning, "Same."));
            let shown = &test.state().runner.notifications;
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].count, 3);
            test.advance(31_000.0);
            send(&test, notice(Level::Warning, "Same."));
            assert_eq!(test.state().runner.notifications.len(), 2);
        }

        #[test]
        fn is_also_a_line_of_the_log_which_show_in_log_finds() {
            let test = harness(Options::default());
            send(&test, notice(Level::Info, "Saved."));
            let state = test.state();
            let shown = &state.runner.notifications[0];
            let line = state.runner.log.iter().find(|line| Some(line.id) == shown.log_line).unwrap();
            assert_eq!(line.kind, LogKind::Notification);
            assert_eq!(line.text, "[test.feature] Saved.");
        }
    }

    fn refusing_plan(_context: &Context, _answers: &Answers) -> Decided<Outcome> {
        Ok(refuse("test.refusing/read-only", "The connection Production is read-only."))
    }

    const REFUSING: RunnableFeature =
        RunnableFeature::Operation(OperationFeature { id: "test.refusing", plan: refusing_plan });

    mod runner_refuse {
        use super::*;

        #[tokio::test]
        async fn shows_a_refusal_as_a_warning_with_its_code_under_details() {
            let test = harness(Options { features: vec![REFUSING], ..Options::default() });
            let result = test.runner.start(intent("test.refusing"), StartOptions::default()).await;
            assert!(matches!(result, IntentResult::Refused { .. }));
            let shown = json_of(&test.state().runner.notifications);
            assert_eq!(shown.as_array().unwrap().len(), 1);
            assert_eq!(shown[0]["level"], "warning");
            assert_eq!(shown[0]["text"], "The connection Production is read-only.");
            assert_eq!(shown[0]["details"], "test.refusing/read-only");
            assert!(test.state().runner.dialogs.is_empty());
        }

        #[tokio::test]
        async fn writes_the_code_and_the_message_in_the_log() {
            let test = harness(Options { features: vec![REFUSING], ..Options::default() });
            test.runner.start(intent("test.refusing"), StartOptions::default()).await;
            assert_eq!(
                test.log(),
                vec!["[test.refusing] refused: test.refusing/read-only The connection Production is read-only."]
            );
        }

        #[test]
        fn returns_a_refusal_to_a_tool_of_the_mcp_server_with_no_notification() {
            let test = harness(Options::default());
            let code = RefusalCode::from("test.feature/no");
            test.runner.report_refusal(&FeatureId::from("test.feature"), &code, "No.", StartedBy::Mcp);
            assert!(test.state().runner.notifications.is_empty());
            assert_eq!(test.log(), vec!["[test.feature] refused: test.feature/no No."]);
            assert_eq!(json_of(&test.state().runner.log[0])["kind"], json!("refusal"));
        }
    }
}
