import { at, cacheConnection, localConnection } from './harness';
import { describe, expect, it } from 'vitest';
import { formProblems, formView, newTaskForm, withKind, type TaskForm } from '../../../src/features/task/edit';

const connections = [localConnection, cacheConnection];
const shopForm = newTaskForm({ connection: localConnection.id, database: 'shop' }, connections, 'D:\\backups');
const now = at(2026, 11, 11, 9);

describe('task.edit', () => {
  it('opens Schedule… on the database shop with a daily backup at 02:00 that keeps 7', () => {
    expect(shopForm).toMatchObject({
      name: 'Back up shop',
      kind: 'backup',
      format: 'archive',
      connection: localConnection.id,
      database: 'shop',
      collection: '',
      when: 'daily',
      time: '02:00',
      keep: '7',
      enabled: true,
      runMissed: false,
      notifySuccess: false,
    });
    expect(formView({ form: shopForm, connections, touched: [], now }).formats[0]?.label).toBe('Archive (.agz)');
  });

  it('names a task of a collection after it, and renames a default name when the kind changes', () => {
    const orders = newTaskForm(
      { connection: localConnection.id, database: 'shop', collection: 'orders' },
      connections,
      'D:\\backups',
    );
    expect(orders.name).toBe('Back up shop.orders');
    const exported = withKind(orders, 'export', connections);
    expect(exported).toMatchObject({ name: 'Export shop.orders', format: 'jsonl' });
    expect(withKind(exported, 'backup', connections)).toMatchObject({ name: 'Back up shop.orders', format: 'archive' });
    expect(withKind({ ...orders, name: 'Nightly orders' }, 'export', connections).name).toBe('Nightly orders');
    expect(newTaskForm({}, connections, '').name).toBe('Backup');
    expect(newTaskForm({ connection: localConnection.id }, connections, '').name).toBe('Back up Local');
  });

  it('refuses an export with no collection', () => {
    const form = withKind(shopForm, 'export', connections);
    expect(formProblems(form).collection).toBe('An export is of one collection: enter it');
  });

  it('says what is wrong with each field', () => {
    const wrong: TaskForm = {
      ...withKind(shopForm, 'export', connections),
      name: ' ',
      connection: '',
      database: '',
      filter: 'status',
      folder: '',
      pattern: 'backup',
      when: 'hours',
      every: 5,
      time: '25:00',
      keep: '-1',
    };
    expect(formProblems(wrong)).toEqual({
      name: 'Enter a name',
      connection: 'Choose a connection',
      database: 'Enter the database',
      collection: 'An export is of one collection: enter it',
      filter: 'Filter must be an object, e.g. { status: "active" }',
      folder: 'Choose the folder',
      pattern: 'Include the date or time, e.g. {date}_{time}, so the runs write different files',
      time: 'Enter a time as HH:MM, e.g. 02:30',
      every: 'Every 1, 2, 3, 4, 6, 8, 12 hours',
      keep: 'Enter how many to keep (0: all)',
    });
    expect(
      formProblems({ ...shopForm, kind: 'export', collection: 'orders', projection: '{ total' }, () => ({
        kind: 'error',
        error: 'Unexpected end',
      })).projection,
    ).toBe('Projection: Unexpected end');
    expect(formProblems({ ...shopForm, database: '', collection: 'orders' }).database).toBe(
      'Enter the database of the collection',
    );
  });

  it('shows the problems of the fields touched only, and the example name under the file name', () => {
    const form = { ...shopForm, name: '', pattern: 'backup' };
    expect(formView({ form, connections, touched: ['pattern'], now }).problems).toEqual({
      pattern: 'Include the date or time, e.g. {date}_{time}, so the runs write different files',
    });
    expect(formView({ form, connections, touched: 'all', now }).problems.name).toBe('Enter a name');
    expect(formView({ form: shopForm, connections, touched: [], now }).example).toBe(
      'e.g. shop_2026-11-11_09-00-00.agz',
    );
  });

  it('shows the next three runs, and none while a weekly schedule has no day', () => {
    expect(formView({ form: shopForm, connections, touched: [], now: at(2026, 11, 11, 1) }).preview).toBe(
      'Daily at 02:00. Next: today 02:00, tomorrow 02:00, Fri 13 Nov 02:00',
    );
    const weekly = { ...shopForm, when: 'weekly' as const, days: [] };
    expect(formProblems(weekly).days).toBe('Choose at least one day');
    expect(formView({ form: weekly, connections, touched: [], now }).preview).toBe('');
  });

  it('offers no Redis connection', () => {
    expect(formView({ form: shopForm, connections, touched: [], now }).connections).toEqual([
      { value: localConnection.id, label: 'Local' },
    ]);
  });
});
