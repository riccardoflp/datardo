import { at, local, task } from './harness';
import { describe, expect, it } from 'vitest';
import { nextTaskRun } from '../../../src/features/task/due';
import type { TaskState } from '../../../src/features/task/types';

const daily = task({ schedule: { kind: 'daily', time: '02:30' } });

function handled(lastSlot: number): TaskState {
  return { lastSlot, runs: [], outputs: [] };
}

describe('task.due', () => {
  it('gives the next run once a run is handled, and none for a disabled task', () => {
    const after = handled(at(2026, 11, 11, 2, 30));
    expect(local(nextTaskRun(daily, after))).toBe('2026-11-12 02:30');
    expect(nextTaskRun({ ...daily, enabled: false }, after)).toBeUndefined();
  });
});
