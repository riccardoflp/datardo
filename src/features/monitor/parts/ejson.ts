/**
 * How the Monitor page and the Index advisor read the replies of MongoDB: canonical Extended JSON from the engine
 * (`{ $numberInt: "7" }`, `{ $date: { $numberLong: "…" } }`), and relaxed Extended JSON from the lines of the server
 * log (`7`, `{ $date: "2026-11-17T13:02:11.000Z" }`). Every reader takes both, so that one rule reads a profiler
 * document and a log line alike.
 */
import type { Json } from '../../../shared/engine-request';

/** A JSON object, as a reader of replies sees it. */
export type JsonRecord = Readonly<Record<string, Json>>;

/** Whether a value is an object (not an array, not null). */
export function isRecord(value: unknown): value is JsonRecord {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && !(value instanceof Uint8Array);
}

/** The object a value is, or an empty one. */
export function recordOf(value: unknown): JsonRecord {
  return isRecord(value) ? value : {};
}

/** The keys of canonical Extended JSON that wrap a value of a BSON type. */
const wrapperKeys = new Set([
  '$oid',
  '$date',
  '$numberInt',
  '$numberLong',
  '$numberDouble',
  '$numberDecimal',
  '$binary',
  '$regularExpression',
  '$timestamp',
  '$minKey',
  '$maxKey',
  '$symbol',
  '$code',
  '$dbPointer',
  '$undefined',
  '$uuid',
  '$regex',
]);

/** Whether a value is a value of a BSON type written as Extended JSON, not a document: `{ $oid: "…" }`. */
export function isTypedValue(value: unknown): value is JsonRecord {
  if (!isRecord(value)) {
    return false;
  }
  const keys = Object.keys(value);
  const [first] = keys;
  if (keys.length === 2 && '$code' in value && '$scope' in value) {
    return true;
  }
  if (keys.length === 2 && '$regex' in value && '$options' in value) {
    return true;
  }
  return keys.length === 1 && first !== undefined && wrapperKeys.has(first);
}

/** A number, from a plain number or a number of Extended JSON (`Int32`, `Long`, `Double`, `Decimal128`). */
export function numberOf(value: unknown): number | undefined {
  if (typeof value === 'number') {
    return Number.isFinite(value) ? value : undefined;
  }
  if (!isRecord(value)) {
    return undefined;
  }
  const written = value['$numberInt'] ?? value['$numberLong'] ?? value['$numberDouble'] ?? value['$numberDecimal'];
  if (typeof written !== 'string') {
    return undefined;
  }
  const number = Number(written);
  return Number.isFinite(number) ? number : undefined;
}

/** An instant in milliseconds since 1970, from a date of Extended JSON, an ISO text or a number of milliseconds. */
export function dateOf(value: unknown): number | undefined {
  if (typeof value === 'string') {
    const parsed = Date.parse(value);
    return Number.isNaN(parsed) ? undefined : parsed;
  }
  if (!isRecord(value) || !('$date' in value)) {
    return undefined;
  }
  const inner = value['$date'];
  return typeof inner === 'string' ? dateOf(inner) : numberOf(inner);
}

/** A value with the numbers of Extended JSON written as plain numbers: how index keys and sorts are compared. */
export function plainNumbers(value: Json): Json {
  const number = isTypedValue(value) ? numberOf(value) : undefined;
  if (number !== undefined) {
    return number;
  }
  if (Array.isArray(value)) {
    return (value as readonly Json[]).map(plainNumbers);
  }
  if (isRecord(value) && !isTypedValue(value)) {
    const entries = Object.entries<Json>(value);
    return Object.fromEntries(entries.map(([key, item]) => [key, plainNumbers(item)]));
  }
  return value;
}

/** Whether two values are the same JSON, field order included. */
export function sameJson(one: unknown, other: unknown): boolean {
  return JSON.stringify(one ?? null) === JSON.stringify(other ?? null);
}
