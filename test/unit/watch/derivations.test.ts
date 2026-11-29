import { describe, expect, it } from 'vitest';
import { eventDiff } from '../../../src/features/watch/event-diff';
import type { WatchEvent } from '../../../src/features/watch/types';
import { visibleEvents } from '../../../src/features/watch/visible-events';
import type { Json } from '../../../src/shared/engine-request';
import { eventOf } from './page';

const int = (value: number): Json => ({ $numberInt: String(value) });
const ns = { db: 'shop', coll: 'orders' };

function summary(change: Json, number = 1): WatchEvent {
  return eventOf(change, number, { time: 5000 });
}

describe('watch.visible-events', () => {
  const events = [
    summary(
      { operationType: 'insert', ns, documentKey: { _id: int(1) }, fullDocument: { _id: int(1), status: 'new' } },
      1,
    ),
    summary(
      { operationType: 'insert', ns, documentKey: { _id: int(2) }, fullDocument: { _id: int(2), status: 'new' } },
      2,
    ),
    summary(
      { operationType: 'insert', ns, documentKey: { _id: int(3) }, fullDocument: { _id: int(3), status: 'new' } },
      3,
    ),
    summary(
      {
        operationType: 'update',
        ns,
        documentKey: { _id: int(1) },
        updateDescription: { updatedFields: { status: 'paid' } },
      },
      4,
    ),
    summary(
      {
        operationType: 'update',
        ns,
        documentKey: { _id: int(2) },
        updateDescription: { updatedFields: { qty: int(2) } },
      },
      5,
    ),
    summary({ operationType: 'drop', ns }, 6),
  ];

  it('gives the lines and the count of each row of the card', () => {
    const all = visibleEvents(events, [], '');
    expect(all.shown.map((event) => event.number)).toEqual([6, 5, 4, 3, 2, 1]);
    expect(all.count).toBe('6 change events');
    expect(all.counts).toEqual({ insert: 3, update: 2, replace: 0, delete: 0, other: 1 });
    const noUpdates = visibleEvents(events, ['update'], '');
    expect([noUpdates.shown.map((event) => event.number), noUpdates.count]).toEqual([
      [6, 3, 2, 1],
      '4 of 6 change events',
    ]);
    const onlyOther = visibleEvents(events, ['insert', 'update', 'delete', 'replace'], '');
    expect([onlyOther.shown.map((event) => event.type), onlyOther.count]).toEqual([['drop'], '1 of 6 change events']);
    expect(visibleEvents(events, [], 'PAID').shown.map((event) => event.number)).toEqual([4]);
    expect(visibleEvents(events, [], 'drop').count).toBe('1 of 6 change events');
  });

  it('finds a value that only the document after has, and counts hidden types', () => {
    const update = summary(
      {
        operationType: 'update',
        ns,
        documentKey: { _id: int(1) },
        updateDescription: { updatedFields: {} },
        fullDocument: { city: 'Rome' },
      },
      7,
    );
    expect(visibleEvents([update], [], 'rome').shown).toHaveLength(1);
    const hidden = visibleEvents([...events, update], ['update'], '');
    expect(hidden.counts.update).toBe(3);
    expect(visibleEvents(events, ['insert', 'update', 'replace', 'delete', 'other'], '').shown).toEqual([]);
  });
});

describe('watch.event-diff', () => {
  const update = (updatedFields: Json, before?: Json, removedFields: Json = [], truncatedArrays: Json = []) =>
    summary({
      operationType: 'update',
      documentKey: { _id: int(7) },
      updateDescription: { updatedFields, removedFields, truncatedArrays },
      ...(before === undefined ? {} : { fullDocumentBeforeChange: before }),
    });

  it('gives the rows of each row of the card', () => {
    expect(eventDiff(update({ status: 'paid' }))).toEqual([{ path: 'status', kind: 'changed', after: 'paid' }]);
    expect(eventDiff(update({ status: 'paid' }, { _id: int(7), status: 'new' }))).toEqual([
      { path: 'status', kind: 'changed', before: 'new', after: 'paid' },
    ]);
    expect(eventDiff(update({ note: 'gift' }, { _id: int(7) }))).toEqual([
      { path: 'note', kind: 'added', after: 'gift' },
    ]);
    expect(eventDiff(update({}, { _id: int(7), note: 'gift' }, ['note']))).toEqual([
      { path: 'note', kind: 'removed', before: 'gift' },
    ]);
    expect(eventDiff(update({ 'address.city': 'Rome' }, { _id: int(7), address: { city: 'Milan' } }))).toEqual([
      { path: 'address.city', kind: 'changed', before: 'Milan', after: 'Rome' },
    ]);
    expect(eventDiff(update({}, undefined, [], [{ field: 'tags', newSize: int(2) }]))).toEqual([
      { path: 'tags', kind: 'truncated', note: 'truncated to 2 elements' },
    ]);
    const replace = summary({
      operationType: 'replace',
      fullDocumentBeforeChange: { _id: int(7), a: int(1), b: { c: int(2) } },
      fullDocument: { _id: int(7), a: int(1), b: { c: int(3) }, d: [int(1)] },
    });
    expect(eventDiff(replace)).toEqual([
      { path: 'b.c', kind: 'changed', before: int(2), after: int(3) },
      { path: 'd', kind: 'added', after: [int(1)] },
    ]);
    expect(eventDiff(summary({ operationType: 'replace', fullDocument: { a: int(1) } }))).toEqual([]);
    expect(eventDiff(summary({ operationType: 'insert', fullDocument: { a: int(1) } }))).toEqual([]);
  });

  it('gives one row for an array, none for the same document, and a row for Int32 to Double', () => {
    const replace = (before: Json, after: Json) =>
      summary({ operationType: 'replace', fullDocumentBeforeChange: before, fullDocument: after });
    expect(eventDiff(replace({ tags: ['a', 'b'] }, { tags: ['a', 'c'] }))).toEqual([
      { path: 'tags', kind: 'changed', before: ['a', 'b'], after: ['a', 'c'] },
    ]);
    expect(eventDiff(replace({ a: int(1) }, { a: int(1) }))).toEqual([]);
    expect(eventDiff(update({ n: { $numberDouble: '1.0' } }, { n: int(1) }))).toEqual([
      { path: 'n', kind: 'changed', before: int(1), after: { $numberDouble: '1.0' } },
    ]);
    expect(eventDiff(update({ truncated: true }, undefined, [], [{ field: 'one', newSize: int(1) }]))[1]?.note).toBe(
      'truncated to 1 element',
    );
  });
});
