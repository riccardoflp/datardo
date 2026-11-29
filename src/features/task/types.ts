/**
 * What the cards of the scheduled tasks area share: a task as `tasks/tasks.json` keeps it, the state of a task as
 * `tasks/<id>.json` keeps it, and the part of the app's state the page and the plans decide from, which lives in
 * `src/shared/state/tasks.ts` and is re-exported here.
 */
import type { TaskId, TaskState, TasksState } from '../../shared/state/tasks';
import { emptyTaskState } from '../../shared/state/tasks';

export type {
  BackupFormat,
  ExportFormat,
  PageMessage,
  RunInProgress,
  RunProgress,
  RunStatus,
  RunTrigger,
  Schedule,
  ScheduledTask,
  TaskFormat,
  TaskId,
  TaskKind,
  TaskOutput,
  TaskRun,
  TaskState,
  TasksEvent,
  TasksState,
  Weekday,
} from '../../shared/state/tasks';
export { emptyTaskState, initialTasksState, reduceTasks, taskId } from '../../shared/state/tasks';

/** The state of a task, empty when it has none yet. */
export function stateOf(tasks: TasksState, id: TaskId): TaskState {
  return tasks.states[id] ?? emptyTaskState;
}
