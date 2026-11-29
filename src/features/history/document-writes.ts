/**
 * Feature: history.document-writes
 *
 * The key an `_id` is matched by ({@link idKey}), which is the same for the `_id` values MongoDB holds equal: `1`, `1.0`
 * and `NumberLong(1)` are one `_id`. The core turns the oplog entries into the writes they made to a document
 * (`core/features/src/history/document_writes.rs`).
 */
import type { Json } from '../../shared/engine-request';
import { isRecord, isTypedObject } from './types';

const numberKeys: readonly string[] = ['$numberInt', '$numberLong', '$numberDouble'];

/** A number's text that is the same for equal values of `Int32`, `Int64` and `Double`. */
function numberText(key: string, digits: string): string {
  if (key === '$numberLong' && /^-?\d+$/u.test(digits)) {
    return BigInt(digits).toString();
  }
  const number = Number(digits);
  if (Number.isInteger(number) && Math.abs(number) > Number.MAX_SAFE_INTEGER) {
    return BigInt(number).toString();
  }
  return Object.is(number, -0) ? '0' : String(number);
}

/** The value with its numbers by value, the order of its fields kept. */
function byValue(value: Json): Json {
  if (Array.isArray(value)) {
    return (value as readonly Json[]).map(byValue);
  }
  if (!isRecord(value)) {
    return value;
  }
  const [key] = Object.keys(value);
  const inner = key === undefined ? undefined : value[key];
  if (Object.keys(value).length === 1 && key !== undefined && numberKeys.includes(key) && typeof inner === 'string') {
    return { $number: numberText(key, inner) };
  }
  if (isTypedObject(value)) {
    return value;
  }
  return Object.fromEntries(Object.entries(value).map(([name, item]) => [name, byValue(item)]));
}

/** The key of an `_id`: the same text for the `_id` values MongoDB holds equal. */
export function idKey(id: Json): string {
  return JSON.stringify(byValue(id));
}
