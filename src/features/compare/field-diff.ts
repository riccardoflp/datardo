/**
 * Feature: compare.field-diff
 *
 * The fields in which two documents with the same `_id` differ, each with its value on the left and on the right (as
 * canonical Extended JSON, absent where that side lacks the field), the two BSON types when they are the only
 * difference, and the summary the list shows. The order of fields is never a row of a field: two documents that differ
 * only by it give the one row `(field order)`.
 */
import type { Json } from '../../shared/engine-request';
import { formattedValue } from '../query/format';
import { wrapperType, type JsonObject } from '../query/mongosh/ejson';

/** The path of the row of two documents that differ only by the order of their fields. */
export const fieldOrderPath = '(field order)';

/** One differing field. */
export interface FieldRow {
  /** The path with the index of array elements: `items.1.qty`. */
  readonly path: string;
  readonly left?: Json;
  readonly right?: Json;
  /** The two BSON types, when the values are written the same in relaxed form and differ by type. */
  readonly types?: readonly [string, string];
}

/** A value as its row shows it when only its type differs: a number of any type as a plain number (`1`). */
export function relaxedValueText(value: Json): string {
  const type =
    typeof value === 'object' && value !== null && !Array.isArray(value) ? wrapperType(value as JsonObject) : undefined;
  return type === 'int' || type === 'long' || type === 'double'
    ? String(Number(Object.values(value as JsonObject)[0]))
    : formattedValue(value, 'one-line');
}
