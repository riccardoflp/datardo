//! Ported from `src/features/task/due.ts`
//! Feature: task.due — whether a task has a run to do now, and whether that run was missed because Datardo was not
//! running; the next run of a task; the run log.

use super::local_time::LocalZone;
use super::next_runs::{next_run, previous_run};
use super::types::state_of;
use datardo_shared::json::serialize_js_number;
use datardo_shared::state::tasks::{ScheduledTask, TaskId, TaskRun, TaskState, TasksState};
use serde::{Deserialize, Serialize};

/// A scheduled run found up to 5 minutes late still runs; later, it was missed (Mongoster's number).
pub const GRACE_MS: f64 = 5.0 * 60_000.0;

/// The runs a run log keeps, newest first.
pub const RUN_LOG_LENGTH: usize = 20;

/// What a task has to do now.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Due {
    /// Nothing.
    None,
    /// A run for the scheduled time `slot`.
    Run {
        /// The scheduled time.
        #[serde(serialize_with = "serialize_js_number")]
        slot: f64,
    },
    /// The run of `slot` was missed: run late when the task says so, else recorded (`task.missed`).
    Missed {
        /// The scheduled time.
        #[serde(serialize_with = "serialize_js_number")]
        slot: f64,
    },
}

/// From when the runs of a task count: the later of `since` and the last scheduled time handled.
#[must_use]
pub fn runs_count_from(task: &ScheduledTask, state: &TaskState) -> f64 {
    js_max(task.since, state.last_slot.unwrap_or(f64::NEG_INFINITY))
}

/// `Math.max` of two numbers: `NaN` when either is.
pub(super) fn js_max(first: f64, second: f64) -> f64 {
    if first.is_nan() || second.is_nan() { f64::NAN } else { first.max(second) }
}

/// The next run of a task; none when it is disabled or its schedule never runs.
#[must_use]
pub fn next_task_run(task: &ScheduledTask, state: &TaskState, zone: &LocalZone) -> Option<f64> {
    if task.enabled { next_run(&task.schedule, runs_count_from(task, state), zone) } else { None }
}

/// Feature: task.due — whether a task has a run to do at `now`. Of several runs due, only the latest counts; a slot
/// more than 5 minutes old was missed.
#[must_use]
pub fn due_run(task: &ScheduledTask, state: &TaskState, now: f64, zone: &LocalZone) -> Due {
    let Some(next) =
        next_task_run(task, state, zone).filter(|next| next.partial_cmp(&now) != Some(std::cmp::Ordering::Greater))
    else {
        return Due::None;
    };
    let slot = previous_run(&task.schedule, now, zone).unwrap_or(next);
    if now - slot <= GRACE_MS { Due::Run { slot } } else { Due::Missed { slot } }
}

/// Adds a run to the log, newest first, keeping the 20 newest.
#[must_use]
pub fn add_run(state: &TaskState, run: TaskRun) -> TaskState {
    let mut runs = Vec::with_capacity(RUN_LOG_LENGTH);
    runs.push(run);
    runs.extend(state.runs.iter().take(RUN_LOG_LENGTH - 1).cloned());
    TaskState { runs, ..state.clone() }
}

/// The feature the scheduler starts for a task that has something due.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum DueFeature {
    /// A run due.
    #[serde(rename = "task.run")]
    Run,
    /// A run missed.
    #[serde(rename = "task.missed")]
    Missed,
}

impl DueFeature {
    /// The identifier of the feature.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Run => "task.run",
            Self::Missed => "task.missed",
        }
    }
}

/// What the scheduler starts for a task that has something due: a run, or what is done with a missed run.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DueTask {
    /// The task.
    pub task: TaskId,
    /// The feature.
    pub feature: DueFeature,
    /// The scheduled time.
    #[serde(serialize_with = "serialize_js_number")]
    pub slot: f64,
}

/// What the scheduler's check starts at `now`, 3 seconds after Datardo starts and every 15 seconds: `task.run` for a
/// run due, `task.missed` for a run missed. A task with a run in progress is left alone: the run in progress skips the
/// slots that came meanwhile (`task.run`).
#[must_use]
pub fn due_tasks(tasks: &TasksState, now: f64, zone: &LocalZone) -> Vec<DueTask> {
    tasks
        .tasks
        .iter()
        .filter(|task| !tasks.running.contains_key(task.id.as_str()))
        .filter_map(|task| match due_run(task, state_of(tasks, &task.id), now, zone) {
            Due::None => None,
            Due::Run { slot } => Some(DueTask { task: task.id.clone(), feature: DueFeature::Run, slot }),
            Due::Missed { slot } => Some(DueTask { task: task.id.clone(), feature: DueFeature::Missed, slot }),
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::task::enable::with_enabled;
    use crate::task::testing::{ROME, at, local, task, tasks_with};
    use datardo_shared::state::tasks::{RunProgress, RunStatus, RunTrigger, Schedule, task_id};

    fn daily() -> ScheduledTask {
        task(|task| task.schedule = Schedule::Daily { time: "02:30".to_owned() })
    }

    fn handled(last_slot: f64) -> TaskState {
        TaskState { last_slot: Some(last_slot), ..TaskState::default() }
    }

    mod task_due {
        use super::*;

        #[test]
        fn has_nothing_due_before_the_time_then_a_run_then_nothing_until_the_next_day_once_handled() {
            let state = handled(at(&[2026, 11, 10, 2, 30]));
            assert_eq!(due_run(&daily(), &state, at(&[2026, 11, 11, 2, 29]), &ROME), Due::None);
            assert_eq!(
                due_run(&daily(), &state, at(&[2026, 11, 11, 2, 31]), &ROME),
                Due::Run { slot: at(&[2026, 11, 11, 2, 30]) }
            );
            let after = handled(at(&[2026, 11, 11, 2, 30]));
            assert_eq!(due_run(&daily(), &after, at(&[2026, 11, 11, 2, 31]), &ROME), Due::None);
            assert_eq!(local(next_task_run(&daily(), &after, &ROME)), "2026-11-12 02:30");
        }

        #[test]
        fn counts_one_missed_run_the_latest_when_datardo_opens_days_later() {
            let state = handled(at(&[2026, 11, 8, 2, 30]));
            assert_eq!(
                due_run(&daily(), &state, at(&[2026, 11, 11, 9]), &ROME),
                Due::Missed { slot: at(&[2026, 11, 11, 2, 30]) }
            );
            assert_eq!(
                due_run(&daily(), &state, at(&[2026, 11, 11, 2, 34]), &ROME),
                Due::Run { slot: at(&[2026, 11, 11, 2, 30]) }
            );
        }

        #[test]
        fn has_nothing_due_the_day_a_task_is_created_after_its_time() {
            let created = task(|task| {
                task.schedule = Schedule::Daily { time: "02:30".to_owned() };
                task.since = at(&[2026, 11, 11, 3]);
            });
            assert_eq!(due_run(&created, &TaskState::default(), at(&[2026, 11, 11, 9]), &ROME), Due::None);
        }

        #[test]
        fn keeps_the_20_newest_runs_newest_first() {
            let run = |start: f64| TaskRun {
                start,
                end: start,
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
            let full =
                TaskState { runs: (0..20).map(|index| run(f64::from(20 - index))).collect(), ..TaskState::default() };
            let added = add_run(&full, run(21.0));
            assert_eq!(added.runs.len(), 20);
            assert_eq!(added.runs.first().map(|run| run.start), Some(21.0));
            assert!(!added.runs.iter().any(|each| each.start == 1.0));
        }

        #[test]
        fn runs_a_slot_exactly_5_minutes_old_and_counts_it_missed_one_second_later() {
            let state = handled(at(&[2026, 11, 10, 2, 30]));
            assert!(matches!(due_run(&daily(), &state, at(&[2026, 11, 11, 2, 35, 0]), &ROME), Due::Run { .. }));
            assert!(matches!(due_run(&daily(), &state, at(&[2026, 11, 11, 2, 35, 1]), &ROME), Due::Missed { .. }));
        }

        #[test]
        fn has_nothing_due_for_a_time_that_came_while_the_task_was_disabled() {
            let state = handled(at(&[2026, 11, 10, 2, 30]));
            let disabled = ScheduledTask { enabled: false, ..daily() };
            assert_eq!(due_run(&disabled, &state, at(&[2026, 11, 11, 2, 31]), &ROME), Due::None);
            assert_eq!(next_task_run(&disabled, &state, &ROME), None);
            let enabled = with_enabled(&disabled, true, at(&[2026, 11, 11, 3, 30]));
            assert_eq!(due_run(&enabled, &state, at(&[2026, 11, 11, 3, 31]), &ROME), Due::None);
            assert_eq!(due_run(&enabled, &state, at(&[2026, 11, 11, 9]), &ROME), Due::None);
        }

        #[test]
        fn starts_task_run_for_a_run_due_task_missed_for_a_run_missed_and_nothing_for_a_task_that_runs() {
            let missed = daily();
            let due = ScheduledTask {
                id: task_id("t-2"),
                schedule: Schedule::Daily { time: "08:58".to_owned() },
                ..missed.clone()
            };
            let running = ScheduledTask { id: task_id("t-3"), ..missed.clone() };
            let tasks = tasks_with(
                vec![missed.clone(), due.clone(), running.clone()],
                vec![
                    (missed.id.as_str(), handled(at(&[2026, 11, 8, 2, 30]))),
                    (due.id.as_str(), handled(at(&[2026, 11, 10, 8, 58]))),
                    (running.id.as_str(), handled(at(&[2026, 11, 8, 2, 30]))),
                ],
                vec![(
                    running.id.as_str(),
                    RunProgress { start: at(&[2026, 11, 11, 8]), trigger: RunTrigger::Manual, progress: None },
                )],
            );
            assert_eq!(
                serde_json::to_value(due_tasks(&tasks, at(&[2026, 11, 11, 9]), &ROME)).unwrap(),
                serde_json::json!([
                    { "task": "t-1", "feature": "task.missed", "slot": at(&[2026, 11, 11, 2, 30]) as i64 },
                    { "task": "t-2", "feature": "task.run", "slot": at(&[2026, 11, 11, 8, 58]) as i64 },
                ])
            );
        }
    }
}
