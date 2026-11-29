import { describe, expect, it } from 'vitest';
import { reduceWatchPages } from '../../../src/features/watch/page/state';
import { orders, tab } from './page';

describe('watch.visible-events', () => {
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
