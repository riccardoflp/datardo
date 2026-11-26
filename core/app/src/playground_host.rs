//! The runs of the playgrounds in the core (`playground.run`, `playground.stop`, D51, T6): one at a time, each in a
//! process of its own (this Datardo started with `--playground`), which is given the text and whose messages the host
//! reads. The run is work in progress on the status line (`runner.progress`), whose **Cancel** stops it like **Stop**.
//! When it ends, fails or is stopped, the process is ended, the result is shown, and the Log has its lines under
//! **Playground**. Ported from `src/main/playground/host.ts`.
//!
//! The calls of the script to the database (`src/main/playground/answer.ts`, the sessions and the cursors) are not yet
//! ported: each is answered with the error *Not yet ported: playground calls*.

use crate::connections::connection_name;
use crate::services::Services;
use crate::stores::lock;
use datardo_features::playground::results::ending::{RunEnd, RunEnding, ended_result, failed_line, start_line};
use datardo_features::playground::stop::{StoppedRun, stopped_result};
use datardo_features::playground::text::run as text_run;
use datardo_playground::PlaygroundProcess;
use datardo_playground::{FromRun, RunStart, ToRun};
use datardo_runner::Thrown;
use datardo_runner::ports::StateHolder;
use datardo_runner::work::{RunningWork, WorkStart};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::state::AppEvent;
use datardo_shared::state::playgrounds::{PlaygroundRun, PlaygroundsEvent, RunError, RunResult};
use datardo_shared::state::runner::{LogKind, RunnerEvent};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

/// The source of the lines of a run in the Log.
const LOG_SOURCE: &str = "Playground";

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
            let output = carry_out(&services, &run, &args, &work).await;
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
}

fn log(services: &Services, run: &PlaygroundRun, kind: LogKind, text: String) {
    services.log_on(LOG_SOURCE, kind, text, Some(run.connection.to_string()));
}

/// The result of a run, with the lines it printed.
struct Output {
    lines: Vec<String>,
    end: Option<RunEnd>,
}

fn error_of(error: datardo_playground::RunError) -> RunError {
    RunError { message: error.message, line: error.line.map(u64::from) }
}

/// Runs the process until its last message, the process gone, or the stop; `end` is `None` once stopped.
async fn carry_out(services: &Services, run: &PlaygroundRun, args: &RunArgs, work: &RunningWork) -> Output {
    let mut lines = Vec::new();
    let start = RunStart {
        text: args.text.clone(),
        database: args.database.clone(),
        first_line: u32::try_from(args.first_line).unwrap_or(1),
    };
    let mut process = match PlaygroundProcess::start(&services.playground_program, start).await {
        Ok(process) => process,
        Err(error) => {
            let error = RunError { message: error.to_string(), line: None };
            return Output { lines, end: Some(RunEnd::Failed { error, database: run.database.clone() }) };
        }
    };
    let token = work.token().clone();
    let end = loop {
        let message = tokio::select! {
            () = token.cancelled() => break None,
            message = process.next() => message,
        };
        match message {
            Ok(Some(FromRun::Call { id, .. })) => {
                let error =
                    datardo_playground::RunError { message: "Not yet ported: playground calls".to_owned(), line: None };
                // A process that is gone ends the loop at its next message.
                let _ = process.send(&ToRun::Throw { id, error, labels: None }).await;
            }
            Ok(Some(FromRun::Print { line })) => {
                log(services, run, LogKind::Info, line.clone());
                lines.push(line);
            }
            Ok(Some(FromRun::Done { value, database })) => {
                let value = serde_json::from_value(value).unwrap_or(datardo_shared::state::playgrounds::RunValue::None);
                break Some(RunEnd::Done { value, database });
            }
            Ok(Some(FromRun::Failed { error, database })) => {
                break Some(RunEnd::Failed { error: error_of(error), database });
            }
            Ok(Some(FromRun::Statements { .. })) => {}
            Ok(None) | Err(_) => break Some(RunEnd::ProcessEnded),
        }
    };
    let _ = process.stop().await;
    Output { lines, end }
}

/// Shows the result: the Log's last lines, the result in the playground, the work ended, the tree read again.
fn show(services: &Services, run: &PlaygroundRun, args: &RunArgs, work: &RunningWork, output: Output) {
    let ended_at = services.now();
    // The sessions and transactions of the run are not yet ported: nothing is left open to close.
    let notes: Vec<String> = Vec::new();
    let result: RunResult = match &output.end {
        None => stopped_result(
            StoppedRun {
                title: run.title.clone(),
                connection_name: run.connection_name.clone(),
                database: run.database.clone(),
                duration_ms: (ended_at - run.started_at).max(0.0),
                output: output.lines.clone(),
            },
            &notes,
        ),
        Some(end) => ended_result(&RunEnding { run, ended_at, output: &output.lines, notes: &notes, end }),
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
