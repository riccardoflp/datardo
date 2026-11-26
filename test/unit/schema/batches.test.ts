/**
 * The tab's sample in the app's state (`src/shared/state/schema.ts`), which the Schema section shows however it was
 * started.
 */
import { describe, expect, it } from 'vitest';
import { tabId } from '../../../src/shared/ids';
import { initialSchemaState, reduceSchema, type SchemaState } from '../../../src/shared/state/schema';

describe('schema.sample', () => {
  const tab = tabId('t1');
  const other = tabId('t2');

  function started(state: SchemaState = initialSchemaState): SchemaState {
    return reduceSchema(state, { slice: 'schema', type: 'sample-started', tab });
  }

  it('keeps the result of the tab, and keeps it while a newer sample runs', () => {
    const first = started();
    const read = reduceSchema(first, {
      slice: 'schema',
      type: 'sample-ended',
      tab,
      number: 1,
      end: { kind: 'read', result: { outOf: 4 } },
    });
    expect(read.samples[tab]).toEqual({ number: 1, running: false, result: { outOf: 4 } });
    expect(started(read).samples[tab]).toEqual({ number: 2, running: true, result: { outOf: 4 } });
  });

  it('ignores the end of a sample that a newer one replaced', () => {
    const twice = started(started());
    const late = reduceSchema(twice, {
      slice: 'schema',
      type: 'sample-ended',
      tab,
      number: 1,
      end: { kind: 'cancelled' },
    });
    expect(late).toBe(twice);
  });

  it('says it was cancelled or failed, and a newer read forgets it', () => {
    const cancelled = reduceSchema(started(), {
      slice: 'schema',
      type: 'sample-ended',
      tab,
      number: 1,
      end: { kind: 'cancelled' },
    });
    expect(cancelled.samples[tab]).toEqual({ number: 1, running: false, ended: { kind: 'cancelled' } });
    const again = started(cancelled);
    const read = reduceSchema(again, {
      slice: 'schema',
      type: 'sample-ended',
      tab,
      number: 2,
      end: { kind: 'read', result: {} },
    });
    expect(read.samples[tab]?.ended).toBeUndefined();
  });

  it('numbers each filter set, and drops what it keeps for the tabs closed', () => {
    const set = reduceSchema(started(), { slice: 'schema', type: 'filter-set', tab: other, filter: '{ a: 1 }' });
    expect(set.filters[other]).toEqual({ number: 2, filter: '{ a: 1 }' });
    const kept = reduceSchema(set, { slice: 'schema', type: 'kept-for', tabs: [tab] });
    expect(Object.keys(kept.samples)).toEqual([tab]);
    expect(kept.filters).toEqual({});
  });
});
