/**
 * Where the scheduled tasks are reached from: the page opened from the rail, the tree and the status line
 * (`task.show`), and the form opened by **New task…**, **Schedule…** and **Edit** (`task.edit`).
 */
import { describe, expect, it } from 'vitest';
import { formRequestOf, taskForm } from '../../../src/features/task/editing/form-request';
import { view as statusLine } from '../../../src/features/nav/status-line';
import { view as connectionMenu } from '../../../src/features/connection/menu';
import { view as treePages } from '../../../src/features/tree/pages';
import { input } from '../nav/inputs';
import { inputOf } from '../tree/context';
import { appStateWith, at, cacheConnection, localConnection, task, tasksWith } from './harness';

describe('task.show', () => {
  it('is on the status line as 1 task running, and among the pages of a MongoDB connection in the tree', () => {
    expect(statusLine(input({ tasksRunning: 1 })).tasks).toEqual({
      text: '1 task running',
      element: 'task.show@status-line',
    });
    expect(statusLine(input({ tasksRunning: 2 })).tasks?.text).toBe('2 tasks running');
    expect(statusLine(input()).tasks).toBeUndefined();
    const page = treePages(inputOf()).find((node) => node.name === 'Scheduled tasks');
    expect(page?.click).toMatchObject({ element: 'task.show@tree', feature: 'task.show' });
  });
});

describe('task.edit', () => {
  it('opens the form of a task edited, as it was saved', () => {
    expect(taskForm(task())).toMatchObject({ name: 'Back up shop', database: 'shop', when: 'daily', keep: '7' });
  });

  it('reads the request of the form the core keeps, and nothing else', () => {
    const request = {
      asked: at(2026, 11, 1, 10, 0),
      source: { connection: 'c-local', database: 'shop' },
      folder: 'D:\\backups',
    };
    expect(formRequestOf(request)?.source).toEqual({ connection: 'c-local', database: 'shop' });
    expect(formRequestOf({ asked: at(2026, 11, 1, 10, 0), task: 't-1' })?.task).toBe('t-1');
    expect(formRequestOf(null)).toBeUndefined();
  });

  it('offers Schedule… in the menu of the connection island of a MongoDB connection, read-only too, not of Redis', () => {
    const labels = (connection: typeof localConnection, place: 'connection-island' | 'home') =>
      connectionMenu({ connections: appStateWith(tasksWith([])).connections, connection, place }).entries.flatMap(
        (entry) => (entry.kind === 'item' && entry.feature === 'task.edit' ? [entry.element] : []),
      );
    expect(labels(localConnection, 'connection-island')).toEqual(['task.edit@connection-island']);
    expect(labels({ ...localConnection, readOnly: true }, 'connection-island')).toEqual([
      'task.edit@connection-island',
    ]);
    expect(labels(cacheConnection, 'connection-island')).toEqual([]);
    expect(labels(localConnection, 'home')).toEqual([]);
  });
});
