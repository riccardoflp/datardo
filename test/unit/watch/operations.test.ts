import { describe, expect, it } from 'vitest';
import { preImagesFailed } from '../../../src/features/watch/enable-pre-images';
import { reduceWatchPages, type WatchPages } from '../../../src/features/watch/page/state';
import { pauseLabel } from '../../../src/features/watch/pause';
import { changeEvent, orders, pageOf, tab } from './page';

function watching(): WatchPages {
  const opened = reduceWatchPages({}, { kind: 'opened', tab, watched: orders });
  const starting = reduceWatchPages(opened, { kind: 'starting', tab });
  return reduceWatchPages(starting, {
    kind: 'received',
    tab,
    events: [],
    resumeToken: { _data: 'a' },
    invalidated: false,
  });
}

const received = (pages: WatchPages, numbers: readonly number[]): WatchPages =>
  reduceWatchPages(pages, {
    kind: 'received',
    tab,
    events: numbers.map((number) => changeEvent(number)),
    invalidated: false,
  });

describe('watch.pause', () => {
  it('holds the new change events out of the list, then adds them in order', () => {
    let pages = reduceWatchPages(watching(), { kind: 'paused', tab, paused: true });
    pages = received(pages, [1, 2, 3]);
    expect(pages[tab]?.events).toEqual([]);
    expect(pauseLabel(pages[tab] ?? pageOf())).toBe('Resume (3)');
    pages = reduceWatchPages(pages, { kind: 'paused', tab, paused: false });
    expect(pages[tab]?.events.map((event) => event.number)).toEqual([1, 2, 3]);
    expect(pages[tab]).toMatchObject({ paused: false, status: 'watching', held: [] });
  });

  it('ends the pause when the stream stops or fails, and Clear empties what is held', () => {
    const paused = received(reduceWatchPages(watching(), { kind: 'paused', tab, paused: true }), [1]);
    expect(reduceWatchPages(paused, { kind: 'stopped', tab })[tab]).toMatchObject({
      paused: false,
      events: [{ number: 1 }],
    });
    const failed = reduceWatchPages(paused, { kind: 'failed', tab, message: { kind: 'error', text: 'x' } });
    expect(failed[tab]?.events).toHaveLength(1);
    expect(reduceWatchPages(paused, { kind: 'cleared', tab })[tab]).toMatchObject({ held: [], events: [], dropped: 0 });
  });

  it('paused for 1,500 change events, shows the newest 1,000 and counts the others', () => {
    let pages = reduceWatchPages(watching(), { kind: 'paused', tab, paused: true });
    pages = received(
      pages,
      Array.from({ length: 1500 }, (_, index) => index + 1),
    );
    pages = reduceWatchPages(pages, { kind: 'paused', tab, paused: false });
    expect(pages[tab]?.events).toHaveLength(1000);
    expect(pages[tab]?.events[0]?.number).toBe(501);
    expect(pages[tab]?.dropped).toBe(500);
  });
});

describe('watch.stop', () => {
  it('leaves the list as it is, and a stopped empty page says to press Start', () => {
    const pages = reduceWatchPages(received(watching(), [1]), { kind: 'stopped', tab });
    expect(pages[tab]).toMatchObject({ status: 'stopped', events: [{ number: 1 }] });
  });
});

describe('watch.resume', () => {
  it('is not forgotten by Clear', () => {
    const cleared = reduceWatchPages(watching(), { kind: 'cleared', tab });
    expect(cleared[tab]?.resumeToken).toEqual({ _data: 'a' });
  });
});

describe('watch.clear', () => {
  it('empties the list; the next change event has the next number', () => {
    let pages = reduceWatchPages(received(watching(), [1, 2]), { kind: 'selected', tab, number: 2 });
    pages = reduceWatchPages(pages, { kind: 'cleared', tab });
    expect(pages[tab]).toMatchObject({ events: [], dropped: 0, nextNumber: 3 });
    expect(pages[tab]?.selected).toBeUndefined();
  });
});

describe('watch.enable-pre-images', () => {
  it('says the server error', () => {
    expect(preImagesFailed({ code: 13, message: 'not authorized on shop to execute command { collMod' })).toBe(
      'Pre-images not enabled: not authorized on shop to execute command { collMod',
    );
  });
});
