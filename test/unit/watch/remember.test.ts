import { describe, expect, it } from 'vitest';
import { reduceWatchPages } from '../../../src/features/watch/page/state';
import { readMemory } from '../../../src/features/tab/types';
import { orders, tab } from './page';

describe('watch.visible-events', () => {
  it('keeps what the page remembers in the tab, across a restart', () => {
    const memory = { filter: '{}', fullDocument: false, hiddenTypes: ['update', 'bogus'], search: 'x' };
    expect(readMemory({ watch: memory })).toEqual({
      watch: { filter: '{}', fullDocument: false, hiddenTypes: ['update'], search: 'x' },
    });
    expect(readMemory({ watch: { filter: 3 } })).toBeUndefined();
  });

  it('applies what was remembered to the page', () => {
    const opened = reduceWatchPages({}, { kind: 'opened', tab, watched: orders });
    const pages = reduceWatchPages(opened, { kind: 'remembered', tab, memory: { search: 'paid' } });
    expect(pages[tab]?.search).toBe('paid');
  });
});

describe('watch.show', () => {
  it('keeps the version of the server the page was opened on', () => {
    const opened = reduceWatchPages({}, { kind: 'opened', tab, watched: orders });
    const pages = reduceWatchPages(opened, { kind: 'server-version', tab, version: '8.2.1' });
    expect(pages[tab]?.serverVersion).toBe('8.2.1');
  });
});
