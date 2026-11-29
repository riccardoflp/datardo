import { describe, expect, it } from 'vitest';
import { endPause, reduceWatchPages, type WatchPages } from '../../../src/features/watch/page/state';
import { streamArgs } from '../../../src/features/watch/stream';
import { changeEvent, orders, pageOf, tab } from './page';

describe('watch.stream', () => {
  it('opens the stream with what is watched and the options of the page', () => {
    expect(streamArgs(tab, pageOf({ filter: '{ a: 1 }', fullDocument: false, nextNumber: 9 }))).toEqual({
      tab,
      ...orders,
      filter: '{ a: 1 }',
      fullDocument: false,
      nextNumber: 9,
    });
  });

  it('goes on after the last resume token: resumeAfter after Stop, startAfter after an invalidate', () => {
    const stopped = pageOf({ resumeToken: { _data: 'last' } });
    expect(streamArgs(tab, stopped, 'last')).toMatchObject({ resumeAfter: { _data: 'last' } });
    expect(streamArgs(tab, stopped)).not.toHaveProperty('resumeAfter');
    const invalidated = pageOf({ resumeToken: { _data: 'inv' }, afterInvalidate: true });
    const options = streamArgs(tab, invalidated, 'last');
    expect(options).toMatchObject({ startAfter: { _data: 'inv' } });
    expect(options).not.toHaveProperty('resumeAfter');
  });

  it('says Starting… until the first answer, then Watching; an invalidate stops it with its message', () => {
    let pages: WatchPages = reduceWatchPages({}, { kind: 'opened', tab, watched: orders });
    pages = reduceWatchPages(pages, { kind: 'starting', tab });
    expect(pages[tab]?.status).toBe('starting');
    pages = reduceWatchPages(pages, {
      kind: 'received',
      tab,
      events: [],
      resumeToken: { _data: 'a' },
      invalidated: false,
    });
    expect(pages[tab]).toMatchObject({ status: 'watching', resumeToken: { _data: 'a' } });
    pages = reduceWatchPages(pages, {
      kind: 'received',
      tab,
      events: [changeEvent(1), changeEvent(2, 'invalidate')],
      invalidated: true,
    });
    expect(pages[tab]).toMatchObject({
      status: 'stopped',
      message: { kind: 'invalidated' },
      nextNumber: 3,
      afterInvalidate: true,
    });
    expect(pages[tab]?.events).toHaveLength(2);
  });

  it('keeps the change events received before an error', () => {
    let pages: WatchPages = reduceWatchPages({}, { kind: 'opened', tab, watched: orders });
    pages = reduceWatchPages(pages, { kind: 'received', tab, events: [changeEvent(1)], invalidated: false });
    pages = reduceWatchPages(pages, { kind: 'failed', tab, message: { kind: 'error', text: 'not authorized' } });
    expect(pages[tab]).toMatchObject({ status: 'error', message: { kind: 'error', text: 'not authorized' } });
    expect(pages[tab]?.events).toHaveLength(1);
    expect(endPause(pages[tab] ?? pageOf())).toBe(pages[tab]);
  });
});
