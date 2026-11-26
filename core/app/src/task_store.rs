//! Ported from `src/main/task-store.ts`
//!
//! The stored files of the scheduled tasks in the core (data.md): `tasks/tasks.json`, the tasks, and `tasks/<id>.json`,
//! the state of each, all at version 1, each written whole a moment after its last change and at quit. A tasks file
//! that was set aside, or a task this version cannot read, loses no other task (RS4); a file of a newer Datardo is
//! never written.
//!
//! The stored shapes (`datardo_storage::tasks`) are those of the state (`datardo_shared::state::tasks`), which storage
//! may not import: one is turned into the other through their JSON, as TypeScript cast one to the other.

use crate::stores::{Flushable, Kept, lock};
use datardo_shared::state::tasks::{ScheduledTask, TaskState, empty_task_state};
use datardo_storage::Found;
use datardo_storage::tasks::{
    StoredTask, StoredTaskState, TaskStateKind, TasksFileKind, delete_task_state, task_state_file, with_tasks,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// What says that a file of the tasks could not be written.
pub type TaskWriteFailed = Arc<dyn Fn(&io::Error) + Send + Sync>;

/// What the tasks and their states were found as at start.
#[derive(Debug)]
pub struct LoadedTasks {
    /// How `tasks/tasks.json` was found.
    pub found: io::Result<Found>,
    /// The tasks, in their order.
    pub tasks: Vec<ScheduledTask>,
    /// The state of each, by id.
    pub states: Vec<(String, TaskState)>,
}

/// Where the runs and the page save the tasks and their states.
pub trait TaskFiles: Send + Sync {
    /// Whether the tasks can be saved: not to a file of a newer version.
    fn is_writable(&self) -> bool;

    /// Saves the tasks, in their order; false when the file may not be written.
    fn save_tasks(&self, tasks: &[ScheduledTask]) -> bool;

    /// Saves the state of a task.
    fn save_state(&self, id: &str, state: &TaskState);

    /// Deletes the state of a deleted task, once what waited to be written of it is written.
    ///
    /// # Errors
    /// The system's.
    fn delete_state(&self, id: &str) -> io::Result<()>;
}

/// One value as another whose JSON is the same.
fn converted<From: Serialize, To: DeserializeOwned>(value: &From) -> Option<To> {
    serde_json::to_value(value).ok().and_then(|json| serde_json::from_value(json).ok())
}

/// The files of the tasks in a data folder.
pub struct TaskStore {
    folder: PathBuf,
    tasks: Kept<TasksFileKind>,
    states: Mutex<HashMap<String, Arc<Kept<TaskStateKind>>>>,
    on_failure: TaskWriteFailed,
}

impl TaskStore {
    /// Opens nothing yet: [`TaskStore::load`] reads the files.
    #[must_use]
    pub fn new(folder: &Path, on_failure: TaskWriteFailed) -> Self {
        let said = Arc::clone(&on_failure);
        Self {
            folder: folder.to_path_buf(),
            tasks: Kept::new(folder, TasksFileKind, Box::new(move |error| said(error))),
            states: Mutex::new(HashMap::new()),
            on_failure,
        }
    }

    /// Reads the tasks, then the state of each task this version can read.
    pub fn load(&self) -> LoadedTasks {
        let found = self.tasks.load();
        let tasks: Vec<ScheduledTask> = self.tasks.read(|file| file.tasks.iter().filter_map(converted).collect());
        let states =
            tasks.iter().map(|task| (task.id.as_str().to_owned(), self.load_state(task.id.as_str()))).collect();
        LoadedTasks { found, tasks, states }
    }

    /// The state of one task; a task whose id cannot name a file (written by hand) starts with an empty one, kept in
    /// memory and never written.
    fn load_state(&self, id: &str) -> TaskState {
        let Some(store) = self.state_store(id) else {
            return empty_task_state();
        };
        // A file that cannot be read starts the task with an empty state, as a missing one does.
        let _ = store.load();
        store.read(converted).unwrap_or_else(empty_task_state)
    }

    fn state_store(&self, id: &str) -> Option<Arc<Kept<TaskStateKind>>> {
        let mut states = lock(&self.states);
        if let Some(store) = states.get(id) {
            return Some(Arc::clone(store));
        }
        let kind = task_state_file(id).ok()?;
        let said = Arc::clone(&self.on_failure);
        let store = Arc::new(Kept::new(&self.folder, kind, Box::new(move |error| said(error))));
        states.insert(id.to_owned(), Arc::clone(&store));
        Some(store)
    }

    fn all_states(&self) -> Vec<Arc<Kept<TaskStateKind>>> {
        lock(&self.states).values().cloned().collect()
    }
}

impl TaskFiles for TaskStore {
    fn is_writable(&self) -> bool {
        self.tasks.is_writable()
    }

    /// Saves the tasks, keeping what this version does not know of each.
    fn save_tasks(&self, tasks: &[ScheduledTask]) -> bool {
        let stored: Option<Vec<StoredTask>> = tasks.iter().map(converted).collect();
        let Some(stored) = stored else { return false };
        self.tasks.change(|file| with_tasks(file, stored))
    }

    fn save_state(&self, id: &str, state: &TaskState) {
        if let (Some(store), Some(stored)) = (self.state_store(id), converted::<_, StoredTaskState>(state)) {
            store.set(stored);
        }
    }

    fn delete_state(&self, id: &str) -> io::Result<()> {
        let store = lock(&self.states).remove(id);
        if let Some(store) = store {
            store.flush()?;
        }
        delete_task_state(&self.folder, id)
    }
}

impl Flushable for TaskStore {
    fn write_if_due(&self, now: Instant) -> io::Result<()> {
        let mut first = self.tasks.write_if_due(now).err();
        for store in self.all_states() {
            if let Err(error) = store.write_if_due(now) {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }

    fn flush(&self) -> io::Result<()> {
        let mut first = self.tasks.flush().err();
        for store in self.all_states() {
            if let Err(error) = store.flush() {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }

    fn failed(&self, error: &io::Error) {
        (self.on_failure)(error);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    fn task(id: &str) -> ScheduledTask {
        serde_json::from_value(json!({
            "id": id, "name": "Back up shop", "engine": "mongodb", "kind": "backup", "enabled": true,
            "connection": "c-local", "database": "shop", "format": "archive", "folder": "/backups",
            "pattern": "{name}_{date}_{time}", "schedule": { "kind": "daily", "time": "02:00" }, "keep": 7,
            "runMissed": false, "notifySuccess": false, "since": 1_767_222_000_000_i64
        }))
        .unwrap()
    }

    fn store(folder: &Path) -> TaskStore {
        TaskStore::new(folder, Arc::new(|_| {}))
    }

    mod the_task_store {
        use super::*;

        #[test]
        fn writes_the_tasks_and_their_states_and_reads_them_back() {
            let folder = tempfile::tempdir().unwrap();
            let first = store(folder.path());
            assert!(first.load().tasks.is_empty());
            assert!(first.save_tasks(&[task("t-1")]));
            let state: TaskState = serde_json::from_value(json!({
                "lastSlot": 1_767_315_600_000_i64, "outputs": [],
                "runs": [{ "start": 1, "end": 2, "trigger": "manual", "status": "failed", "error": "no" }]
            }))
            .unwrap();
            first.save_state("t-1", &state);
            first.flush().unwrap();
            let written: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(folder.path().join("tasks/t-1.json")).unwrap()).unwrap();
            assert_eq!(written["version"], json!(1));
            assert_eq!(written["lastSlot"], json!(1_767_315_600_000_i64));
            let again = store(folder.path()).load();
            assert_eq!(again.tasks, vec![task("t-1")]);
            assert_eq!(again.states, vec![("t-1".to_owned(), state)]);
        }

        #[test]
        fn keeps_what_this_version_does_not_know_of_a_task() {
            let folder = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(folder.path().join("tasks")).unwrap();
            let mut stored = serde_json::to_value(task("t-1")).unwrap();
            stored["later"] = json!("kept");
            let file = json!({ "version": 1, "tasks": [stored, { "id": "broken" }] });
            std::fs::write(folder.path().join("tasks/tasks.json"), file.to_string()).unwrap();
            let kept = store(folder.path());
            assert_eq!(kept.load().tasks.len(), 1);
            let mut renamed = task("t-1");
            renamed.name = "Renamed".to_owned();
            assert!(kept.save_tasks(&[renamed]));
            kept.flush().unwrap();
            let written: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(folder.path().join("tasks/tasks.json")).unwrap())
                    .unwrap();
            assert_eq!(written["tasks"][0]["name"], json!("Renamed"));
            assert_eq!(written["tasks"][0]["later"], json!("kept"));
            assert_eq!(written["tasks"][1], json!({ "id": "broken" }));
        }

        #[test]
        fn deletes_the_state_of_a_task_after_writing_what_waited() {
            let folder = tempfile::tempdir().unwrap();
            let kept = store(folder.path());
            kept.load();
            kept.save_state("t-1", &empty_task_state());
            kept.delete_state("t-1").unwrap();
            assert!(!folder.path().join("tasks/t-1.json").exists());
            kept.flush().unwrap();
            assert!(!folder.path().join("tasks/t-1.json").exists());
        }

        #[test]
        fn never_writes_the_state_of_a_task_whose_id_names_no_file() {
            let folder = tempfile::tempdir().unwrap();
            let kept = store(folder.path());
            kept.save_state("../escape", &empty_task_state());
            kept.flush().unwrap();
            assert!(!folder.path().join("escape.json").exists());
        }
    }
}
