/**
 * Feature: chart.filter-from-mark
 *
 * A click on a bar, a point of a line, a slice or a range adds its category, and its series, to the filter of the
 * query bar and shows the documents. The feature runs in the core (`core/features/src/chart/filter_from_mark.rs`); the
 * window keeps which marks can be clicked ({@link isClickable}).
 */
import type { ChartType } from './types';

/** Whether the marks of a chart can be clicked: a Bar, a Line, a Pie or a Histogram of the filter's documents. */
export function isClickable(type: ChartType, data: 'filter' | 'pipeline'): boolean {
  return type !== 'scatter' && data === 'filter';
}
