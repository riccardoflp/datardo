import { describe, expect, it } from 'vitest';
import { isOffered } from '../../../src/features/advisor/commands';
import { intentOf } from '../../../src/features/palette/run-command';
import { tabId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import { local, monitorState, production } from '../monitor/context';

function withAdvisorTab(connection = local, database: string | null = 'shop'): AppState {
  const state = monitorState();
  const shows = {
    kind: 'page',
    connection: connection.id,
    page: 'advisor',
    title: 'Index advisor · shop',
    ...(database === null ? {} : { database }),
  } as const;
  const tab = { id: tabId('t-advisor'), shows, lastActive: 0, loaded: true };
  return { ...state, tabs: { ...state.tabs, tabs: [tab], active: tab.id } };
}

describe('advisor.turn-on-profiler', () => {
  it('Go to offers Turn on the profiler on an Index advisor tab of a database, not on a read-only connection', () => {
    expect(isOffered(withAdvisorTab(), 'advisor.turn-on-profiler')).toBe(true);
    expect(isOffered(withAdvisorTab(local, null), 'advisor.turn-on-profiler')).toBe(false);
    expect(isOffered(withAdvisorTab(production), 'advisor.turn-on-profiler')).toBe(false);
    expect(isOffered(monitorState(), 'advisor.turn-on-profiler')).toBe(false);
  });
});

describe('advisor.show', () => {
  it('Go to opens the Index advisor of the current connection', () => {
    const state = monitorState();
    expect(isOffered(state, 'advisor.show')).toBe(true);
    expect(intentOf(state, 'advisor.show')).toMatchObject({ target: { kind: 'connection', connection: local.id } });
  });
});
