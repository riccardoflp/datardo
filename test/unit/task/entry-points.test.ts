/**
 * Where the scheduled tasks are reached from: the page opened from the rail, the tree and the status line
 * (`task.show`), and the form opened by **New task…**, **Schedule…** and **Edit** (`task.edit`).
 */
import { describe, expect, it } from 'vitest';
import { formRequestKey, formRequestOf, openForm, taskForm } from '../../../src/features/task/editing/form-request';
import { open as openPage } from '../../../src/features/task/show';
import { view as statusLine } from '../../../src/features/nav/status-line';
import { view as connectionMenu } from '../../../src/features/connection/menu';
import { view as treePages } from '../../../src/features/tree/pages';
import type { Target } from '../../../src/shared/target';
import { input } from '../nav/inputs';
import { inputOf } from '../tree/context';
import { appStateWith, at, cacheConnection, contextOf, localConnection, task, tasksWith } from './harness';

describe('task.show', () => {
  it('opens the one Scheduled tasks tab, and reveals the output of a run in the file manager', () => {
    const context = contextOf('task.show', appStateWith(tasksWith([])), at(2026, 11, 1));
    const opened = openPage.plan(context, { args: null });
    expect(opened).toMatchObject({ kind: 'run', plan: { steps: [], after: [{ kind: 'open', page: 'tasks' }] } });
    const revealed = openPage.plan(context, { args: { reveal: 'D:\\backups\\shop.agz' } });
    expect(revealed).toMatchObject({
      kind: 'run',
      plan: { steps: [{ kind: 'app', action: 'transfer.reveal-path', args: { path: 'D:\\backups\\shop.agz' } }] },
    });
  });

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
  const on = (target: Target, args: Record<string, string> | null = null, folder?: string) =>
    openForm(
      { ...contextOf('task.edit', appStateWith(tasksWith([task()])), at(2026, 11, 1, 10, 0)), target },
      { args, ...(folder === undefined ? {} : { folder }) },
    );

  it('reads the default folder, then opens the page with the form of a new task of the database', () => {
    const database: Target = { kind: 'database', connection: localConnection.id, database: 'shop' };
    expect(on(database)).toMatchObject({ kind: 'read', need: { key: 'folder', read: 'task.edit:default-folder' } });
    const outcome = on(database, null, 'D:\\backups');
    expect(outcome.kind).toBe('run');
    const after = outcome.kind === 'run' ? outcome.plan.after : [];
    expect(after).toEqual([
      {
        kind: 'remember',
        key: formRequestKey,
        value: {
          asked: at(2026, 11, 1, 10, 0),
          source: { connection: 'c-local', database: 'shop' },
          folder: 'D:\\backups',
        },
      },
      { kind: 'open', page: 'tasks' },
    ]);
    const request = formRequestOf(after[0]?.kind === 'remember' ? after[0].value : null);
    expect(request?.source).toEqual({ connection: 'c-local', database: 'shop' });
  });

  it('opens the form of a task edited, as it was saved, and no source on a Redis connection', () => {
    const outcome = on({ kind: 'app' }, { task: 't-1' });
    expect(outcome.kind === 'run' ? outcome.plan.after[0] : undefined).toEqual({
      kind: 'remember',
      key: formRequestKey,
      value: { asked: at(2026, 11, 1, 10, 0), task: 't-1' },
    });
    expect(taskForm(task())).toMatchObject({ name: 'Back up shop', database: 'shop', when: 'daily', keep: '7' });
    const redis = on({ kind: 'connection', connection: cacheConnection.id }, null, 'D:\\backups');
    const value = redis.kind === 'run' && redis.plan.after[0]?.kind === 'remember' ? redis.plan.after[0].value : null;
    expect(formRequestOf(value)?.source).toEqual({});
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
