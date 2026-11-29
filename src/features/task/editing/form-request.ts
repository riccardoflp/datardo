/**
 * Opening the form of a task (`task.edit` started without a form): **New task…**, **Schedule…** on a connection, a
 * database or a collection, **Edit** and a double click on a task. The core opens the Scheduled tasks page and keeps
 * the request until Datardo quits (`state.runner.remembered`), which the page reads here to open its form once per
 * request: a new task of the source, in the folder of the last backup made by hand, or the task edited.
 */
import { connectionId } from '../../../shared/ids';
import type { TaskForm, TaskSource } from '../edit';
import type { ScheduledTask, TaskId } from '../types';
import { taskId } from '../types';

/** The key the request is kept under, the identifier of the feature that makes it. */
export const formRequestKey = 'task.edit';

/** A request to open the form: when it was made, and the task it edits or the source and folder of a new one. */
export interface FormRequest {
  /** When it was made: the page opens each request once. */
  readonly asked: number;
  readonly task?: TaskId;
  readonly source: TaskSource;
  /** The folder of a new task: that of the last backup made by hand, else the home folder. */
  readonly folder: string;
}

function textOf(fields: Readonly<Record<string, unknown>>, name: string): string | undefined {
  const value = fields[name];
  return typeof value === 'string' && value !== '' ? value : undefined;
}

/** The request kept, or undefined when there is none. */
export function formRequestOf(value: unknown): FormRequest | undefined {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    return undefined;
  }
  const fields = value as Readonly<Record<string, unknown>>;
  const asked = fields['asked'];
  if (typeof asked !== 'number') {
    return undefined;
  }
  const source = typeof fields['source'] === 'object' && fields['source'] !== null ? fields['source'] : {};
  const task = textOf(fields, 'task');
  return {
    asked,
    ...(task === undefined ? {} : { task: taskId(task) }),
    source: sourceOf(source as Readonly<Record<string, unknown>>),
    folder: textOf(fields, 'folder') ?? '',
  };
}

function sourceOf(fields: Readonly<Record<string, unknown>>): TaskSource {
  const connection = textOf(fields, 'connection');
  const database = textOf(fields, 'database');
  const collection = textOf(fields, 'collection');
  return {
    ...(connection === undefined ? {} : { connection: connectionId(connection) }),
    ...(database === undefined ? {} : { database }),
    ...(database === undefined || collection === undefined ? {} : { collection }),
  };
}

/** The form of a task that exists, as it was saved. */
export function taskForm(task: ScheduledTask): TaskForm {
  const schedule = task.schedule;
  return {
    name: task.name,
    kind: task.kind,
    connection: task.connection,
    database: task.database ?? '',
    collection: task.collection ?? '',
    format: task.format,
    filter: task.filter ?? '',
    projection: task.projection ?? '',
    folder: task.folder,
    pattern: task.pattern,
    when: schedule.kind,
    every: schedule.kind === 'hours' ? schedule.every : 6,
    time: schedule.time,
    days: schedule.kind === 'weekly' ? schedule.days : [1],
    keep: String(task.keep),
    runMissed: task.runMissed,
    notifySuccess: task.notifySuccess,
    enabled: task.enabled,
  };
}
