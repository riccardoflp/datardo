/**
 * The part `playgrounds` of the app's state, and the entries other areas give a playground (the tab's menu, **Cancel**
 * on the status line).
 */
import { describe, expect, it } from 'vitest';
import { view as statusLine } from '../../../src/features/nav/status-line';
import { view as tabMenu } from '../../../src/features/tab/menu';
import { connectionId, featureId, tabId, type WorkId } from '../../../src/shared/ids';
import { reduce } from '../../../src/shared/state';
import { reducePlaygrounds, type PlaygroundsState, type RunResult } from '../../../src/shared/state/playgrounds';
import { input } from '../nav/inputs';
import { firstTab, playgroundOf, playgroundTabOf, stateOf } from './context';

const result = (more: Partial<RunResult> = {}): RunResult => ({
  title: 'Playground 1',
  connectionName: 'Local',
  database: 'shop',
  durationMs: 3,
  value: { kind: 'none' },
  output: [],
  ...more,
});

const run = {
  tab: firstTab,
  title: 'Playground 1',
  connection: connectionId('local'),
  connectionName: 'Local',
  database: 'shop',
  startedAt: 0,
  firstLine: 1,
};

function opened(text = 'db.orders.find()'): PlaygroundsState {
  return reducePlaygrounds({}, { slice: 'playgrounds', type: 'opened', playground: playgroundOf(text) });
}

describe('playground.show', () => {
  it('marks the line a run failed on until the text changes or another run starts', () => {
    let state = reducePlaygrounds(opened(), { slice: 'playgrounds', type: 'run-started', run });
    state = reducePlaygrounds(state, {
      slice: 'playgrounds',
      type: 'run-ended',
      tab: firstTab,
      result: result({ error: { message: 'x is not defined', line: 2 } }),
    });
    expect(state[firstTab]?.failedLine).toBe(2);
    expect(state[firstTab]?.run).toBeUndefined();
    const sameText = reducePlaygrounds(state, {
      slice: 'playgrounds',
      type: 'edited',
      tab: firstTab,
      text: 'db.orders.find()',
      selection: { from: 0, to: 2 },
    });
    expect(sameText[firstTab]?.failedLine).toBe(2);
    const typed = reducePlaygrounds(state, { slice: 'playgrounds', type: 'edited', tab: firstTab, text: 'db.x' });
    expect(typed[firstTab]?.failedLine).toBeUndefined();
    const again = reducePlaygrounds(state, { slice: 'playgrounds', type: 'run-started', run });
    expect(again[firstTab]?.failedLine).toBeUndefined();
  });

  it('marks no line after a run that was stopped', () => {
    const started = reducePlaygrounds(opened(), { slice: 'playgrounds', type: 'run-started', run });
    const stopped = reducePlaygrounds(started, {
      slice: 'playgrounds',
      type: 'run-ended',
      tab: firstTab,
      result: result({ stopped: true, error: { message: 'Cancelled.', line: 1 } }),
    });
    expect(stopped[firstTab]?.failedLine).toBeUndefined();
    expect(stopped[firstTab]?.result?.stopped).toBe(true);
  });

  it('keeps a playground whose tab closed while it ran until its run ends, then forgets it', () => {
    const started = reducePlaygrounds(opened(), { slice: 'playgrounds', type: 'run-started', run });
    const closed = reducePlaygrounds(started, { slice: 'playgrounds', type: 'closed', tab: firstTab });
    expect(closed[firstTab]?.closed).toBe(true);
    expect(
      reducePlaygrounds(closed, { slice: 'playgrounds', type: 'run-ended', tab: firstTab, result: result() }),
    ).toEqual({});
  });

  it('forgets a playground whose tab closed when it was not running', () => {
    expect(reducePlaygrounds(opened(), { slice: 'playgrounds', type: 'closed', tab: firstTab })).toEqual({});
  });
});

describe('playground.target', () => {
  it('moves a tab whose connection changed to the end of the group of its new connection', () => {
    const other = connectionId('c-other');
    const tabs = [
      playgroundTabOf(firstTab, 'Playground 1'),
      {
        ...playgroundTabOf(tabId('t2'), 'Playground 2'),
        shows: { kind: 'playground', connection: other, title: 'Playground 1' },
      },
      {
        ...playgroundTabOf(tabId('t3'), 'Playground 3'),
        shows: { kind: 'playground', connection: other, title: 'Playground 2' },
      },
    ] as const;
    const state = stateOf({ tabs: [...tabs] });
    const moved = reduce(state, {
      slice: 'tabs',
      type: 'shows-changed',
      tab: firstTab,
      shows: { kind: 'playground', connection: other, title: 'Playground 3' },
    });
    expect(moved.tabs.tabs.map((tab) => tab.id)).toEqual(['t2', 't3', 't1']);
    expect(moved.tabs.tabs[2]?.shows).toEqual({ kind: 'playground', connection: other, title: 'Playground 3' });
  });
});

describe('playground.save', () => {
  it('offers Save as… in the menu of a playground tab, and not in the menu of another tab', () => {
    const state = stateOf({ tabs: [playgroundTabOf(firstTab, 'Playground 1')] });
    const entries = tabMenu(state, firstTab).flatMap((entry) => (entry.kind === 'item' ? [entry] : []));
    expect(entries.at(-1)).toMatchObject({
      label: 'Save as…',
      element: 'playground.save@tab-menu',
      feature: 'playground.save',
      args: { tab: firstTab, as: true },
    });
  });
});

describe('playground.stop', () => {
  it('gives Cancel on the status line of a run the element of Stop', () => {
    const work = {
      id: 'w1' as WorkId,
      feature: featureId('playground.run'),
      title: 'Running Playground 1…',
      started: 0,
    };
    expect(statusLine(input({ work: [work] })).work).toMatchObject({
      kind: 'one',
      cancel: 'Cancel',
      cancelElement: 'playground.stop@status-line',
    });
  });
});
