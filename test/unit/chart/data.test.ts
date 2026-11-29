import { describe, expect, it } from 'vitest';
import { chartLine, dateLabel, typedKey, type ChartData } from '../../../src/features/chart/data';

/** What is drawn, with the line `summary`. */
function drawn(summary: string): ChartData {
  return {
    kind: 'category',
    labels: [],
    conditions: [],
    series: [],
    points: [],
    xDates: false,
    yDates: false,
    summary,
  };
}

describe('chart.data', () => {
  it('ends the line of the chart with its time', () => {
    expect(chartLine(drawn('20 categories (the top 20)'), 31)).toBe('20 categories (the top 20) · 31 ms');
    expect(chartLine(drawn('1 category · 2 more series not shown (the 12 largest are).'), 31)).toBe(
      '1 category · 2 more series not shown (the 12 largest are). · 31 ms',
    );
  });

  it('writes the time alone when nothing was drawn', () => {
    expect(chartLine(drawn(''), 12)).toBe('12 ms');
  });

  it('labels a date by its unit, and without one as the day or with the time', () => {
    const time = Date.parse('2024-03-10T08:30:00.000Z');
    expect(dateLabel(time, 'month')).toBe('2024-03');
    expect(dateLabel(time, 'hour')).toBe('2024-03-10 08:30');
    expect(dateLabel(Date.parse('2024-03-10T00:00:00.000Z'))).toBe('2024-03-10');
    expect(dateLabel(time)).toBe('2024-03-10 08:30');
  });

  it('knows the values of a BSON type by their key', () => {
    expect(typedKey({ $date: '2024-03-10T00:00:00Z' })).toBe('$date');
    expect(typedKey({ $code: 'x', $scope: {} })).toBe('$code');
    expect(typedKey({ status: 'paid' })).toBeUndefined();
  });
});
