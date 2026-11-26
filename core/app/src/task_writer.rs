//! Ported from `src/main/task-writer.ts`
//!
//! The file steps of a run of a scheduled task (`task.run`), as the runner's file writer carries them out: the backup
//! of `backup.create` or the export of `transfer.export` written in the task's folder, which a run's own Cancel stops
//! too (`task.cancel`), its progress shown on the page; and the deletes of retention (`task.retention`), which delete
//! an output only while it is still of the kind recorded and never fail, the paths they could not delete kept for
//! `task.forget-outputs`. A run sends no notification of `backup.create` or `transfer.export`: `task.notify` speaks
//! for it.

use crate::task_backup::{BackupSource, planned_backup};
use crate::task_host::{TaskHost, WrittenOutput, task_now};
use crate::transfer_export::{EXPORT_WRITER, write_export};
use crate::transfer_writers::{WriteRun, write_backup};
use datardo_features::task::retention::RETENTION_WRITER;
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, Progress};
use datardo_shared::feature::{FileAction, FileStep};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::WorkChange;
use datardo_shared::state::tasks::{RunProgress, TasksEvent, task_id};
use std::io;
use std::path::Path;
use std::sync::Arc;

/// The task a step was written for: `args.task` of its writer, when it is one.
#[must_use]
pub fn step_task(step: &FileStep) -> Option<String> {
    let content = step.content.as_ref()?;
    let task = content.args.as_object()?.get("task").and_then(Json::as_str)?;
    (!task.is_empty()).then(|| task.to_owned())
}

/// The bytes of a file, or of everything in a folder.
///
/// # Errors
/// The system's.
pub fn size_of(path: &Path) -> io::Result<u64> {
    let found = std::fs::metadata(path)?;
    if !found.is_dir() {
        return Ok(found.len());
    }
    let mut sum = 0;
    for entry in std::fs::read_dir(path)? {
        sum += size_of(&entry?.path())?;
    }
    Ok(sum)
}

/// A delete of retention: only an output still of the kind recorded; what fails is kept, and the run goes on.
async fn delete_output(host: &TaskHost, step: &FileStep, task: &str) {
    let folder = step.content.as_ref().and_then(|content| content.args.as_object()).and_then(|args| args.get("folder"))
        == Some(&Json::Bool(true));
    let path = Path::new(&step.path);
    let Ok(found) = tokio::fs::metadata(path).await else { return };
    if found.is_dir() != folder {
        return;
    }
    let deleted = if folder { tokio::fs::remove_dir_all(path).await } else { tokio::fs::remove_file(path).await };
    match deleted {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            host.book.could_not_delete(task, &step.path, error.to_string());
        }
        _ => {}
    }
}

/// What the page shows of a run in progress: `shop.orders: 12,000 documents`.
fn progress_of(host: &Arc<TaskHost>, task: &str, runner: Option<Progress>) -> Progress {
    let host = Arc::clone(host);
    let task = task.to_owned();
    Arc::new(move |change: WorkChange| {
        let detail = change.detail.clone();
        if let Some(runner) = &runner {
            runner(change);
        }
        let Some(detail) = detail else { return };
        if let Some(running) = host.state.get().tasks.running.get(&task).cloned() {
            host.state.dispatch(AppEvent::Tasks(TasksEvent::RunChanged {
                task: task_id(&task),
                run: Some(RunProgress { progress: Some(detail), ..running }),
            }));
        }
    })
}

fn bytes_of(path: &str) -> Result<f64, Thrown> {
    #[allow(clippy::cast_precision_loss)]
    size_of(Path::new(path)).map(|size| size as f64).map_err(|error| Thrown::message(error.to_string()))
}

async fn write_output(
    host: &TaskHost,
    step: &FileStep,
    writer: &str,
    task: &str,
    run: &WriteRun<'_>,
) -> Result<WrittenOutput, Thrown> {
    let args = step.content.as_ref().map_or(Json::Null, |content| content.args.clone());
    if writer == EXPORT_WRITER {
        let export = serde_json::from_value(args).map_err(|error| Thrown::message(error.to_string()))?;
        let documents = write_export(run, &step.path, &export).await?;
        #[allow(clippy::cast_precision_loss)]
        return Ok(WrittenOutput {
            documents: documents as f64,
            collections: None,
            size: bytes_of(&step.path)?,
            note: None,
        });
    }
    let planned = planned_backup(host, &BackupSource::of(&args), run.cancel).await?;
    let name = task_now(host, task).map_or_else(|| task.to_owned(), |each| each.name);
    let done = write_backup(run, &name, &step.path, &planned.args).await?;
    Ok(WrittenOutput {
        documents: done.documents,
        collections: Some(done.collections),
        size: bytes_of(&step.path)?,
        note: planned.note,
    })
}

/// The write of a run: what it wrote goes in the book of runs; a failure there too, then given to the runner.
async fn write_run(
    host: &Arc<TaskHost>,
    step: &FileStep,
    writer: &str,
    task: &str,
    cancel: &CancellationToken,
    progress: Option<Progress>,
) -> Result<(), Thrown> {
    // The runner's Cancel, or the run's own (`task.cancel`).
    let either = cancel.child_token();
    let watcher = host.book.signal(task).map(|own| {
        let watched = either.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = own.cancelled() => watched.cancel(),
                () = watched.cancelled() => {}
            }
        })
    });
    let run = WriteRun { engines: &host.engines, cancel: &either, progress: Some(progress_of(host, task, progress)) };
    let written = write_output(host, step, writer, task, &run).await;
    let cancelled = either.is_cancelled();
    if let Some(watcher) = watcher {
        watcher.abort();
    }
    match written {
        Ok(written) => {
            host.book.wrote(task, written);
            Ok(())
        }
        Err(error) => {
            if !cancelled {
                host.book.failed(task, error.text());
            }
            Err(if cancelled && !error.is_cancelled() { Thrown::cancelled() } else { error })
        }
    }
}

/// Carries out a file step of a run of a task; `None` for a step of anything else.
pub async fn carry_out_task_step(
    host: &Arc<TaskHost>,
    step: &FileStep,
    cancel: &CancellationToken,
    progress: Option<Progress>,
) -> Option<Result<(), Thrown>> {
    let task = step_task(step)?;
    let writer = step.content.as_ref()?.writer.as_str();
    match step.action {
        FileAction::Delete if writer == RETENTION_WRITER => {
            delete_output(host, step, &task).await;
            Some(Ok(()))
        }
        FileAction::Write if writer == "backup.create" || writer == "transfer.export" => {
            Some(write_run(host, step, writer, &task, cancel, progress).await)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use datardo_shared::feature::FileContent;
    use serde_json::json;

    fn step(action: FileAction, path: &Path, writer: &str, args: Json) -> FileStep {
        FileStep {
            text: String::new(),
            on_failure: None,
            group: None,
            action,
            path: path.to_string_lossy().into_owned(),
            content: Some(FileContent { writer: writer.to_owned(), args }),
        }
    }

    mod task_writer {
        use super::*;

        #[test]
        fn names_the_task_of_a_step_from_its_writer_s_arguments() {
            let path = Path::new("/backups/a.archive");
            assert_eq!(
                step_task(&step(FileAction::Write, path, "backup.create", json!({ "task": "t-1" }))).as_deref(),
                Some("t-1")
            );
            assert_eq!(step_task(&step(FileAction::Write, path, "backup.create", json!({ "task": "" }))), None);
            assert_eq!(step_task(&step(FileAction::Write, path, "backup.create", json!({}))), None);
        }

        #[test]
        fn counts_the_bytes_of_a_file_and_of_a_folder() {
            let folder = tempfile::tempdir().unwrap();
            std::fs::write(folder.path().join("a"), "12345").unwrap();
            std::fs::create_dir(folder.path().join("inner")).unwrap();
            std::fs::write(folder.path().join("inner/b"), "123").unwrap();
            assert_eq!(size_of(&folder.path().join("a")).unwrap(), 5);
            assert_eq!(size_of(folder.path()).unwrap(), 8);
        }
    }
}
