//! Carries out an intent (architecture, "From an action to its effect"): builds the context, calls the feature again
//! and again with what has been learned, asks, reads, refuses or runs, as the feature says. Ported from
//! `src/runner/start.ts`.

use crate::cancel::unless_cancelled;
use crate::continuing::ReadHandle;
use crate::decide::merged;
use crate::log::LogEntry;
use crate::notify::Notice;
use crate::ports::{CancellationToken, PortFuture};
use crate::run::RunOptions;
use crate::runtime::Runner;
use crate::thrown::Thrown;
use crate::work::{EndOnDrop, WorkStart};
use datardo_features::runner::error::{ErrorContext, ErrorFacts, error_message};
use datardo_features::runner::text::NEEDS_A_PERSON;
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::feature::{
    Answers, Context, ContinuingRead, Level, OperationFeature, Outcome, ReadFeature, ReadNeed, ReadStart,
    RunnableFeature, StartedBy, first_answers,
};
use datardo_shared::ids::RefusalCode;
use datardo_shared::json::Json;
use datardo_shared::question::Question;
use datardo_shared::state::runner::LogKind;
use std::sync::Arc;

/// How many times a feature may ask or read before the runner stops it, so that a mistake cannot loop forever.
const MOST_ROUNDS: usize = 50;

/// Who starts the feature, and what else cancels it.
#[derive(Clone, Debug)]
pub struct StartOptions {
    /// Who started it; a person in the window unless said.
    pub started_by: StartedBy,
    /// What else cancels it.
    pub cancel: Option<CancellationToken>,
    /// For a continuing read: where its results go, and whether it resumes (D84).
    pub read: ReadHandle,
}

impl Default for StartOptions {
    fn default() -> Self {
        Self { started_by: StartedBy::User, cancel: None, read: ReadHandle::default() }
    }
}

impl StartOptions {
    /// Started by this one.
    #[must_use]
    pub fn by(started_by: StartedBy) -> Self {
        Self { started_by, cancel: None, read: ReadHandle::default() }
    }
}

/// A feature being carried out: its context, and what else cancels it.
#[derive(Clone)]
pub(crate) struct Session {
    pub(crate) context: Context,
    pub(crate) cancel: Option<CancellationToken>,
}

/// Whether a read's after is carried out: when the user (not another feature) started it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadAfter {
    With,
    Without,
}

/// What one call of the feature gave: how it ended, or what it learned.
pub(crate) enum Followed {
    Result(IntentResult),
    Learned(Answers),
}

impl Runner {
    /// Starts the feature an intent names and carries it out to its end. The future owns what it needs, so that it
    /// can be spawned.
    pub fn start(self: &Arc<Self>, intent: Intent, options: StartOptions) -> PortFuture<'static, IntentResult> {
        let runner = Arc::clone(self);
        Box::pin(async move { runner.start_now(intent, options).await })
    }

    async fn start_now(self: Arc<Self>, intent: Intent, options: StartOptions) -> IntentResult {
        let Some(feature) = self.ports().features.get(intent.feature.as_str()) else {
            return IntentResult::Failed {
                message: format!("Datardo has no feature named {}.", intent.feature),
                details: None,
            };
        };
        let context = Context {
            feature: intent.feature,
            now: self.now(),
            platform: self.ports().platform,
            started_by: options.started_by,
            place: intent.place,
            target: intent.target,
            state: self.ports().state.get(),
            zone: self.ports().zone,
        };
        let session = Session { context, cancel: options.cancel };
        let args = intent.args.unwrap_or(Json::Null);
        let result = match feature {
            RunnableFeature::Read(read) => self.start_kept_read(&session, read, args, &options.read).await,
            RunnableFeature::Operation(operation) => self.start_operation(&session, operation, args).await,
            RunnableFeature::Continuing(read) => self.start_continuing(&session, read, args, &options.read).await,
        };
        result.unwrap_or_else(|error| self.failed(&session, &error))
    }

    fn failed(&self, session: &Session, error: &Thrown) -> IntentResult {
        let context = &session.context;
        if error.is_cancelled() {
            self.log(vec![LogEntry::new(context.feature.as_str(), LogKind::Info, "cancelled")]);
            return IntentResult::Cancelled;
        }
        let shown = error_message(&ErrorFacts::of_json(&error.to_json()), &ErrorContext::default());
        self.log(vec![LogEntry::new(context.feature.as_str(), LogKind::Error, shown.details.clone())]);
        // The MCP server answers its tool with the error; a scheduled task's run notifies by `task.notify`.
        if context.started_by == StartedBy::User {
            self.notify(
                Notice::new(context.feature.as_str(), Level::Error, shown.message.clone())
                    .with_details(shown.details.clone()),
            );
        }
        IntentResult::Failed { message: shown.message, details: Some(shown.details) }
    }

    async fn start_operation(
        self: &Arc<Self>,
        session: &Session,
        feature: OperationFeature,
        args: Json,
    ) -> Result<IntentResult, Thrown> {
        let mut answers = first_answers(args);
        for _ in 0..MOST_ROUNDS {
            let outcome = (feature.plan)(&session.context, &answers)?;
            match self.follow(session, outcome).await? {
                Followed::Result(result) => return Ok(result),
                Followed::Learned(learned) => answers = merged(answers, learned),
            }
        }
        Ok(IntentResult::Failed {
            message: format!("{} asked more than {MOST_ROUNDS} times.", feature.id),
            details: None,
        })
    }

    pub(crate) fn follow<'a>(
        self: &'a Arc<Self>,
        session: &'a Session,
        outcome: Outcome,
    ) -> PortFuture<'a, Result<Followed, Thrown>> {
        Box::pin(async move {
            let context = &session.context;
            match outcome {
                Outcome::Refuse { code, message } => {
                    self.report_refusal(&context.feature, &code, &message, context.started_by);
                    Ok(Followed::Result(IntentResult::Refused { code, message }))
                }
                Outcome::Ask { question } => Ok(self.ask(session, question).await),
                Outcome::Read { need } => {
                    let result = self.read_need(session, &need).await?;
                    Ok(match result {
                        IntentResult::Read { result } => {
                            let mut learned = Answers::new();
                            learned.insert(need.key, result);
                            Followed::Learned(learned)
                        }
                        other => Followed::Result(other),
                    })
                }
                Outcome::Run { plan } => {
                    let options = RunOptions { started_by: context.started_by, cancel: session.cancel.clone() };
                    Ok(Followed::Result(self.run_plan(&plan, context, &options).await?))
                }
            }
        })
    }

    /// `runner.ask`: the question in a dialog, or a refusal when a tool of the MCP server asked.
    async fn ask(&self, session: &Session, question: Question) -> Followed {
        let context = &session.context;
        if context.started_by == StartedBy::Mcp {
            let code = RefusalCode::from("runner.ask/needs-a-person");
            self.report_refusal(&context.feature, &code, NEEDS_A_PERSON, StartedBy::Mcp);
            return Followed::Result(IntentResult::Refused { code, message: NEEDS_A_PERSON.to_owned() });
        }
        match self.ports().dialogs.ask(&context.feature, question).await {
            None => Followed::Result(IntentResult::Cancelled),
            Some(answers) => Followed::Learned(answers),
        }
    }

    async fn read_need(self: &Arc<Self>, session: &Session, need: &ReadNeed) -> Result<IntentResult, Thrown> {
        // A feature that needs a continuing read gets one call of it: what that call's Read gives.
        let (Some(RunnableFeature::Read(feature))
        | Some(RunnableFeature::Continuing(ContinuingRead { read: feature, .. }))) =
            self.ports().features.get(need.read.as_str())
        else {
            return Ok(IntentResult::Failed {
                message: format!("Datardo has no read named {}.", need.read),
                details: None,
            });
        };
        let context = Context { feature: need.read.clone(), ..session.context.clone() };
        let session = Session { context, cancel: session.cancel.clone() };
        self.start_read(&session, feature, need.args.clone(), ReadAfter::Without).await
    }

    /// A read started with an identifier takes its slot among the continuing reads: a newer read with the same
    /// identifier stops it, and so does `stop_read` (**Cancel** in place of **Analyze** and **Draw**, `runner.cancel`).
    /// One started without an identifier is its own.
    async fn start_kept_read(
        self: &Arc<Self>,
        session: &Session,
        feature: ReadFeature,
        args: Json,
        handle: &ReadHandle,
    ) -> Result<IntentResult, Thrown> {
        let Some(read) = &handle.read else {
            return self.start_read(session, feature, args, ReadAfter::With).await;
        };
        let (generation, cancel, _) = self.reads().take(read, session.cancel.as_ref());
        let kept = Session { context: session.context.clone(), cancel: Some(cancel) };
        let result = self.start_read(&kept, feature, args, ReadAfter::With).await;
        self.reads().end(read, generation);
        result
    }

    fn start_read<'a>(
        self: &'a Arc<Self>,
        session: &'a Session,
        feature: ReadFeature,
        args: Json,
        after: ReadAfter,
    ) -> PortFuture<'a, Result<IntentResult, Thrown>> {
        Box::pin(async move {
            let context = &session.context;
            let request = match (feature.request)(context, &args)? {
                ReadStart::Request(request) => request,
                ReadStart::Outcome(outcome) => {
                    return Ok(match self.follow(session, outcome).await? {
                        Followed::Result(result) => result,
                        Followed::Learned(_) => {
                            IntentResult::Failed { message: format!("{} cannot ask here.", feature.id), details: None }
                        }
                    });
                }
            };
            let work = self.work().begin(WorkStart {
                cancel: session.cancel.clone(),
                ..WorkStart::new(context.feature.clone(), context.feature.as_str())
            });
            let ending = EndOnDrop(Arc::clone(&work));
            let replies =
                unless_cancelled(self.send_read(&request, work.token(), Some(work.progress())), work.token()).await;
            drop(ending);
            let result = (feature.parse)(&replies?, &args)?;
            if after == ReadAfter::With
                && let Some(after) = feature.after
            {
                self.carry_out_after(context, &after(&result, context)).await;
            }
            Ok(IntentResult::Read { result })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ports::AppAction;
    use crate::testing::{Harness, Options, del_step, harness, intent, plan_feature, plan_intent, plan_of};
    use datardo_shared::feature::{AppStep, Danger, Decided, Plan, Step, Undo, ask, refuse, run};
    use datardo_shared::question::Question;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Mutex;

    fn name_question() -> Question {
        serde_json::from_value(json!({
            "title": "Rename", "button": "Rename", "fields": [{ "kind": "text", "key": "name", "label": "Name" }]
        }))
        .unwrap()
    }

    fn rename_plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
        let Some(name) = answers.get("name").and_then(Json::as_str) else {
            return Ok(ask(name_question()));
        };
        if name == "bad" {
            return Ok(refuse("test.rename/bad", "That name is bad."));
        }
        Ok(run(Plan {
            title: "Rename".into(),
            steps: vec![Step::App(AppStep {
                text: format!("save the name {name}"),
                on_failure: None,
                group: None,
                action: "test.save".into(),
                args: json!({ "name": name }),
            })],
            danger: Danger::None,
            touches: None,
            undo: Undo::Cannot { cannot: "Nothing to undo.".into() },
            publishes: false,
            after: vec![],
        }))
    }

    const RENAME: RunnableFeature =
        RunnableFeature::Operation(OperationFeature { id: "test.rename", plan: rename_plan });

    fn delete_key() -> Plan {
        plan_of(
            "Delete key",
            vec![del_step("orders:42")],
            Danger::Confirm { text: "Delete the key orders:42?".into(), button: "Delete".into() },
        )
    }

    /// The harness of the core's tests: `test.save` keeps what it saves; a confirmation is accepted when the
    /// questions are answered.
    fn core(answers: Option<Answers>, read_only: bool) -> (Harness, Arc<Mutex<Vec<Json>>>) {
        let saved = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&saved);
        let save: AppAction = Arc::new(move |args, _cancel, _progress| {
            kept.lock().unwrap().push(args);
            Box::pin(async { Ok(Json::Null) })
        });
        let test = harness(Options {
            features: vec![RENAME, plan_feature("test.delete-key")],
            confirmed: answers.is_some(),
            answers,
            read_only: Arc::new(move |_| read_only),
            app_actions: HashMap::from([("test.save".to_owned(), save)]),
            ..Options::default()
        });
        (test, saved)
    }

    fn named(name: &str) -> Option<Answers> {
        let mut answers = Answers::new();
        answers.insert("name".into(), json!(name));
        Some(answers)
    }

    mod the_core_of_the_runner {
        use super::*;

        #[tokio::test]
        async fn asks_then_runs_the_plan_the_answer_gives_and_writes_the_step_in_the_log() {
            let (test, saved) = core(named("orders"), false);
            let result = test.runner.start(intent("test.rename"), StartOptions::default()).await;
            assert_eq!(result, IntentResult::Done);
            assert_eq!(*saved.lock().unwrap(), vec![json!({ "name": "orders" })]);
            assert_eq!(test.log(), vec!["[test.rename] save the name orders", "[test.rename] done in 0 ms"]);
        }

        #[tokio::test]
        async fn ends_with_nothing_run_when_the_question_is_cancelled() {
            let (test, saved) = core(None, false);
            let result = test.runner.start(intent("test.rename"), StartOptions::default()).await;
            assert_eq!(result, IntentResult::Cancelled);
            assert!(saved.lock().unwrap().is_empty());
            assert!(test.state().runner.log.is_empty());
        }

        #[tokio::test]
        async fn gives_a_refusal_its_code() {
            let (test, _saved) = core(named("bad"), false);
            let result = test.runner.start(intent("test.rename"), StartOptions::default()).await;
            assert_eq!(
                result,
                IntentResult::Refused {
                    code: RefusalCode::from("test.rename/bad"),
                    message: "That name is bad.".into()
                }
            );
        }

        #[tokio::test]
        async fn refuses_a_write_on_a_read_only_connection_and_sends_nothing() {
            let (test, _saved) = core(Some(Answers::new()), true);
            let result =
                test.runner.start(plan_intent("test.delete-key", &delete_key()), StartOptions::default()).await;
            assert!(matches!(result, IntentResult::Refused { code, .. } if code == "runner.run/read-only"));
            assert_eq!(test.sent_count(), 0);
        }

        #[tokio::test]
        async fn sends_nothing_when_the_confirmation_is_cancelled() {
            let (test, _saved) = core(None, false);
            let result =
                test.runner.start(plan_intent("test.delete-key", &delete_key()), StartOptions::default()).await;
            assert_eq!(result, IntentResult::Cancelled);
            assert_eq!(test.sent_count(), 0);
        }
    }

    fn asking_plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
        let question: Question = serde_json::from_value(json!({
            "title": "Rename collection", "button": "Rename",
            "fields": [{ "kind": "text", "key": "name", "label": "New name", "default": "orders",
                         "rules": [{ "kind": "not-empty", "message": "The name can't be empty." }] }]
        }))?;
        Ok(match answers.get("name").and_then(Json::as_str) {
            Some(name) => run(plan_of("Rename", vec![del_step(name)], Danger::None)),
            None => ask(question),
        })
    }

    const ASKING: RunnableFeature =
        RunnableFeature::Operation(OperationFeature { id: "test.asking", plan: asking_plan });

    mod runner_ask {
        use super::*;

        #[tokio::test]
        async fn ends_the_feature_when_cancelled_nothing_is_run_nothing_is_said_the_log_has_no_line() {
            let test = harness(Options { features: vec![ASKING], answers: None, ..Options::default() });
            assert_eq!(
                test.runner.start(intent("test.asking"), StartOptions::default()).await,
                IntentResult::Cancelled
            );
            assert_eq!(test.sent_count(), 0);
            assert!(test.state().runner.notifications.is_empty());
            assert!(test.state().runner.log.is_empty());
        }

        #[tokio::test]
        async fn refuses_a_question_to_a_feature_started_by_a_tool_of_the_mcp_server() {
            let test = harness(Options { features: vec![ASKING], answers: named("x"), ..Options::default() });
            let result = test.runner.start(intent("test.asking"), StartOptions::by(StartedBy::Mcp)).await;
            assert!(matches!(result, IntentResult::Refused { code, .. } if code == "runner.ask/needs-a-person"));
            assert!(test.questions.lock().unwrap().is_empty());
            assert_eq!(test.sent_count(), 0);
        }
    }
}
