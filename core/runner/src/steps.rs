//! The steps of a plan, one by one (`runner.run`): the guard again before each step that writes, two lines in the Log
//! for each, and what each step says happens when it fails (D31). Ported from `src/runner/steps.ts`.

use crate::fed::{FedTally, fed_group};
use crate::fed_record::FedRun;
use crate::log::LogEntry;
use crate::ports::{CancellationToken, PortFuture, Progress, RunnerPorts};
use crate::runtime::Runner;
use crate::thrown::Thrown;
use crate::work::RunningWork;
use datardo_features::runner::kill::carries_run_comment;
use datardo_features::runner::step_text::text_of_step;
use datardo_features::runner::text::{ALREADY_SENT, is_view, not_connected, read_only};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, EngineStep, OnFailure, Plan, Step};
use datardo_shared::feed::{FailedGroup, fed_step, is_fed_step};
use datardo_shared::ids::RefusalCode;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::runner::{LogKind, WorkChange};
use datardo_shared::text_units::js_number_text;
use datardo_shared::typed_reply::is_console_answer;
use std::collections::HashSet;
use std::sync::Arc;

/// A step refused by the guard: read-only, a view, not connected (R5.2); while the plan runs, the connection changed
/// since the plan was confirmed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct GuardRefusal {
    /// The refusal's code, written whole where it is raised.
    pub code: RefusalCode,
    /// What the user is shown.
    pub message: String,
}

impl GuardRefusal {
    /// The refusal as the error it was in TypeScript, for a step that fails where no refusal is expected (a step of
    /// `instead`).
    #[must_use]
    pub fn thrown(&self) -> Thrown {
        let mut fields = JsonObject::new();
        fields.insert("name".into(), Json::from("GuardRefusal"));
        fields.insert("message".into(), Json::from(self.message.clone()));
        fields.insert("code".into(), Json::from(self.code.as_str()));
        Thrown::Error(Json::Object(fields))
    }
}

/// Why a step stopped the plan: the guard refused it, or it failed.
#[derive(Clone, PartialEq, Debug)]
pub enum StepFailure {
    /// The guard refused it.
    Guard(GuardRefusal),
    /// It failed, or was cancelled.
    Thrown(Thrown),
}

impl StepFailure {
    /// The failure as the error it was in TypeScript.
    #[must_use]
    pub fn thrown(&self) -> Thrown {
        match self {
            Self::Guard(refusal) => refusal.thrown(),
            Self::Thrown(thrown) => thrown.clone(),
        }
    }
}

impl From<Thrown> for StepFailure {
    fn from(thrown: Thrown) -> Self {
        Self::Thrown(thrown)
    }
}

/// The step that stopped the plan, counted from 0, and why.
#[derive(Clone, PartialEq, Debug)]
pub struct FailedStep {
    /// Its index.
    pub index: usize,
    /// Why.
    pub failure: StepFailure,
}

/// How the steps of a plan ended.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct StepsOutcome {
    /// The step that stopped the plan.
    pub failed: Option<FailedStep>,
    /// The plan was cancelled after this many steps.
    pub cancelled_after: Option<usize>,
    /// What the step that was cancelled says of it, in place of how far the plan went.
    pub cancelled_said: Option<String>,
    /// The steps that failed while the plan went on: their texts.
    pub failed_on_the_way: Vec<String>,
    /// The groups that a failing step stopped while the plan went on, with its error, in their order.
    pub failed_groups: Vec<FailedGroup>,
}

/// How a step of the plan ended: its reply (`null` for none), or the error it failed with.
#[derive(Clone, PartialEq, Debug)]
pub enum StepEnded {
    /// It was done.
    Done(Json),
    /// It failed.
    Failed(Thrown),
}

/// What watches the steps of a plan as they run: the reads before a write and what it did, for redis-oplog.
pub trait StepObserver: Send + Sync {
    /// Before the step is sent; what it does is its own to handle, it never stops the plan.
    fn before<'a>(&'a self, step: &'a Step, index: usize) -> PortFuture<'a, ()>;

    /// Once the step ended, done or failed.
    fn after<'a>(&'a self, step: &'a Step, index: usize, ended: &'a StepEnded) -> PortFuture<'a, ()>;

    /// Before a batch of a fed step is sent, with the batch's request; nothing by default.
    fn before_batch<'a>(&'a self, _step: &'a EngineStep, _request: &'a MongoRequest) -> PortFuture<'a, ()> {
        Box::pin(async {})
    }

    /// Once a batch of a fed step was sent, with the batch's request and the `_id`s it inserted; nothing by default.
    fn after_batch<'a>(
        &'a self,
        _step: &'a EngineStep,
        _request: &'a MongoRequest,
        _inserted: &'a [Json],
    ) -> PortFuture<'a, ()> {
        Box::pin(async {})
    }
}

/// A plan being run: the runner, its context, its work in progress, what watches its steps, and what counts the
/// documents of its fed steps (a plan without fed steps has none).
pub(crate) struct Running<'a> {
    pub(crate) runner: &'a Runner,
    pub(crate) context: &'a Context,
    pub(crate) work: &'a Arc<RunningWork>,
    pub(crate) observer: Option<&'a dyn StepObserver>,
    pub(crate) fed: Option<&'a FedRun>,
}

/// The refusal the guard gives a step, or none: read-only, a view, not connected (R5.2).
#[must_use]
pub fn guard_step(ports: &RunnerPorts, step: &Step) -> Option<GuardRefusal> {
    let Step::Engine(step) = step else {
        return None;
    };
    if !step.writes {
        return None;
    }
    let connections = &ports.connections;
    let name = connections.name(&step.connection);
    if !connections.is_connected(&step.connection) {
        return Some(GuardRefusal {
            code: RefusalCode::from("runner.run/not-connected"),
            message: not_connected(&name),
        });
    }
    if connections.is_read_only(&step.connection) {
        return Some(GuardRefusal { code: RefusalCode::from("runner.run/read-only"), message: read_only(&name) });
    }
    if let EngineRequest::Mongodb(request) = &step.request
        && let Some(collection) = &request.collection
        && connections.is_view(&step.connection, &request.database, collection)
    {
        return Some(GuardRefusal { code: RefusalCode::from("runner.run/view"), message: is_view(collection) });
    }
    None
}

/// Whether a code an error gave is one of those `instead` names: numbers by their value, words as they are.
fn same_code(code: &Json, named: &Json) -> bool {
    match (code.as_f64(), named.as_f64()) {
        (Some(code), Some(named)) => (code - named).abs() < f64::EPSILON,
        _ => code == named,
    }
}

/// How a step that failed went on.
enum Handled {
    WentOn,
    Stopped,
}

impl Running<'_> {
    /// Runs the steps in order, as each says when it fails; a group that fails stops only itself.
    ///
    /// # Errors
    /// A step of `instead` that failed, which ends the plan as an error.
    pub(crate) async fn run_steps(&self, plan: &Plan) -> Result<StepsOutcome, Thrown> {
        let mut outcome = StepsOutcome::default();
        let mut failed_groups: HashSet<String> = HashSet::new();
        let mut ran: HashSet<usize> = HashSet::new();
        for (index, step) in plan.steps.iter().enumerate() {
            if self.work.is_cancelled() {
                outcome.cancelled_after = Some(index);
                return Ok(outcome);
            }
            if ran.contains(&index) || step.group().is_some_and(|group| failed_groups.contains(group)) {
                continue;
            }
            let Err(failure) = self.run_at(plan, index, &mut ran).await else {
                continue;
            };
            match failure {
                StepFailure::Thrown(Thrown::Cancelled { said }) => {
                    outcome.cancelled_after = Some(index);
                    outcome.cancelled_said = said;
                    return Ok(outcome);
                }
                StepFailure::Guard(_) => {
                    outcome.failed = Some(FailedStep { index, failure });
                    return Ok(outcome);
                }
                StepFailure::Thrown(error) => {
                    let handled = self.after_failure(step, &error).await?;
                    if matches!(handled, Handled::Stopped) && step.group().is_none() {
                        outcome.failed = Some(FailedStep { index, failure: StepFailure::Thrown(error) });
                        return Ok(outcome);
                    }
                    outcome.failed_on_the_way.push(text_of_step(step, Some(&self.context.target)));
                    if let (Handled::Stopped, Some(group)) = (handled, step.group()) {
                        failed_groups.insert(group.to_owned());
                        outcome.failed_groups.push(FailedGroup { group: group.to_owned(), error: error.text() });
                    }
                }
            }
        }
        Ok(outcome)
    }

    /// Runs one step, or the fed steps that are read with it; adds the indexes it ran to `ran`.
    async fn run_at(&self, plan: &Plan, index: usize, ran: &mut HashSet<usize>) -> Result<(), StepFailure> {
        let Some(step) = plan.steps.get(index) else {
            return Ok(());
        };
        if is_fed_step(step) {
            let group = fed_group(&plan.steps, index);
            ran.extend(group.iter().copied());
            return self.run_fed_steps(plan, &group).await.map_err(StepFailure::Thrown);
        }
        ran.insert(index);
        let total = plan.steps.len();
        #[allow(clippy::cast_precision_loss)]
        self.work.change(WorkChange {
            done: Some(index as f64),
            total: Some(total as f64),
            unit: Some("steps".to_owned()),
            ..WorkChange::default()
        });
        self.observed(step, index, total == 1).await
    }

    /// Runs fed steps together, each between what its observer does before and after it.
    async fn run_fed_steps(&self, plan: &Plan, indexes: &[usize]) -> Result<(), Thrown> {
        let own;
        let (tally, replaced) = match self.fed {
            Some(fed) => (&fed.tally, fed.replaced.as_slice()),
            None => {
                own = FedTally::new(self.runner.now());
                (&own, &[][..])
            }
        };
        if let Some(observer) = self.observer {
            for index in indexes {
                if let Some(step) = plan.steps.get(*index) {
                    observer.before(step, *index).await;
                }
            }
        }
        let fed = self.run_fed(&plan.steps, indexes, tally, replaced).await.and_then(|()| whole(plan, indexes, tally));
        if let Some(observer) = self.observer {
            let ended = match &fed {
                Ok(()) => StepEnded::Done(Json::Null),
                Err(error) => StepEnded::Failed(error.clone()),
            };
            for index in indexes {
                if let Some(step) = plan.steps.get(*index) {
                    observer.after(step, *index, &ended).await;
                }
            }
        }
        fed
    }

    /// Runs a step between what its observer does before and after it.
    async fn observed(&self, step: &Step, index: usize, only_step: bool) -> Result<(), StepFailure> {
        if let Some(observer) = self.observer {
            observer.before(step, index).await;
        }
        let sent = self.run_step(step, only_step).await;
        if let Some(observer) = self.observer {
            let ended = match &sent {
                Ok(reply) => StepEnded::Done(reply.clone()),
                Err(StepFailure::Thrown(error)) => StepEnded::Failed(error.clone()),
                Err(StepFailure::Guard(refusal)) => StepEnded::Failed(refusal.thrown()),
            };
            observer.after(step, index, &ended).await;
        }
        sent.map(|_| ())
    }

    async fn after_failure(&self, step: &Step, error: &Thrown) -> Result<Handled, Thrown> {
        match step.on_failure() {
            None | Some(OnFailure::Stop) => Ok(Handled::Stopped),
            Some(OnFailure::GoOn) => Ok(Handled::WentOn),
            Some(OnFailure::Instead { steps, codes }) => {
                if let Some(codes) = codes {
                    let named = error.code().is_some_and(|code| codes.iter().any(|each| same_code(code, each)));
                    if !named {
                        return Ok(Handled::Stopped);
                    }
                }
                for other in steps {
                    self.run_step(other, false).await.map_err(|failure| match failure {
                        StepFailure::Guard(refusal) => refusal.thrown(),
                        StepFailure::Thrown(thrown) => thrown,
                    })?;
                }
                Ok(Handled::WentOn)
            }
        }
    }

    /// Runs one step, after the guard asks again for a step that writes (R5.2), with its two lines in the Log.
    async fn run_step(&self, step: &Step, only_step: bool) -> Result<Json, StepFailure> {
        let runner = self.runner;
        if let Some(refused) = guard_step(runner.ports(), step) {
            return Err(StepFailure::Guard(refused));
        }
        let connection = match step {
            Step::Engine(step) => Some(runner.connection_name(&step.connection)),
            _ => None,
        };
        let feature = self.context.feature.as_str();
        runner.log(vec![
            LogEntry::new(feature, LogKind::Step, text_of_step(step, Some(&self.context.target)))
                .on(connection.clone()),
        ]);
        // A file or an app step that takes long (a download, an upload) reads the token itself, and stays
        // cancellable; so does a pipeline that writes, whose operations a cancel kills on the server, and whose
        // output MongoDB puts in place only at its end (`runner.cancel`).
        if only_step && matches!(step, Step::Engine(engine) if !carries_run_comment(&engine.request)) {
            self.work.change(WorkChange { cannot_cancel: Some(ALREADY_SENT.to_owned()), ..WorkChange::default() });
        }
        let started = runner.now();
        match carry_out(runner, step, self.work.token(), self.work.progress()).await {
            Ok(reply) => {
                let text = outcome_text(&reply, runner.now() - started);
                runner.log(vec![LogEntry::new(feature, LogKind::Outcome, text).on(connection)]);
                Ok(reply)
            }
            Err(error) => {
                let text = format!("failed: {}", error.text());
                runner.log(vec![LogEntry::new(feature, LogKind::Error, text).on(connection)]);
                Err(StepFailure::Thrown(error))
            }
        }
    }
}

/// A fed step that must be whole fails when a document was refused for another reason than its `_id`, with the
/// error of the first; so that what follows it in its group runs only when every document was written.
fn whole(plan: &Plan, indexes: &[usize], tally: &FedTally) -> Result<(), Thrown> {
    for index in indexes {
        let Some((step, feed)) = plan.steps.get(*index).and_then(fed_step) else {
            continue;
        };
        let counts = tally.counts_of(*index, step);
        if feed.whole && counts.failed > 0 {
            let first = counts.first_other_error.unwrap_or_default();
            let failed = js_number_text(counts.failed as f64);
            return Err(Thrown::message(format!("{failed} documents were not written: {first}")));
        }
    }
    Ok(())
}

/// `done in 12 ms`, or `3 changed in 12 ms` when the reply says how many; for a command of the console answered with
/// an error, which is its reply and not a failure, `error in 12 ms: WRONGTYPE`, its code alone (`console.run`): a
/// reply of the console is never written in the Log (D51).
fn outcome_text(reply: &Json, milliseconds: f64) -> String {
    let time = format!("in {} ms", js_number_text(milliseconds));
    if is_console_answer(reply)
        && let Some(answer) = reply.get("reply")
        && answer.get("kind").and_then(Json::as_str) == Some("error")
    {
        let message = answer.get("message").and_then(Json::as_str).unwrap_or_default();
        return format!("error {time}: {}", message.split(' ').next().unwrap_or_default());
    }
    match changed_count(reply) {
        Some(count) => format!("{} changed {time}", js_number_text(count)),
        None => format!("done {time}"),
    }
}

/// How many documents or keys a reply says were changed: a Redis integer, or the counts of a MongoDB result.
#[must_use]
pub fn changed_count(reply: &Json) -> Option<f64> {
    if let Some(number) = reply.as_f64() {
        return (number.fract() == 0.0).then_some(number);
    }
    let record = reply.as_object()?;
    let counts: Vec<f64> = ["insertedCount", "modifiedCount", "deletedCount", "upsertedCount"]
        .iter()
        .filter_map(|name| record.get(*name).and_then(Json::as_f64))
        .collect();
    if counts.is_empty() { None } else { Some(counts.iter().sum()) }
}

async fn carry_out(
    runner: &Runner,
    step: &Step,
    cancel: &CancellationToken,
    progress: Progress,
) -> Result<Json, Thrown> {
    let ports = runner.ports();
    match step {
        Step::Engine(step) => Ok(ports.engines.send(&step.connection_request(), cancel).await?.to_json()),
        Step::File(step) => {
            ports.files.write(step, cancel, progress).await?;
            Ok(Json::Null)
        }
        Step::App(step) => {
            let Some(action) = ports.app_actions.get(&step.action) else {
                return Err(Thrown::message(format!("Datardo has no action named {}.", step.action)));
            };
            action(step.args.clone(), cancel.clone(), Some(progress)).await
        }
    }
}
