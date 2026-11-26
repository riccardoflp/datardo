import { describe, expect, it } from 'vitest';
import { plan, rememberDelayMs } from '../../../src/features/window/remember';
import { contextFor, planOf, startedWith } from './context';

describe('window.remember', () => {
  it('saves the size and place of the window in one app step', () => {
    const outcome = plan(
      contextFor('window.remember'),
      startedWith({ left: 200, top: 100, width: 1000, height: 700, maximized: false }),
    );
    expect(planOf(outcome).steps).toEqual([
      {
        kind: 'app',
        text: 'save the size and place of the window',
        action: 'window.save-placement',
        args: { left: 200, top: 100, width: 1000, height: 700, maximized: false },
      },
    ]);
    expect(planOf(outcome).danger).toEqual({ kind: 'none' });
    expect(rememberDelayMs).toBe(500);
  });

  it('started with nothing usable, saves nothing', () => {
    expect(planOf(plan(contextFor('window.remember'), startedWith({ left: 'x' }))).steps).toEqual([]);
  });
});
