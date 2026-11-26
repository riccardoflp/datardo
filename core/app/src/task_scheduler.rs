//! Ported from `src/main/task-scheduler.ts`
//!
//! The scheduler of the core (`task.run`, `task.missed`): it checks the tasks 3 seconds after Datardo starts and then
//! every 15 seconds, and starts a run for each task that is due (`task.due`), or what is done with a run that was
//! missed. One scheduler runs, so a task never runs twice for the same time. Its timers are tokio's, so that a test
//! drives them with a paused clock.

use crate::task_host::TaskHost;
use crate::task_runs::run_task;
use datardo_features::task::due::{DueFeature, due_tasks};
use datardo_runner::ports::CancellationToken;
use datardo_shared::state::tasks::RunTrigger;
use std::sync::Arc;
use std::time::Duration;

/// The first check after start (`task.run`).
pub const FIRST_CHECK: Duration = Duration::from_secs(3);

/// The time between two checks (`task.run`).
pub const CHECK_EVERY: Duration = Duration::from_secs(15);

/// One check: starts a run for each task due now, and waits for them (the tests wait; the scheduler does not).
pub async fn check(host: &Arc<TaskHost>) {
    let state = host.state.get();
    let due: Vec<_> = due_tasks(&state.tasks, host.now(), &host.zone)
        .into_iter()
        .filter(|each| !host.book.is_starting(each.task.as_str()))
        .collect();
    let runs = due.into_iter().map(|each| {
        let host = Arc::clone(host);
        async move {
            let trigger = if each.feature == DueFeature::Missed { RunTrigger::Missed } else { RunTrigger::Schedule };
            run_task(&host, each.task.as_str(), trigger).await
        }
    });
    futures_util::future::join_all(runs).await;
}

/// Checks the tasks at its times and starts what is due, until stopped.
pub struct Scheduler {
    stopped: CancellationToken,
}

impl Scheduler {
    /// Starts the checks: the first after 3 seconds. Must be called on the runtime of tokio.
    #[must_use]
    pub fn start(host: &Arc<TaskHost>) -> Self {
        let stopped = CancellationToken::new();
        let until = stopped.clone();
        let host = Arc::clone(host);
        tokio::spawn(async move {
            let mut wait = FIRST_CHECK;
            loop {
                tokio::select! {
                    () = until.cancelled() => return,
                    () = tokio::time::sleep(wait) => {}
                }
                // Not waited for: a long run does not delay the next check.
                let checking = Arc::clone(&host);
                tokio::spawn(async move { check(&checking).await });
                wait = CHECK_EVERY;
            }
        });
        Self { stopped }
    }

    /// Stops the checks; the runs in progress go on.
    pub fn stop(&self) {
        self.stopped.cancel();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::task_host::{RunBook, TaskSystem};
    use crate::task_store::TaskFiles;
    use datardo_runner::Runner;
    use datardo_runner::ports::{Clock, MemoryState, PortFuture, StateHolder};
    use datardo_shared::feature::Platform;
    use datardo_shared::ids::ConnectionId;
    use datardo_shared::state::tasks::{RunStatus, ScheduledTask, TaskState, TasksEvent};
    use datardo_shared::state::{AppEvent, initial_state};
    use datardo_shared::zone::LocalZone;
    use serde_json::json;

    /// 2 January 2026, 02:01 UTC: a minute after the daily run of 02:00.
    const NOW: f64 = 1_767_319_260_000.0;

    struct At;

    impl Clock for At {
        fn now(&self) -> f64 {
            NOW
        }
    }

    /// A core whose runner is not ready, with no connection.
    struct NotReady;

    impl TaskSystem for NotReady {
        fn runner(&self) -> Option<Arc<Runner>> {
            None
        }
        fn connect(&self, _connection: ConnectionId) -> PortFuture<'static, Option<String>> {
            Box::pin(async { None })
        }
        fn is_connected(&self, _connection: &ConnectionId) -> bool {
            false
        }
        fn is_hidden(&self) -> bool {
            false
        }
        fn notify_system(&self, _text: &str) {}
        fn default_folder(&self) -> String {
            String::new()
        }
    }

    struct NoFiles;

    impl TaskFiles for NoFiles {
        fn is_writable(&self) -> bool {
            true
        }
        fn save_tasks(&self, _tasks: &[ScheduledTask]) -> bool {
            true
        }
        fn save_state(&self, _id: &str, _state: &TaskState) {}
        fn delete_state(&self, _id: &str) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn host() -> Arc<TaskHost> {
        let task: ScheduledTask = serde_json::from_value(json!({
            "id": "t-1", "name": "Back up shop", "engine": "mongodb", "kind": "backup", "enabled": true,
            "connection": "c-gone", "database": "shop", "format": "archive", "folder": "/backups",
            "pattern": "{name}", "schedule": { "kind": "daily", "time": "02:00" }, "keep": 7,
            "runMissed": false, "notifySuccess": false, "since": 1_767_225_600_000_i64
        }))
        .unwrap();
        let state = MemoryState::new(initial_state());
        state.dispatch(AppEvent::Tasks(TasksEvent::TaskSaved { task }));
        Arc::new(TaskHost {
            state: Arc::new(state),
            files: Arc::new(NoFiles),
            clock: Arc::new(At),
            platform: Platform::Linux,
            zone: LocalZone::UTC,
            system: Arc::new(NotReady),
            engines: datardo_engines::Engines::new(),
            book: RunBook::new(),
        })
    }

    fn statuses(host: &TaskHost) -> Vec<RunStatus> {
        let state = host.state.get();
        state.tasks.states.get("t-1").map(|state| state.runs.iter().map(|run| run.status).collect()).unwrap_or_default()
    }

    mod the_scheduler {
        use super::*;

        #[tokio::test(start_paused = true)]
        async fn checks_three_seconds_after_start_and_runs_what_is_due() {
            let host = host();
            let scheduler = Scheduler::start(&host);
            tokio::time::sleep(Duration::from_millis(2_900)).await;
            assert!(statuses(&host).is_empty());
            tokio::time::sleep(Duration::from_millis(200)).await;
            for _ in 0..100 {
                if !statuses(&host).is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            // The run started, and failed because the runner was not ready: it is in the log.
            assert_eq!(statuses(&host), [RunStatus::Failed]);
            scheduler.stop();
        }

        #[tokio::test]
        async fn runs_a_task_due_and_logs_how_it_ended() {
            let host = host();
            check(&host).await;
            assert_eq!(statuses(&host), [RunStatus::Failed]);
            assert!(!host.book.is_starting("t-1"));
        }

        #[tokio::test]
        async fn leaves_alone_a_task_whose_run_is_being_started() {
            let host = host();
            assert!(host.book.begin_starting("t-1"));
            check(&host).await;
            assert!(statuses(&host).is_empty());
        }
    }
}
