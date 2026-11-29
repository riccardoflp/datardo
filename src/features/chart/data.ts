/**
 * Feature: chart.data
 *
 * From the documents the aggregation of `chart.pipeline` returns, in canonical Extended JSON, to what is drawn: the
 * labels, the series and their values or points, the condition of each mark for `chart.filter-from-mark`, and the
 * line of the chart.
 */
import type { Json } from '../../shared/engine-request';
import { text } from './text';
import { isJsonDocument, type DateUnit } from './types';

/** One series of a Bar, Line or Pie: its name, its value for the filter, and a value per label. */
export interface ChartSeries {
  readonly name: string;
  /** The condition on the series field of a mark of this series; absent without a series field. */
  readonly condition?: Json;
  /** `null` where a Line has no point. */
  readonly values: readonly (number | null)[];
}

/** One series of a Scatter: its points, dates as their time. */
export interface ScatterSeries {
  readonly name: string;
  readonly points: readonly { readonly x: number; readonly y: number }[];
}

/** What is drawn. */
export interface ChartData {
  readonly kind: 'category' | 'scatter';
  /** The labels of the categories or of the ranges. */
  readonly labels: readonly string[];
  /** The condition on the first field of the mark of each label, in canonical Extended JSON. */
  readonly conditions: readonly Json[];
  readonly series: readonly ChartSeries[];
  readonly points: readonly ScatterSeries[];
  /** Whether an axis reads dates: the categories (or x) and y. */
  readonly xDates: boolean;
  readonly yDates: boolean;
  /** The line of the chart without its time: *3 categories*; empty when there is nothing to draw. */
  readonly summary: string;
  /** The text of the empty state, when there is nothing to draw. */
  readonly empty?: string;
}

const typedKeys = new Set([
  '$oid',
  '$date',
  '$numberLong',
  '$numberDecimal',
  '$numberInt',
  '$numberDouble',
  '$binary',
  '$uuid',
  '$regularExpression',
  '$timestamp',
  '$minKey',
  '$maxKey',
  '$symbol',
  '$code',
  '$undefined',
  '$dbPointer',
]);

/** The key of a value of a BSON type in Extended JSON (`$date`, `$oid`), or undefined for any other value. */
export function typedKey(value: Json | undefined): string | undefined {
  if (!isJsonDocument(value)) {
    return undefined;
  }
  const keys = Object.keys(value);
  const [first] = keys;
  return first !== undefined && typedKeys.has(first) && (keys.length === 1 || first === '$code') ? first : undefined;
}

/** A date as a label: by its unit, or without one as the day at midnight UTC, else with the time. */
export function dateLabel(time: number, unit?: DateUnit): string {
  const iso = new Date(time).toISOString();
  switch (unit) {
    case 'year':
      return iso.slice(0, 4);
    case 'month':
      return iso.slice(0, 7);
    case 'week':
    case 'day':
      return iso.slice(0, 10);
    case 'hour':
      return `${iso.slice(0, 10)} ${iso.slice(11, 16)}`;
    case undefined:
      return iso.endsWith('T00:00:00.000Z')
        ? iso.slice(0, 10)
        : iso
            .replace('T', ' ')
            .replace(/:00\.000Z$|\.000Z$/u, '')
            .replace(/Z$/u, '');
  }
}

function joined(...parts: readonly (string | undefined)[]): string {
  return parts.filter((part): part is string => part !== undefined && part !== '').join(' · ');
}

/** The line of the chart: what was drawn, the note about series, and the time, joined by ` · `. */
export function chartLine(data: ChartData, milliseconds: number): string {
  return joined(data.summary, text.line.time(milliseconds));
}
