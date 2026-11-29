import { describe, expect, it } from 'vitest';
import { isClickable } from '../../../src/features/chart/filter-from-mark';

describe('chart.filter-from-mark', () => {
  it('does nothing for a chart of a pipeline or a Scatter', () => {
    expect(isClickable('bar', 'pipeline')).toBe(false);
    expect(isClickable('scatter', 'filter')).toBe(false);
    expect(isClickable('pie', 'filter')).toBe(true);
  });
});
