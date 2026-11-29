import { describe, expect, it } from 'vitest';
import { isSlow, latencyText } from '../../../src/features/nav/ping';

describe('nav.ping', () => {
  it('reads 0.4 ms as <1 ms, 4.4 ms as 4 ms, 1,240 ms as 1.2 s', () => {
    expect(latencyText(0.4)).toBe('<1 ms');
    expect(latencyText(4.4)).toBe('4 ms');
    expect(latencyText(1240)).toBe('1.2 s');
  });

  it('reads no answer when nothing came in time', () => {
    expect(latencyText(undefined)).toBe('no answer');
  });

  it('shows 500 ms or more in the warning color', () => {
    expect([isSlow(499), isSlow(500)]).toEqual([false, true]);
  });
});
