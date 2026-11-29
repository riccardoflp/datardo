/**
 * Feature: task.due — the next run of a task, as the page shows it; which runs are due is decided in the core.
 */
import { nextRun } from './next-runs';
import type { ScheduledTask, TaskState } from './types';

/** From when the runs of a task count: the later of `since` and the last scheduled time handled. */
export function runsCountFrom(task: ScheduledTask, state: TaskState): number {
  return Math.max(task.since, state.lastSlot ?? Number.NEGATIVE_INFINITY);
}

/** The next run of a task; undefined when it is disabled or its schedule never runs. */
export function nextTaskRun(task: ScheduledTask, state: TaskState): number | undefined {
  return task.enabled ? nextRun(task.schedule, runsCountFrom(task, state)) : undefined;
}
