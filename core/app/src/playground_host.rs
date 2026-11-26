//! Ported from `src/main/playground/host.ts`
//! Ported from `src/main/playground/launcher.ts`
//!
//! The runs of the playgrounds in the core (`playground.run`, `playground.stop`, D51, T6): one at a time, each in a
//! process of its own (this Datardo started with `--playground`, [`PlaygroundProcess`]: none of the user's environment,
//! its error output thrown away), which is given the text and whose calls the host answers ([`answer`]). The run is
//! work in progress on the status line (`runner.progress`), whose **Cancel** stops it like **Stop**. When it ends,
//! fails or is stopped, the process is ended, what the run left open is closed ([`sessions`]), the result is shown,
//! and the Log has its lines under **Playground**.
//!
//! The runtime the process runs the script in (`src/main/playground/script*.ts`, `environment.ts`, `values.ts`) stays
//! TypeScript, bundled into `core/playground/runtime/runtime.js`; `process-entry.ts` is `datardo_playground::run_child`.

mod answer;
mod cursors;
mod drops;
mod publish;
mod run_context;
mod sessions;

use crate::connections::connection_name;
use crate::services::Services;
use crate::stores::lock;
use answer::answer_call;
use datardo_features::oplog::types::{Publishing, publishing_of};
use datardo_features::playground::results::ending::{RunEnd, RunEnding, ended_result, failed_line, start_line};
use datardo_features::playground::runtime::calls::PlaygroundCall;
use datardo_features::playground::sessions::book::CloseReason;
use datardo_features::playground::stop::{StoppedRun, stopped_result};
use datardo_features::playground::text::run as text_run;
use datardo_features::playground::writes::WriteConnection;
use datardo_playground::PlaygroundProcess;
use datardo_playground::{FromRun, RunStart, ToRun};
use datardo_runner::ports::StateHolder;
use datardo_runner::work::{RunningWork, WorkStart};
use datardo_runner::{Runner, Thrown};
use datardo_shared::ids::{ConnectionId, FeatureId, TabId};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::playgrounds::{PlaygroundRun, PlaygroundsEvent, RunError, RunResult, RunValue};
use datardo_shared::state::runner::{LogKind, RunnerEvent};
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use run_context::{CallError, RunContext};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

/// The source of the lines of a run in the Log.
pub(crate) const LOG_SOURCE: &str = "Playground";

/// What the step `run <title> on <connection> › <database>` gives the host (`playground.run`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RunArgs {
    /// The tab of the playground.
    pub tab: TabId,
    /// The title of the run.
    pub title: String,
    /// The connection.
    pub connection: ConnectionId,
    /// The database the text starts on.
    pub database: String,
    /// The line of the script the text starts on, from 1.
    pub first_line: u64,
    /// The text to run, as written: the process rewrites it.
    pub text: String,
    /// Whether the text holds a word of writing: the tree and the pages are read again after.
    pub writes: bool,
}

/// The run in progress: its work, and what says it has ended.
struct Running {
    work: Arc<RunningWork>,
    ended: watch::Receiver<bool>,
}

/// The runs of the playgrounds: one at a time.
#[derive(Default)]
pub struct PlaygroundHost {
    current: Mutex<Option<Running>>,
}

impl PlaygroundHost {
    /// Whether a run is in progress.
    #[must_use]
    pub fn is_running(&self) -> bool {
        lock(&self.current).as_ref().is_some_and(|running| !*running.ended.borrow())
    }

    /// Starts a run and returns once it has started; the run goes on as work in progress of its own.
    ///
    /// # Errors
    /// *A playground is already running.*, or Datardo is not ready yet.
    pub fn start(&self, services: &Arc<Services>, args: RunArgs) -> Result<(), Thrown> {
        let mut current = lock(&self.current);
        if current.as_ref().is_some_and(|running| !*running.ended.borrow()) {
            return Err(Thrown::message(text_run::RUNNING));
        }
        let runner = services.runner().ok_or_else(|| Thrown::message("Datardo is not ready yet."))?;
        let run = PlaygroundRun {
            tab: args.tab.clone(),
            title: args.title.clone(),
            connection: args.connection.clone(),
            connection_name: connection_name(services, &args.connection),
            database: args.database.clone(),
            started_at: services.now(),
            first_line: args.first_line,
            waiting_for_drop: None,
        };
        services.state.dispatch(AppEvent::Playgrounds(PlaygroundsEvent::RunStarted { run: run.clone() }));
        log(services, &run, LogKind::Info, start_line(&run.title, &run.connection_name, &run.database));
        let mut start = WorkStart::new("playground.run".into(), text_run::work(&run.title));
        start.connection = Some(run.connection.clone());
        let work = runner.work().begin(start);
        let (ended_sender, ended) = watch::channel(false);
        *current = Some(Running { work: Arc::clone(&work), ended });
        let services = Arc::clone(services);
        tokio::spawn(async move {
            let output = carry_out(&services, runner, &run, &args, &work).await;
            show(&services, &run, &args, &work, output);
            let _ = ended_sender.send(true);
        });
        Ok(())
    }

    /// Stops the run in progress, if any; returns once its result is shown.
    pub async fn stop(&self, _services: &Arc<Services>) {
        let running = lock(&self.current).as_ref().map(|running| (Arc::clone(&running.work), running.ended.clone()));
        if let Some((work, mut ended)) = running {
            if !work.cancel() {
                work.token().cancel();
            }
            let _ = ended.wait_for(|ended| *ended).await;
        }
    }

    /// Waits for the run in progress, if any, to end with its result shown.
    pub async fn wait(&self) {
        let ended = lock(&self.current).as_ref().map(|running| running.ended.clone());
        if let Some(mut ended) = ended {
            let _ = ended.wait_for(|ended| *ended).await;
        }
    }
}

fn log(services: &Services, run: &PlaygroundRun, kind: LogKind, text: String) {
    services.log_on(LOG_SOURCE, kind, text, Some(run.connection.to_string()));
}

/// The result of a run: the lines it printed, how it ended (`None` once stopped), and the notes of what was closed.
struct Output {
    lines: Vec<String>,
    end: Option<RunEnd>,
    notes: Vec<String>,
}

fn error_of(error: datardo_playground::RunError) -> RunError {
    RunError { message: error.message, line: error.line.map(u64::from) }
}

/// What a call was answered with, for the process: its value, or the error the script gets with the call's line.
fn answer_message(id: u64, line: Option<u64>, answered: Result<Json, CallError>) -> ToRun {
    match answered {
        Ok(value) => ToRun::Reply { id, value },
        Err(failed) => ToRun::Throw {
            id,
            error: datardo_playground::RunError {
                message: failed.message,
                line: line.and_then(|line| u32::try_from(line).ok()),
            },
            labels: (!failed.labels.is_empty()).then_some(failed.labels),
        },
    }
}

/// Answers one call, with its number and its line.
async fn answer_one(
    context: &RunContext,
    id: u64,
    call: PlaygroundCall,
) -> (u64, Option<u64>, Result<Json, CallError>) {
    let answered = answer_call(context, &call).await;
    (id, call.line, answered)
}

/// The connection of the run, as the check of `playground.writes` reads it.
fn write_connection(runner: &Runner, run: &PlaygroundRun) -> WriteConnection {
    let ports = runner.ports();
    WriteConnection {
        id: run.connection.clone(),
        name: run.connection_name.clone(),
        read_only: ports.connections.is_read_only(&run.connection),
        publishes: !matches!(publishing_of(&ports.state.get(), &run.connection), Publishing::None),
    }
}

/// Runs the process until its last message, the process gone, or the stop, answering its calls as they come; then
/// closes what the run left open.
async fn carry_out(
    services: &Services,
    runner: Arc<Runner>,
    run: &PlaygroundRun,
    args: &RunArgs,
    work: &RunningWork,
) -> Output {
    let mut lines = Vec::new();
    let token = work.token().clone();
    let connection = write_connection(&runner, run);
    let context = RunContext::new(Arc::clone(&runner), run.clone(), connection, token.clone());
    let start = RunStart {
        text: args.text.clone(),
        database: args.database.clone(),
        first_line: u32::try_from(args.first_line).unwrap_or(1),
    };
    let mut process = match PlaygroundProcess::start(&services.playground_program, start).await {
        Ok(process) => process,
        Err(error) => {
            let error = RunError { message: error.to_string(), line: None };
            let notes = sessions::close_run(&context, CloseReason::Error).await;
            return Output { lines, end: Some(RunEnd::Failed { error, database: run.database.clone() }), notes };
        }
    };
    let mut answers = FuturesUnordered::new();
    let (end, reason) = loop {
        tokio::select! {
            biased;
            () = token.cancelled() => break (None, CloseReason::Cancel),
            Some((id, line, answered)) = answers.next(), if !answers.is_empty() => {
                // A process that is gone ends the loop at its next message.
                let _ = process.send(&answer_message(id, line, answered)).await;
            }
            message = process.next() => match message {
                Ok(Some(FromRun::Call { id, call })) => match serde_json::from_value::<PlaygroundCall>(call) {
                    Ok(call) => answers.push(answer_one(&context, id, call)),
                    Err(error) => {
                        let failed = Err(CallError::new(error.to_string()));
                        let _ = process.send(&answer_message(id, None, failed)).await;
                    }
                },
                Ok(Some(FromRun::Print { line })) => {
                    log(services, run, LogKind::Info, line.clone());
                    lines.push(line);
                }
                Ok(Some(FromRun::Done { value, database })) => {
                    let value = serde_json::from_value(value).unwrap_or(RunValue::None);
                    break (Some(RunEnd::Done { value, database }), CloseReason::End);
                }
                Ok(Some(FromRun::Failed { error, database })) => {
                    break (Some(RunEnd::Failed { error: error_of(error), database }), CloseReason::Error);
                }
                Ok(Some(FromRun::Statements { .. })) => {}
                Ok(None) | Err(_) => break (Some(RunEnd::ProcessEnded), CloseReason::Error),
            },
        }
    };
    if !answers.is_empty() {
        // A drop that waits for its answer is closed, and nothing is sent.
        runner.ports().dialogs.dismiss(&FeatureId::from(drops::WRITES_FEATURE));
    }
    drop(answers);
    let _ = process.stop().await;
    let notes = sessions::close_run(&context, reason).await;
    Output { lines, end, notes }
}

/// Shows the result: the Log's last lines, the result in the playground, the work ended, the tree read again.
fn show(services: &Services, run: &PlaygroundRun, args: &RunArgs, work: &RunningWork, output: Output) {
    let ended_at = services.now();
    let notes = &output.notes;
    let result: RunResult = match &output.end {
        None => stopped_result(
            StoppedRun {
                title: run.title.clone(),
                connection_name: run.connection_name.clone(),
                database: run.database.clone(),
                duration_ms: (ended_at - run.started_at).max(0.0),
                output: output.lines.clone(),
            },
            notes,
        ),
        Some(end) => ended_result(&RunEnding { run, ended_at, output: &output.lines, notes, end }),
    };
    for note in result.output.iter().skip(output.lines.len()) {
        log(services, run, LogKind::Info, note.clone());
    }
    if let Some(failed) = failed_line(&result) {
        log(services, run, LogKind::Error, failed);
    }
    services.state.dispatch(AppEvent::Playgrounds(PlaygroundsEvent::RunEnded { tab: run.tab.clone(), result }));
    work.end(None);
    if args.writes {
        services
            .state
            .dispatch(AppEvent::Runner(RunnerEvent::RefreshAsked { connection: Some(run.connection.clone()) }));
    }
}
