import { afterEach, describe, expect, it, vi } from 'vitest';
import { linesText, timeText, view as logView } from '../../../src/features/runner/log';
import { elapsedText, view as progressView } from '../../../src/features/runner/progress';
import { connectionId, featureId, type WorkId } from '../../../src/shared/ids';
import { reduce, initialState } from '../../../src/shared/state';
import type { LogLine, Work } from '../../../src/shared/state/runner';

afterEach(() => {
  vi.useRealTimers();
});

function work(more: Partial<Work> = {}): Work {
  return { id: 'w1' as WorkId, feature: featureId('test.count'), title: 'Count documents', started: 0, ...more };
}

describe('runner.progress', () => {
  it('counts the work running for the status line, and says nothing when there is none', () => {
    expect(progressView({ work: [], now: 0 }).status).toBeUndefined();
    expect(progressView({ work: [work()], now: 0 }).status).toBe('1 task running');
    expect(
      progressView({ work: [work(), work({ id: 'w2' as WorkId }), work({ id: 'w3' as WorkId })], now: 0 }).status,
    ).toBe('3 tasks running');
  });

  it('shows the title, the connection, the time since it started and the progress of each item', () => {
    const shown = progressView({
      work: [work({ connection: connectionId('local'), done: 4000, total: 10_000, unit: 'documents' })],
      now: 125_000,
      connectionName: () => 'Local',
    });
    expect(shown.items[0]).toMatchObject({
      title: 'Count documents',
      connection: 'Local',
      elapsed: '2 min 5 s',
      progress: '4,000 of 10,000 documents',
      fraction: 0.4,
      cancellable: true,
    });
    expect(elapsedText(3_780_000)).toBe('1 h 3 min');
  });

  it('shows what a long app step says of itself, in place of the count of its steps', () => {
    const shown = progressView({ work: [work({ detail: '1.2 MB of 4.0 MB', done: 0, total: 1 })], now: 0 });
    expect(shown.items[0]).toMatchObject({ progress: '1.2 MB of 4.0 MB' });
  });

  it('says why an item cannot be cancelled in place of Cancel', () => {
    const [item] = progressView({ work: [work({ cannotCancel: 'Already sent to the server.' })], now: 0 }).items;
    expect(item).toMatchObject({ cancellable: false, cannotCancel: 'Already sent to the server.' });
  });

  it('keeps an item that failed, with its error, until it is dismissed', () => {
    let state = reduce(initialState, { slice: 'runner', type: 'work-started', work: work() });
    state = reduce(state, {
      slice: 'runner',
      type: 'work-changed',
      id: 'w1' as WorkId,
      work: { error: 'The disk is full.' },
    });
    const view = progressView({ work: state.runner.work, now: 0 });
    expect(view.items[0]).toMatchObject({ error: 'The disk is full.', cancellable: false });
    expect(view.status).toBeUndefined();
    state = reduce(state, { slice: 'runner', type: 'work-ended', id: 'w1' as WorkId });
    expect(state.runner.work).toEqual([]);
  });
});

function line(id: number, more: Partial<LogLine> = {}): LogLine {
  return {
    id,
    time: 0,
    source: 'document.delete',
    kind: 'step',
    text: `[document.delete] step ${String(id)}`,
    ...more,
  };
}

describe('runner.log', () => {
  const lines = [
    line(1, { connection: 'Local' }),
    line(2, { kind: 'outcome', connection: 'Local' }),
    line(3, { source: 'MCP', kind: 'refusal', text: '[MCP] refused: find/read-only' }),
    line(4, { source: 'key.delete', kind: 'error', connection: 'Cache', text: '[key.delete] failed: OOM' }),
  ];

  it('filters by source, connection, kind and text', () => {
    const shown = (filter: Parameters<typeof logView>[0]['filter']): number[] =>
      logView({ log: lines, filter }).lines.map((item) => item.id);
    expect(shown({ text: '' })).toEqual([1, 2, 3, 4]);
    expect(shown({ text: '', source: 'MCP' })).toEqual([3]);
    expect(shown({ text: '', connection: 'Local' })).toEqual([1, 2]);
    expect(shown({ text: '', kind: 'steps' })).toEqual([1, 2]);
    expect(shown({ text: '', kind: 'refusals' })).toEqual([3]);
    expect(shown({ text: '', kind: 'errors' })).toEqual([4]);
    expect(shown({ text: 'oom' })).toEqual([4]);
    expect(logView({ log: lines, filter: { text: '' } })).toMatchObject({
      sources: ['document.delete', 'MCP', 'key.delete'],
      connections: ['Local', 'Cache'],
      empty: false,
    });
  });

  it('has the time to the millisecond, the connection, the source and the text of each line', () => {
    const time = new Date(2026, 0, 2, 14, 3, 27, 512).getTime();
    expect(timeText(time)).toBe('14:03:27.512');
    expect(linesText([line(1, { time, connection: 'Local' })])).toBe(
      '14:03:27.512\tLocal\tdocument.delete\t[document.delete] step 1',
    );
  });

  it('keeps the last 5,000 lines', () => {
    let state = initialState;
    const entries = Array.from({ length: 5003 }, (_, index) => ({
      time: index,
      source: 'test.feature',
      kind: 'info' as const,
      text: String(index),
    }));
    state = reduce(state, { slice: 'runner', type: 'logged', lines: entries });
    expect(state.runner.log).toHaveLength(5000);
    expect(state.runner.log[0]?.id).toBe(4);
  });

  it('empties the Log with Clear, and goes on numbering the lines', () => {
    let state = reduce(initialState, {
      slice: 'runner',
      type: 'logged',
      lines: [{ time: 0, source: 'a', kind: 'info', text: 'a' }],
    });
    state = reduce(state, { slice: 'runner', type: 'log-cleared' });
    expect(state.runner.log).toEqual([]);
    state = reduce(state, {
      slice: 'runner',
      type: 'logged',
      lines: [{ time: 0, source: 'a', kind: 'info', text: 'b' }],
    });
    expect(state.runner.log[0]?.id).toBe(2);
  });
});
