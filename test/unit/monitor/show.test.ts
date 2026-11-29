import { describe, expect, it } from 'vitest';
import { commands } from '../../../src/features/monitor/commands';
import {
  defaultAuto,
  firstSection,
  isAutoRefreshDue,
  isLatestReply,
  readsOf,
  sendRequest,
  view,
} from '../../../src/features/monitor/show';
import { local } from './context';

function readNames(reads: ReturnType<typeof readsOf>): readonly string[] {
  return reads.map((each) => `${each.key} ${each.read}`);
}

describe('monitor.show', () => {
  it('has Monitor and a command per section in Go to', () => {
    expect(commands.map((command) => [command.id, command.title])).toEqual([
      ['monitor.show', 'Monitor'],
      ['monitor.show:operations', 'Monitor: Operations'],
      ['monitor.show:slow-queries', 'Monitor: Slow queries'],
      ['monitor.show:stats', 'Monitor: Stats'],
      ['monitor.show:replication', 'Monitor: Replication'],
      ['monitor.show:sharding', 'Monitor: Sharding'],
    ]);
  });

  it('starts on Operations with Auto at 5 s, and reads the databases once when it opens', () => {
    expect(firstSection).toBe('operations');
    expect(defaultAuto).toBe(5);
    expect(readNames(readsOf('operations', 'opened', { connection: local.id }))).toEqual([
      'databases monitor.read-database-stats',
      'operations monitor.read-operations',
    ]);
    expect(readNames(readsOf('operations', 'auto', { connection: local.id }))).toEqual([
      'operations monitor.read-operations',
    ]);
  });

  it('reads every 5 seconds while the tab is active and the window visible, and never with Auto Off', () => {
    const clock = { auto: 5, lastReadAt: 1000, tabActive: true, windowVisible: true } as const;
    expect(isAutoRefreshDue(clock, 5999)).toBe(false);
    expect(isAutoRefreshDue(clock, 6000)).toBe(true);
    expect(isAutoRefreshDue({ ...clock, tabActive: false }, 60_000)).toBe(false);
    expect(isAutoRefreshDue({ ...clock, windowVisible: false }, 60_000)).toBe(false);
    expect(isAutoRefreshDue({ ...clock, auto: 0 }, 60_000)).toBe(false);
  });

  it('sends serverStatus alone at an automatic refresh of Stats, and the statistics too with Refresh', () => {
    const input = { connection: local.id, statsDatabase: 'shop' };
    expect(readNames(readsOf('stats', 'auto', input))).toEqual(['server-status monitor.read-server-status']);
    expect(readNames(readsOf('stats', 'refresh', input))).toEqual([
      'server-status monitor.read-server-status',
      'database-stats monitor.read-database-stats',
      'collection-stats monitor.read-collection-stats',
    ]);
  });

  it('reads the sharded cluster without the commands per collection at an automatic refresh', () => {
    const [auto] = readsOf('sharding', 'auto', { connection: local.id });
    const [chosen] = readsOf('sharding', 'chosen', { connection: local.id });
    expect(auto?.args).toMatchObject({ full: false });
    expect(chosen?.args).toMatchObject({ full: true });
  });

  it('drops a reply to a request older than the last one sent for the same part', () => {
    const first = sendRequest({}, 'operations');
    const second = sendRequest(first.requests, 'operations');
    expect(isLatestReply(second.requests, 'operations', first.number)).toBe(false);
    expect(isLatestReply(second.requests, 'operations', second.number)).toBe(true);
    expect(isLatestReply(second.requests, 'slow-queries', first.number)).toBe(false);
  });

  it('shows Read-only in the status line and the sentence of the writing controls on Production', () => {
    const shown = view({
      connection: { name: 'Production', readOnly: true },
      section: 'operations',
      auto: 5,
      loading: false,
    });
    expect(shown.status).toBe('Read-only');
    expect(shown.readOnly).toBe('The connection Production is read-only.');
  });

  it('shows the section bar, Auto with Off, 2 s, 5 s and 15 s, and Refresh', () => {
    const shown = view({ connection: { name: 'Local', readOnly: false }, section: 'stats', auto: 5, loading: true });
    expect(shown.sectionBar.map((each) => [each.label, each.chosen, each.element])).toEqual([
      ['Operations', false, 'monitor.operations@section-bar'],
      ['Slow queries', false, 'monitor.slow-queries@section-bar'],
      ['Stats', true, 'monitor.stats@section-bar'],
      ['Replication', false, 'monitor.replication@section-bar'],
      ['Sharding', false, 'monitor.sharding@section-bar'],
    ]);
    expect(shown.toolbar.auto.choices.map((choice) => choice.label)).toEqual(['Off', '2 s', '5 s', '15 s']);
    expect(shown.toolbar.refresh).toBe('Refresh');
    expect(shown.status).toBeUndefined();
    expect(shown.loading).toBe(true);
  });
});
