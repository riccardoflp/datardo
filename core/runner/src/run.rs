//! `runner.run`: runs a plan. Around its steps, in this order: the read-only guard, the confirmation, the steps one
//! by one with what each says happens when it fails, then what follows and the notification. Ported from
//! `src/runner/run.ts`.
//!
//! The TypeScript runner also records what the undo history keeps (`undo.record`), publishes for redis-oplog
//! (`oplog.publish`), marks an undo as running (`undo.revert`) and runs fed steps (`backup`): those parts wait for the
//! ports of `undo/*`, `oplog/publish` and `backup/types` to the features (rounds 2 and 3). Until then no catalog has
//! `undo.record`, `oplog.publish` or a fed step, and the runner does here what the TypeScript does without them.

use crate::log::LogEntry;
use crate::notify::Notice;
use crate::ports::CancellationToken;
use crate::runtime::Runner;
use crate::steps::{FailedStep, GuardRefusal, Running, StepFailure, StepsOutcome, guard_step};
use crate::thrown::Thrown;
use crate::work::{EndOnDrop, WorkStart};
use datardo_features::runner::error::{ErrorContext, ErrorFacts, ErrorKind, error_message};
use datardo_features::runner::step_text::text_of_step;
use datardo_features::runner::text::{CAN_BE_UNDONE, RECONNECT, steps_failed, stopped_after, stopped_at};
use datardo_shared::bridge::IntentResult;
use datardo_shared::feature::{
    Context, Danger, Failure, Level, NotificationAction, OnFailure, Plan, StartedBy, Step, Undo,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::{ConfirmStep, Confirmation, LogKind, RunnerEvent};
use datardo_shared::target::Target;
use std::sync::Arc;

/// How a plan is run: who started it, and what else cancels it.
#[derive(Clone, Debug)]
pub struct RunOptions {
    /// Who started the feature.
    pub started_by: StartedBy,
    /// What else cancels it.
    pub cancel: Option<CancellationToken>,
}

/// The line on undo of a plan's confirmation (`undo.note`): its reason when it cannot be undone, and otherwise that it
/// can be (the note of the connection's settings waits for `undo.note`).
fn undo_line(plan: &Plan) -> String {
    match &plan.undo {
        Undo::Cannot { cannot } => cannot.clone(),
        Undo::Keeps { .. } => CAN_BE_UNDONE.to_owned(),
    }
}

/// What the confirmation shows of a plan (`runner.confirm`).
///
/// # Errors
/// A plan whose danger is None, which is not confirmed.
pub fn confirmation_of(plan: &Plan, context: &Context) -> Result<Confirmation, Failure> {
    if plan.danger == Danger::None {
        return Err(Failure::new("A plan whose danger is None is not confirmed."));
    }
    let target = Some(&context.target);
    let steps = plan
        .steps
        .iter()
        .map(|step| ConfirmStep {
            text: text_of_step(step, target),
            group: step.group().map(str::to_owned),
            instead: match step.on_failure() {
                Some(OnFailure::Instead { steps, .. }) => {
                    Some(steps.iter().map(|other| text_of_step(other, target)).collect())
                }
                _ => None,
            },
            go_on: matches!(step.on_failure(), Some(OnFailure::GoOn)).then_some(true),
        })
        .collect();
    Ok(Confirmation {
        title: plan.title.clone(),
        danger: plan.danger.clone(),
        touches: plan.touches.clone(),
        steps,
        undo_line: undo_line(plan),
    })
}

/// **Reconnect**, offered with an error of the kind *not connected* (`runner.error`).
#[must_use]
pub fn reconnect(connection: &ConnectionId) -> NotificationAction {
    NotificationAction {
        label: RECONNECT.to_owned(),
        element: None,
        feature: FeatureId::from("connection.connect"),
        target: Target::Connection { connection: connection.clone() },
        args: None,
    }
}

/// The connections of a plan's engine steps, those of `instead` included, each once, in order.
fn engine_connections(plan: &Plan) -> Vec<ConnectionId> {
    let mut connections: Vec<ConnectionId> = Vec::new();
    for step in &plan.steps {
        let instead = match step.on_failure() {
            Some(OnFailure::Instead { steps, .. }) => steps.as_slice(),
            _ => &[],
        };
        for each in std::iter::once(step).chain(instead) {
            if let Step::Engine(engine) = each
                && !connections.contains(&engine.connection)
            {
                connections.push(engine.connection.clone());
            }
        }
    }
    connections
}

/// What a plan waits behind: the plans on the same connections; a plan that writes files and reaches no deployment,
/// the plans on the same files, so that a long export or a scheduled run does not hold back the app's other plans (a
/// cancel, a setting); the other plans of the app, for the rest.
#[must_use]
pub fn queue_keys(plan: &Plan) -> Vec<String> {
    let connections = engine_connections(plan);
    if !connections.is_empty() {
        return connections.into_iter().map(|connection| connection.0).collect();
    }
    let files: Vec<String> = plan
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::File(file) => Some(format!("file:{}", file.path)),
            _ => None,
        })
        .collect();
    if files.is_empty() { vec!["app".to_owned()] } else { files }
}

impl Runner {
    /// Feature: runner.run. Runs a plan the feature returned, after the guard and the confirmation its danger asks
    /// for; what follows is carried out once the plan has left its queue (a feature it starts queues behind it
    /// otherwise).
    ///
    /// # Errors
    /// A step of `instead` that failed; anything the plan's run threw.
    pub async fn run_plan(
        self: &Arc<Self>,
        plan: &Plan,
        context: &Context,
        options: &RunOptions,
    ) -> Result<IntentResult, Thrown> {
        if let Some(refused) = plan.steps.iter().find_map(|step| guard_step(self.ports(), step)) {
            return Ok(self.refused_by(context, &refused));
        }
        if plan.danger != Danger::None {
            let confirmation = confirmation_of(plan, context)?;
            if !self.ports().dialogs.confirm(&context.feature, confirmation).await {
                return Ok(IntentResult::Cancelled);
            }
        }
        let keys = queue_keys(plan);
        let result = self.queue().run(&keys, self.run_confirmed(plan, context, options)).await?;
        if result == IntentResult::Done {
            self.carry_out_after(context, &plan.after).await;
        }
        Ok(result)
    }

    async fn run_confirmed(
        &self,
        plan: &Plan,
        context: &Context,
        options: &RunOptions,
    ) -> Result<IntentResult, Thrown> {
        let connections = engine_connections(plan);
        let work = self.work().begin(WorkStart {
            connection: connections.first().cloned(),
            cancel: options.cancel.clone(),
            ..WorkStart::new(context.feature.clone(), plan.title.clone())
        });
        let _ending = EndOnDrop(Arc::clone(&work));
        let running = Running { runner: self, context, work: &work, observer: None };
        let outcome = running.run_steps(plan).await;
        for connection in &connections {
            self.ports()
                .state
                .dispatch(AppEvent::Runner(RunnerEvent::RefreshAsked { connection: Some(connection.clone()) }));
        }
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => {
                work.end(Some(error.text()));
                return Err(error);
            }
        };
        let result = self.ended(plan, context, outcome);
        work.end(match &result {
            IntentResult::Failed { message, .. } => Some(message.clone()),
            _ => None,
        });
        Ok(result)
    }

    fn ended(&self, plan: &Plan, context: &Context, outcome: StepsOutcome) -> IntentResult {
        let quiet = self.ports().ends_with_own_message.as_ref().is_some_and(|own| own(plan));
        let feature = context.feature.as_str();
        #[allow(clippy::cast_precision_loss)]
        let total = plan.steps.len() as f64;
        if let Some(after) = outcome.cancelled_after {
            #[allow(clippy::cast_precision_loss)]
            let how_far = stopped_after(after as f64, total);
            self.log(vec![LogEntry::new(feature, LogKind::Info, format!("cancelled: {how_far}"))]);
            if !quiet {
                self.notify(Notice::new(feature, Level::Info, outcome.cancelled_said.unwrap_or(how_far)));
            }
            return IntentResult::Cancelled;
        }
        if let Some(failed) = outcome.failed {
            return match &failed.failure {
                StepFailure::Guard(refusal) => self.refused_by(context, refusal),
                StepFailure::Thrown(_) => self.stopped(plan, context, quiet, &failed),
            };
        }
        if !outcome.failed_on_the_way.is_empty() {
            self.notify(Notice::new(feature, Level::Warning, steps_failed(&plan.title, &outcome.failed_on_the_way)));
        }
        IntentResult::Done
    }

    /// A step failed and stopped the plan: *Stopped at step 3 of 5.* with the error, as a notification of the kind
    /// error.
    fn stopped(&self, plan: &Plan, context: &Context, quiet: bool, failed: &FailedStep) -> IntentResult {
        let step = plan.steps.get(failed.index);
        let connection = match step {
            Some(Step::Engine(step)) => Some(&step.connection),
            _ => None,
        };
        let error = match &failed.failure {
            StepFailure::Thrown(thrown) => thrown.to_json(),
            StepFailure::Guard(refusal) => refusal.thrown().to_json(),
        };
        let error_context = ErrorContext {
            connection: connection.map(|connection| self.connection_name(connection)),
            path: match step {
                Some(Step::File(step)) => Some(step.path.clone()),
                _ => None,
            },
            ..ErrorContext::default()
        };
        let shown = error_message(&ErrorFacts::of_json(&error), &error_context);
        #[allow(clippy::cast_precision_loss)]
        let message = format!("{} {}", stopped_at((failed.index + 1) as f64, plan.steps.len() as f64), shown.message);
        let feature = context.feature.as_str();
        if quiet {
            self.log(vec![LogEntry::new(feature, LogKind::Error, message.clone())]);
            return IntentResult::Failed { message, details: Some(shown.details) };
        }
        let actions = match connection {
            Some(connection) if shown.kind == ErrorKind::NotConnected => Some(vec![reconnect(connection)]),
            _ => None,
        };
        self.notify(Notice {
            actions,
            ..Notice::new(feature, Level::Error, message.clone()).with_details(shown.details.clone())
        });
        IntentResult::Failed { message, details: Some(shown.details) }
    }

    fn refused_by(&self, context: &Context, refusal: &GuardRefusal) -> IntentResult {
        self.report_refusal(&context.feature, &refusal.code, &refusal.message, context.started_by);
        IntentResult::Refused { code: refusal.code.clone(), message: refusal.message.clone() }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ports::EngineReply;
    use crate::start::StartOptions;
    use crate::testing::{
        Harness, Options, Server, del_step, failing, harness, json_of, key_of, plan_feature, plan_intent, plan_of,
        settle,
    };
    use crate::work::SHOW_AFTER_MS;
    use datardo_shared::engine_request::RedisReply;
    use datardo_shared::feature::{EngineStep, Platform};
    use datardo_shared::json::Json;
    use datardo_shared::state::initial_state;
    use serde_json::json;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use tokio::sync::Notify;

    fn three() -> Plan {
        plan_of("Delete three keys", vec![del_step("a"), del_step("b"), del_step("c")], Danger::None)
    }

    async fn started(plan: &Plan, options: Options) -> (Harness, IntentResult) {
        let test = harness(Options { features: vec![plan_feature("test.delete")], ..options });
        let result = test.runner.start(plan_intent("test.delete", plan), StartOptions::default()).await;
        (test, result)
    }

    fn with(step: EngineStep, change: impl FnOnce(&mut EngineStep)) -> EngineStep {
        let mut step = step;
        change(&mut step);
        step
    }

    fn last_notification(test: &Harness) -> Json {
        json_of(test.state().runner.notifications.last().unwrap())
    }

    fn ones() -> Server {
        failing(&[], Thrown::message("unused"))
    }

    mod runner_run {
        use super::*;

        #[tokio::test]
        async fn refuses_a_plan_on_a_read_only_connection_sends_nothing_and_says_why() {
            let (test, result) =
                started(&three(), Options { read_only: Arc::new(|_| true), ..Options::default() }).await;
            assert_eq!(
                result,
                IntentResult::Refused {
                    code: "runner.run/read-only".into(),
                    message: "The connection Local is read-only.".into()
                }
            );
            assert_eq!(test.sent_count(), 0);
            assert_eq!(last_notification(&test)["level"], "warning");
        }

        #[tokio::test]
        async fn runs_the_guard_again_before_each_step_that_writes() {
            let read_only = Arc::new(AtomicBool::new(false));
            let (seen, set) = (Arc::clone(&read_only), Arc::clone(&read_only));
            let server: Server = Arc::new(move |_request, _cancel| {
                set.store(true, Ordering::SeqCst);
                Box::pin(async { Ok(EngineReply::Redis(RedisReply::Number(1.0))) })
            });
            let options = Options {
                read_only: Arc::new(move |_| seen.load(Ordering::SeqCst)),
                server: Some(server),
                ..Options::default()
            };
            let (test, result) = started(&three(), options).await;
            assert_eq!(test.sent_keys(), vec!["a"]);
            assert!(matches!(result, IntentResult::Refused { code, .. } if code == "runner.run/read-only"));
        }

        #[tokio::test]
        async fn refuses_a_plan_on_a_connection_that_is_not_connected() {
            let (test, result) =
                started(&three(), Options { connected: Arc::new(|_| false), ..Options::default() }).await;
            assert!(matches!(result, IntentResult::Refused { code, .. } if code == "runner.run/not-connected"));
            assert_eq!(test.sent_count(), 0);
        }

        #[tokio::test]
        async fn writes_each_step_in_the_log_before_it_is_sent_and_its_outcome_after() {
            let (test, _result) = started(&three(), Options { server: Some(ones()), ..Options::default() }).await;
            assert_eq!(
                test.log(),
                vec![
                    "[test.delete] DEL a",
                    "[test.delete] 1 changed in 0 ms",
                    "[test.delete] DEL b",
                    "[test.delete] 1 changed in 0 ms",
                    "[test.delete] DEL c",
                    "[test.delete] 1 changed in 0 ms",
                ]
            );
            let first = json_of(&test.state().runner.log[0]);
            assert_eq!(first["connection"], "Local");
            assert_eq!(first["source"], "test.delete");
            assert_eq!(first["kind"], "step");
        }

        #[tokio::test]
        async fn stops_at_a_step_that_fails_the_steps_before_stay_done_the_steps_after_are_not_sent() {
            let server = failing(&["b"], Thrown::message("ERR it failed"));
            let (test, result) = started(&three(), Options { server: Some(server), ..Options::default() }).await;
            assert_eq!(test.sent_keys(), vec!["a", "b"]);
            assert!(
                matches!(&result, IntentResult::Failed { message, .. } if message == "Stopped at step 2 of 3. ERR it failed")
            );
            assert!(test.log().contains(&"[test.delete] failed: ERR it failed".to_owned()));
            let shown = last_notification(&test);
            assert_eq!(shown["level"], "error");
            assert_eq!(shown["text"], "Stopped at step 2 of 3. ERR it failed");
        }

        #[tokio::test]
        async fn goes_on_after_a_step_that_says_so_and_says_which_steps_failed() {
            let go_on = with(del_step("b"), |step| step.on_failure = Some(OnFailure::GoOn));
            let plan = plan_of("Delete three keys", vec![del_step("a"), go_on, del_step("c")], Danger::None);
            let server = failing(&["b"], Thrown::message("ERR it failed"));
            let (test, result) = started(&plan, Options { server: Some(server), ..Options::default() }).await;
            assert_eq!(test.sent_keys(), vec!["a", "b", "c"]);
            assert_eq!(result, IntentResult::Done);
            let shown = last_notification(&test);
            assert_eq!(shown["level"], "warning");
            assert_eq!(shown["text"], "Delete three keys: this step failed: DEL b.");
        }

        #[tokio::test]
        async fn runs_the_steps_of_instead_when_a_step_fails_with_one_of_its_codes() {
            let instead =
                OnFailure::Instead { steps: vec![Step::Engine(del_step("b2"))], codes: Some(vec![json!(48)]) };
            let b = with(del_step("b"), |step| step.on_failure = Some(instead));
            let plan = plan_of("Delete", vec![del_step("a"), b, del_step("c")], Danger::None);
            let server = failing(&["b"], Thrown::with_code("NamespaceExists", 48));
            let (test, result) = started(&plan, Options { server: Some(server), ..Options::default() }).await;
            assert_eq!(test.sent_keys(), vec!["a", "b", "b2", "c"]);
            assert_eq!(result, IntentResult::Done);
        }

        #[tokio::test]
        async fn stops_when_a_step_fails_with_a_code_instead_does_not_name() {
            let instead =
                OnFailure::Instead { steps: vec![Step::Engine(del_step("b2"))], codes: Some(vec![json!(48)]) };
            let b = with(del_step("b"), |step| step.on_failure = Some(instead));
            let plan = plan_of("Delete", vec![del_step("a"), b, del_step("c")], Danger::None);
            let server = failing(&["b"], Thrown::with_code("other", 1));
            let (test, result) = started(&plan, Options { server: Some(server), ..Options::default() }).await;
            assert_eq!(test.sent_keys(), vec!["a", "b"]);
            assert!(matches!(result, IntentResult::Failed { .. }));
        }

        #[tokio::test]
        async fn stops_only_its_own_group_when_a_step_of_a_group_fails() {
            let grouped = |key: &str, group: &str| with(del_step(key), |step| step.group = Some(group.to_owned()));
            let plan = plan_of(
                "Copy two files",
                vec![grouped("a1", "first"), grouped("a2", "first"), grouped("a3", "first"), grouped("b1", "second")],
                Danger::None,
            );
            let server = failing(&["a2"], Thrown::message("ERR it failed"));
            let (test, result) = started(&plan, Options { server: Some(server), ..Options::default() }).await;
            assert_eq!(test.sent_keys(), vec!["a1", "a2", "b1"]);
            assert_eq!(result, IntentResult::Done);
            assert_eq!(last_notification(&test)["level"], "warning");
        }

        #[tokio::test(start_paused = true)]
        async fn shows_a_plan_that_runs_longer_than_400_ms_as_work_in_progress_and_removes_it_when_it_ends() {
            let finish = Arc::new(Notify::new());
            let answer = Arc::clone(&finish);
            let server: Server = Arc::new(move |_request, _cancel| {
                let answer = Arc::clone(&answer);
                Box::pin(async move {
                    answer.notified().await;
                    Ok(EngineReply::Redis(RedisReply::Number(1.0)))
                })
            });
            let test = harness(Options {
                features: vec![plan_feature("test.delete")],
                server: Some(server),
                ..Options::default()
            });
            let plan = plan_of("Slow", vec![del_step("a")], Danger::None);
            let running = tokio::spawn(test.runner.start(plan_intent("test.delete", &plan), StartOptions::default()));
            settle().await;
            tokio::time::advance(Duration::from_millis(SHOW_AFTER_MS - 1)).await;
            settle().await;
            assert!(test.state().runner.work.is_empty());
            tokio::time::advance(Duration::from_millis(1)).await;
            settle().await;
            let work = json_of(&test.state().runner.work);
            assert_eq!(work[0]["title"], "Slow");
            assert_eq!(work[0]["connection"], "local");
            finish.notify_one();
            running.await.unwrap();
            assert!(test.state().runner.work.is_empty());
        }

        #[tokio::test]
        async fn asks_the_pages_of_the_connection_to_read_again_after_a_plan() {
            let (test, _result) = started(&three(), Options::default()).await;
            let refreshed = &test.state().runner.refreshed;
            assert_eq!(refreshed.times, 1);
            assert_eq!(refreshed.connection, Some(ConnectionId::from("local")));
        }

        #[tokio::test]
        async fn runs_two_plans_on_the_same_connection_one_after_the_other_in_the_order_they_were_confirmed() {
            let order = Arc::new(Mutex::new(Vec::new()));
            let release = Arc::new(Notify::new());
            let (seen, released) = (Arc::clone(&order), Arc::clone(&release));
            let server: Server = Arc::new(move |request, _cancel| {
                let key = key_of(&request);
                seen.lock().unwrap().push(format!("sent {key}"));
                let released = Arc::clone(&released);
                Box::pin(async move {
                    if key == "first" {
                        released.notified().await;
                    }
                    Ok(EngineReply::Redis(RedisReply::Number(1.0)))
                })
            });
            let test = harness(Options {
                features: vec![plan_feature("test.first"), plan_feature("test.second")],
                server: Some(server),
                ..Options::default()
            });
            let first = tokio::spawn(test.runner.start(
                plan_intent("test.first", &plan_of("First", vec![del_step("first")], Danger::None)),
                StartOptions::default(),
            ));
            let second = tokio::spawn(test.runner.start(
                plan_intent("test.second", &plan_of("Second", vec![del_step("second")], Danger::None)),
                StartOptions::default(),
            ));
            settle().await;
            assert_eq!(*order.lock().unwrap(), vec!["sent first"]);
            release.notify_one();
            first.await.unwrap();
            second.await.unwrap();
            assert_eq!(*order.lock().unwrap(), vec!["sent first", "sent second"]);
        }
    }

    fn context() -> Context {
        Context {
            feature: FeatureId::from("test.delete"),
            now: 0.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(initial_state()),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    mod runner_confirm {
        use super::*;

        #[tokio::test]
        async fn runs_a_plan_whose_danger_is_none_with_no_confirmation() {
            let (test, _result) =
                started(&plan_of("Save", vec![del_step("a")], Danger::None), Options::default()).await;
            assert!(test.confirmations.lock().unwrap().is_empty());
            assert_eq!(test.sent_count(), 1);
        }

        #[test]
        fn shows_the_title_the_text_what_it_touches_every_step_and_the_line_on_undo() {
            let danger = Danger::Confirm { text: "Delete 2 keys?".into(), button: "Delete".into() };
            let plan = Plan {
                touches: Some("2 keys".into()),
                ..plan_of("Delete keys", vec![del_step("a"), del_step("b")], danger)
            };
            assert_eq!(
                json_of(&confirmation_of(&plan, &context()).unwrap()),
                json!({
                    "title": "Delete keys",
                    "danger": { "kind": "confirm", "text": "Delete 2 keys?", "button": "Delete" },
                    "touches": "2 keys",
                    "steps": [{ "text": "DEL a" }, { "text": "DEL b" }],
                    "undoLine": "Nothing is kept."
                })
            );
        }

        #[test]
        fn says_the_plan_can_be_undone_word_for_word_when_the_undo_history_keeps_it() {
            let danger = Danger::Confirm { text: "Delete?".into(), button: "Delete".into() };
            let plan =
                Plan { undo: Undo::Keeps { keeps: Json::Null }, ..plan_of("Delete", vec![del_step("a")], danger) };
            assert_eq!(
                confirmation_of(&plan, &context()).unwrap().undo_line,
                "It can be undone from the Undo history."
            );
        }

        #[tokio::test]
        async fn ends_the_feature_when_cancelled_nothing_is_run_and_the_log_has_no_line() {
            let danger = Danger::Confirm { text: "Delete?".into(), button: "Delete".into() };
            let plan = plan_of("Delete", vec![del_step("a")], danger);
            let (test, result) = started(&plan, Options { confirmed: false, ..Options::default() }).await;
            assert_eq!(result, IntentResult::Cancelled);
            assert_eq!(test.confirmations.lock().unwrap().len(), 1);
            assert_eq!(test.sent_count(), 0);
            assert!(test.state().runner.log.is_empty());
        }
    }

    mod runner_error {
        use super::*;

        #[tokio::test]
        async fn offers_reconnect_with_an_error_of_the_kind_not_connected() {
            let server = failing(&["a"], Thrown::with_code("connect ECONNREFUSED", "ECONNREFUSED"));
            let plan = plan_of("Delete", vec![del_step("a")], Danger::None);
            let (test, _result) = started(&plan, Options { server: Some(server), ..Options::default() }).await;
            let shown = last_notification(&test);
            assert_eq!(shown["level"], "error");
            assert_eq!(shown["text"], "Stopped at step 1 of 1. Local is not connected.");
            assert_eq!(
                shown["actions"],
                json!([{ "label": "Reconnect", "feature": "connection.connect",
                         "target": { "kind": "connection", "connection": "local" } }])
            );
        }
    }
}
