//! Ported from `src/features/task/notify.ts`
//! Feature: task.notify — the notification of a run: failed and skipped runs are told at once, successful ones only
//! when the task asks for it, cancelled and missed ones never.

use super::show::size_text;
use super::text::{counted, notify_text};
use crate::javascript::to_fixed;
use datardo_shared::feature::Level;
use datardo_shared::state::tasks::{RunStatus, ScheduledTask, TaskKind, TaskRun};
use serde::Serialize;

/// A button of the notification: open the page, or show the output in the system's file manager.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum NotifyButton {
    /// **Show scheduled tasks**: opens the page.
    Show {
        /// Its text.
        label: String,
        /// Its identifier: `task.show@notification`.
        element: &'static str,
    },
    /// **Reveal**: shows the output in the system's file manager.
    Reveal {
        /// Its text.
        label: String,
        /// The output.
        path: String,
    },
}

/// The notification of a run, as the window (or the system, while the window is hidden) shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RunNotification {
    /// `success`, `warning` or `error`.
    pub level: Level,
    /// Its text.
    pub text: String,
    /// Its buttons.
    pub buttons: Vec<NotifyButton>,
    /// A notification of the system rather than of the window: the window is hidden in the tray.
    pub system: bool,
}

/// What the notification is made from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct NotifyState<'a> {
    /// The task.
    pub task: &'a ScheduledTask,
    /// Its run.
    pub run: &'a TaskRun,
    /// Whether the window is hidden in the tray (`window.tray`).
    pub hidden: bool,
}

fn show() -> NotifyButton {
    NotifyButton::Show { label: notify_text::SHOW.to_owned(), element: "task.show@notification" }
}

/// The seconds of a run, with one decimal: `12.4`.
#[must_use]
pub fn seconds_text(run: &TaskRun) -> String {
    to_fixed((run.end - run.start) / 1000.0, 1)
}

fn done_text(task: &ScheduledTask, run: &TaskRun) -> String {
    let mut what = Vec::new();
    if task.kind == TaskKind::Backup
        && let Some(collections) = run.collections
    {
        what.push(counted(collections, "collection"));
    }
    what.push(counted(run.documents.unwrap_or(0.0), "document"));
    what.push(size_text(run.size.unwrap_or(0.0)));
    let output = run.output.as_deref().unwrap_or_default();
    let file = output.split(['\\', '/']).next_back().unwrap_or_default();
    notify_text::done(&task.name, &what.join(", "), &seconds_text(run), file)
}

/// Feature: task.notify — the notification of a run, or `None` when it shows none. While the window is hidden in the
/// tray, a failed or a skipped run is a notification of the system, whose click shows the window.
#[must_use]
pub fn view(state: &NotifyState<'_>) -> Option<RunNotification> {
    let NotifyState { task, run, hidden } = *state;
    let error = run.error.as_deref().unwrap_or_default();
    match run.status {
        RunStatus::Failed => Some(RunNotification {
            level: Level::Error,
            text: notify_text::failed(&task.name, error),
            buttons: vec![show()],
            system: hidden,
        }),
        RunStatus::Skipped => Some(RunNotification {
            level: Level::Warning,
            text: notify_text::skipped(&task.name, error),
            buttons: vec![show()],
            system: hidden,
        }),
        RunStatus::Done if task.notify_success => Some(RunNotification {
            level: Level::Success,
            text: done_text(task, run),
            buttons: vec![
                NotifyButton::Reveal {
                    label: notify_text::REVEAL.to_owned(),
                    path: run.output.clone().unwrap_or_default(),
                },
                show(),
            ],
            system: false,
        }),
        RunStatus::Done | RunStatus::Cancelled | RunStatus::Missed => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::task::testing::{at, task};
    use datardo_shared::json::to_json;
    use datardo_shared::state::tasks::{RunTrigger, TaskFormat};
    use serde_json::json;

    fn start() -> f64 {
        at(&[2026, 11, 11, 2])
    }

    fn show_json() -> serde_json::Value {
        json!({ "kind": "show", "label": "Show scheduled tasks", "element": "task.show@notification" })
    }

    fn run(change: impl FnOnce(&mut TaskRun)) -> TaskRun {
        let mut run = TaskRun {
            start: start(),
            end: start() + 12_400.0,
            trigger: RunTrigger::Schedule,
            status: RunStatus::Done,
            output: None,
            size: None,
            documents: None,
            collections: None,
            error: None,
            note: None,
            deleted: None,
        };
        change(&mut run);
        run
    }

    fn shown(task: &ScheduledTask, run: &TaskRun, hidden: bool) -> Option<RunNotification> {
        view(&NotifyState { task, run, hidden })
    }

    fn with_status(status: RunStatus, error: &str) -> TaskRun {
        run(|run| {
            run.status = status;
            run.error = Some(error.to_owned());
        })
    }

    mod task_notify {
        use super::*;

        #[test]
        fn tells_a_failed_run_at_once_with_show_scheduled_tasks() {
            let notification = shown(&task(|_| {}), &with_status(RunStatus::Failed, "disk full"), false);
            assert_eq!(
                to_json(&notification),
                json!({
                    "level": "error",
                    "text": "Scheduled task \"Back up shop\" failed: disk full",
                    "buttons": [show_json()],
                    "system": false,
                })
            );
        }

        #[test]
        fn warns_of_a_skipped_run() {
            let skipped = with_status(RunStatus::Skipped, "The connection was removed");
            let notification = shown(&task(|_| {}), &skipped, false).unwrap();
            assert_eq!(notification.level, Level::Warning);
            assert_eq!(notification.text, "Scheduled task \"Back up shop\" was skipped: The connection was removed");
        }

        #[test]
        fn tells_a_successful_run_only_when_the_task_asks_with_reveal_and_show_scheduled_tasks() {
            let done = run(|run| {
                run.collections = Some(2.0);
                run.documents = Some(1200.0);
                run.size = Some(3_565_158.0);
                run.output = Some("D:\\backups\\shop_2026-11-11_02-00-00.agz".to_owned());
            });
            assert_eq!(shown(&task(|_| {}), &done, false), None);
            let asked = task(|task| task.notify_success = true);
            assert_eq!(
                to_json(&shown(&asked, &done, false)),
                json!({
                    "level": "success",
                    "text": "Scheduled task \"Back up shop\" done (2 collections, 1,200 documents, 3.4 MB) in 12.4 s: \
                             shop_2026-11-11_02-00-00.agz",
                    "buttons": [
                        { "kind": "reveal", "label": "Reveal", "path": "D:\\backups\\shop_2026-11-11_02-00-00.agz" },
                        show_json(),
                    ],
                    "system": false,
                })
            );
        }

        #[test]
        fn leaves_the_collections_out_of_an_export() {
            let exported = task(|task| {
                task.kind = TaskKind::Export;
                task.collection = Some("orders".to_owned());
                task.format = TaskFormat::Jsonl;
                task.notify_success = true;
            });
            let done = run(|run| {
                run.documents = Some(3.0);
                run.size = Some(100.0);
                run.output = Some("D:\\backups\\orders.jsonl".to_owned());
            });
            assert_eq!(
                shown(&exported, &done, false).unwrap().text,
                "Scheduled task \"Back up shop\" done (3 documents, 100 B) in 12.4 s: orders.jsonl"
            );
        }

        #[test]
        fn shows_nothing_for_a_cancelled_or_a_missed_run() {
            let asked = task(|task| task.notify_success = true);
            assert_eq!(shown(&asked, &run(|run| run.status = RunStatus::Cancelled), false), None);
            assert_eq!(shown(&asked, &run(|run| run.status = RunStatus::Missed), true), None);
        }

        #[test]
        fn uses_a_notification_of_the_system_for_a_failed_or_a_skipped_run_while_the_window_is_in_the_tray() {
            assert!(shown(&task(|_| {}), &with_status(RunStatus::Failed, "x"), true).unwrap().system);
            assert!(shown(&task(|_| {}), &with_status(RunStatus::Skipped, "x"), true).unwrap().system);
        }

        #[test]
        fn gives_the_seconds_of_a_successful_run_one_decimal() {
            let asked = task(|task| task.notify_success = true);
            let done = run(|run| {
                run.end = start() + 12_000.0;
                run.documents = Some(1.0);
                run.size = Some(1.0);
                run.collections = Some(1.0);
            });
            assert!(shown(&asked, &done, false).unwrap().text.contains("in 12.0 s"));
        }
    }
}
