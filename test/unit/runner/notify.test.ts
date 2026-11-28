import { describe, expect, it } from 'vitest';
import { notifiesTheSystem } from '../../../src/features/runner/notify';
import { disabledBecause } from '../../../src/features/runner/refuse';

describe('runner.notify', () => {
  it('tells the system when work longer than 30 seconds ends while the window is not in front', () => {
    expect(notifiesTheSystem({ durationMs: 31_000, windowInFront: false, setting: true })).toBe(true);
    expect(notifiesTheSystem({ durationMs: 31_000, windowInFront: true, setting: true })).toBe(false);
    expect(notifiesTheSystem({ durationMs: 29_000, windowInFront: false, setting: true })).toBe(false);
    expect(notifiesTheSystem({ durationMs: 31_000, windowInFront: false, setting: false })).toBe(false);
  });
});

describe('runner.refuse', () => {
  it('says why a control that would certainly be refused is disabled', () => {
    expect(disabledBecause({ connection: 'Production', readOnly: true, connected: true })).toBe(
      'The connection Production is read-only.',
    );
    expect(disabledBecause({ connection: 'Local', readOnly: false, connected: false })).toBe('Local is not connected.');
    expect(disabledBecause({ connection: 'Local', readOnly: false, connected: true, view: 'totals' })).toBe(
      'totals is a view: it cannot be written to.',
    );
    expect(disabledBecause({ connection: 'Local', readOnly: false, connected: true })).toBeUndefined();
  });
});
