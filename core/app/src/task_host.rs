//! Ported from `src/main/task-host.ts`
//!
//! What the scheduled tasks need in the core, given once at start: the state, their files, the time and its zone, the
//! runner, the connections' clients, and the window's part (whether it is hidden in the tray, the system's
//! notifications). Tests give their own: no part of the tasks' work reads the window or the clock except through it.
//! And the book of the runs in progress, which only the core keeps: what each run may be cancelled with, and what its
//! writer reported.

use crate::stores::lock;
use crate::task_store::TaskFiles;
use datardo_engines::Engines;
use datardo_runner::Runner;
use datardo_runner::ports::{CancellationToken, Clock, PortFuture, StateHolder};
use datardo_shared::feature::Platform;
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::AppEvent;
use datardo_shared::state::tasks::{ScheduledTask, TaskState, TasksEvent, empty_task_state, task_id};
use datardo_shared::zone::LocalZone;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// What the tasks ask of the rest of the core: the runner, the connections, and the window.
pub trait TaskSystem: Send + Sync {
    /// The runner, once it is made.
    fn runner(&self) -> Option<Arc<Runner>>;

    /// Connects a saved connection that is not connected, as opening it would, asking nothing
    /// (`connection.connect`); the error when it cannot be reached.
    fn connect(&self, connection: ConnectionId) -> PortFuture<'static, Option<String>>;

    /// Whether a connection is connected now.
    fn is_connected(&self, connection: &ConnectionId) -> bool;

    /// Whether the window is hidden in the tray.
    fn is_hidden(&self) -> bool;

    /// A notification of the system, whose click shows the window.
    fn notify_system(&self, text: &str);

    /// The folder of a new task: that of the last backup made by hand, else the home folder.
    fn default_folder(&self) -> String;
}

/// Everything the tasks' work uses.
pub struct TaskHost {
    /// The app's state.
    pub state: Arc<dyn StateHolder>,
    /// The files of the tasks.
    pub files: Arc<dyn TaskFiles>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// The system Datardo runs on.
    pub platform: Platform,
    /// The local time zone the schedules are in.
    pub zone: LocalZone,
    /// The rest of the core.
    pub system: Arc<dyn TaskSystem>,
    /// The connections' clients, which the writers read the documents with.
    pub engines: Arc<Engines>,
    /// The runs in progress.
    pub book: RunBook,
}

impl TaskHost {
    /// The time now.
    #[must_use]
    pub fn now(&self) -> f64 {
        self.clock.now()
    }
}

/// What the writer of a successful run reported.
#[derive(Clone, PartialEq, Debug)]
pub struct WrittenOutput {
    /// The documents written.
    pub documents: f64,
    /// The collections written, for a backup.
    pub collections: Option<f64>,
    /// The bytes of the output.
    pub size: f64,
    /// What else to know: the collections left out.
    pub note: Option<String>,
}

/// One run in progress, as the core keeps it.
struct BookEntry {
    cancel: CancellationToken,
    written: Option<WrittenOutput>,
    error: Option<String>,
    recorded: bool,
    started: bool,
    delete_errors: Vec<(String, String)>,
}

/// The runs in progress, and the tasks whose run is being started (connected, looked up on disk).
#[derive(Default)]
pub struct RunBook {
    entries: Mutex<HashMap<String, BookEntry>>,
    starting: Mutex<HashSet<String>>,
}

impl RunBook {
    /// No run yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn with<R>(&self, task: &str, read: impl FnOnce(&mut BookEntry) -> R) -> Option<R> {
        lock(&self.entries).get_mut(task).map(read)
    }

    /// Marks a task as starting a run; false when one is already starting.
    pub fn begin_starting(&self, task: &str) -> bool {
        lock(&self.starting).insert(task.to_owned())
    }

    /// The run is started, or did not start.
    pub fn end_starting(&self, task: &str) {
        lock(&self.starting).remove(task);
    }

    /// Whether a run of the task is being started.
    #[must_use]
    pub fn is_starting(&self, task: &str) -> bool {
        lock(&self.starting).contains(task)
    }

    /// A run begins: what cancels it, and what its writer reports.
    pub fn begin(&self, task: &str) {
        lock(&self.entries).insert(
            task.to_owned(),
            BookEntry {
                cancel: CancellationToken::new(),
                written: None,
                error: None,
                recorded: false,
                started: false,
                delete_errors: Vec::new(),
            },
        );
    }

    /// Whether a run of the task has begun and not ended.
    #[must_use]
    pub fn has(&self, task: &str) -> bool {
        lock(&self.entries).contains_key(task)
    }

    /// What `task.cancel` cancels; none when the task does not run.
    #[must_use]
    pub fn signal(&self, task: &str) -> Option<CancellationToken> {
        self.with(task, |entry| entry.cancel.clone())
    }

    /// Stops the run of the task (`task.cancel`).
    pub fn cancel(&self, task: &str) {
        self.with(task, |entry| entry.cancel.cancel());
    }

    /// Its step `task.start-run` ran: the state records it in progress.
    pub fn mark_started(&self, task: &str) {
        self.with(task, |entry| entry.started = true);
    }

    /// Whether the state records the run in progress.
    #[must_use]
    pub fn is_started(&self, task: &str) -> bool {
        self.with(task, |entry| entry.started).unwrap_or(false)
    }

    /// The writer wrote the output.
    pub fn wrote(&self, task: &str, written: WrittenOutput) {
        self.with(task, |entry| entry.written = Some(written));
    }

    /// What the writer wrote, once it did.
    #[must_use]
    pub fn written(&self, task: &str) -> Option<WrittenOutput> {
        self.with(task, |entry| entry.written.clone()).flatten()
    }

    /// The writer failed, with the message of the run's log.
    pub fn failed(&self, task: &str, error: String) {
        self.with(task, |entry| entry.error = Some(error));
    }

    /// Why the writer failed, when it did.
    #[must_use]
    pub fn error(&self, task: &str) -> Option<String> {
        self.with(task, |entry| entry.error.clone()).flatten()
    }

    /// The run is in the log.
    pub fn recorded(&self, task: &str) {
        self.with(task, |entry| entry.recorded = true);
    }

    /// Whether the run is in the log already.
    #[must_use]
    pub fn is_recorded(&self, task: &str) -> bool {
        self.with(task, |entry| entry.recorded).unwrap_or(false)
    }

    /// Retention could not delete a path.
    pub fn could_not_delete(&self, task: &str, path: &str, error: String) {
        self.with(task, |entry| match entry.delete_errors.iter_mut().find(|(each, _)| each == path) {
            Some(known) => known.1 = error,
            None => entry.delete_errors.push((path.to_owned(), error)),
        });
    }

    /// The paths retention could not delete, with why, in the order they failed.
    #[must_use]
    pub fn delete_errors(&self, task: &str) -> Vec<(String, String)> {
        self.with(task, |entry| entry.delete_errors.clone()).unwrap_or_default()
    }

    /// The run is over: nothing more is kept of it.
    pub fn end(&self, task: &str) {
        lock(&self.entries).remove(task);
    }
}

/// The task of an id, as the app's state has it now.
#[must_use]
pub fn task_now(host: &TaskHost, id: &str) -> Option<ScheduledTask> {
    host.state.get().tasks.tasks.iter().find(|each| each.id.as_str() == id).cloned()
}

/// The state of a task now.
#[must_use]
pub fn task_state_now(host: &TaskHost, id: &str) -> TaskState {
    host.state.get().tasks.states.get(id).cloned().unwrap_or_else(empty_task_state)
}

/// Changes the state of a task that still exists: in the app's state, then in its file.
pub fn change_task_state(host: &TaskHost, id: &str, change: impl FnOnce(&TaskState) -> TaskState) {
    if task_now(host, id).is_none() {
        return;
    }
    let next = change(&task_state_now(host, id));
    host.files.save_state(id, &next);
    host.state.dispatch(AppEvent::Tasks(TasksEvent::StateChanged { task: task_id(id), state: next }));
}

#[cfg(test)]
mod tests {
    use super::*;

    mod run_book {
        use super::*;

        #[test]
        fn starts_a_run_of_a_task_once_at_a_time() {
            let book = RunBook::new();
            assert!(book.begin_starting("t-1"));
            assert!(!book.begin_starting("t-1"));
            assert!(book.is_starting("t-1"));
            book.end_starting("t-1");
            assert!(!book.is_starting("t-1"));
        }

        #[test]
        fn keeps_what_a_run_reported_until_it_ends() {
            let book = RunBook::new();
            book.wrote("t-1", WrittenOutput { documents: 1.0, collections: None, size: 2.0, note: None });
            assert_eq!(book.written("t-1"), None, "nothing is kept of a run that has not begun");
            book.begin("t-1");
            book.mark_started("t-1");
            book.failed("t-1", "no disk".to_owned());
            book.could_not_delete("t-1", "/a", "busy".to_owned());
            book.could_not_delete("t-1", "/b", "gone".to_owned());
            book.could_not_delete("t-1", "/a", "still busy".to_owned());
            assert!(book.is_started("t-1"));
            assert_eq!(book.error("t-1").as_deref(), Some("no disk"));
            assert_eq!(
                book.delete_errors("t-1"),
                vec![("/a".to_owned(), "still busy".to_owned()), ("/b".to_owned(), "gone".to_owned())]
            );
            let signal = book.signal("t-1").unwrap_or_default();
            book.cancel("t-1");
            assert!(signal.is_cancelled());
            book.end("t-1");
            assert!(!book.has("t-1"));
            assert!(!book.is_started("t-1"));
        }
    }
}
