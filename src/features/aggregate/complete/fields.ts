/**
 * The fields suggested in a stage, as the query bar's suggestions take them: each dotted path with its BSON types,
 * the share of the documents (or of the objects holding it) that have it, and its most frequent values; the search
 * indexes of the collection; and the BSON type of a value in canonical Extended JSON. Ported from Mongoster's
 * `fieldHints` (`src/shared/complete.ts`).
 */
import type { Json } from '../../../shared/engine-request';

/** A value of a field and the number of times it was seen. */
export interface ValueCount {
  readonly value: Json;
  readonly count: number;
}

/** A field seen in the documents. */
export interface FieldHint {
  readonly path: string;
  /** Its BSON types, `string`, `int`, `objectId`…, in the order they were seen. */
  readonly types: readonly string[];
  /** The share of the documents (or of the objects holding it) that have the field, 0 to 1. */
  readonly ratio: number;
  /** Its most frequent values, ten at most, the most frequent first. */
  readonly values: readonly ValueCount[];
  /** Arrays of numbers only: their lengths, so that the `path` of `$vectorSearch` suggests it first. */
  readonly vector?: { readonly min: number; readonly max: number };
}

/** A search index of the collection, suggested in the `index` of `$search` and `$vectorSearch`. */
export interface SearchIndexHint {
  readonly name: string;
  /** `search` or `vectorSearch`. */
  readonly type: string;
  readonly status?: string;
}

const wrapperTypes: Readonly<Record<string, string>> = {
  $oid: 'objectId',
  $date: 'date',
  $numberInt: 'int',
  $numberLong: 'long',
  $numberDouble: 'double',
  $numberDecimal: 'decimal',
  $binary: 'binData',
  $regularExpression: 'regex',
  $timestamp: 'timestamp',
  $minKey: 'minKey',
  $maxKey: 'maxKey',
  $undefined: 'undefined',
  $code: 'javascript',
  $symbol: 'symbol',
  $dbPointer: 'dbPointer',
};

/** The BSON type of a value in canonical Extended JSON. */
export function bsonType(value: Json): string {
  if (value === null) {
    return 'null';
  }
  if (Array.isArray(value)) {
    return 'array';
  }
  if (typeof value === 'string') {
    return 'string';
  }
  if (typeof value === 'boolean') {
    return 'bool';
  }
  if (typeof value === 'number') {
    return Number.isInteger(value) ? 'int' : 'double';
  }
  const keys = Object.keys(value);
  const [first] = keys;
  const typed = first === undefined || !Object.hasOwn(wrapperTypes, first) ? undefined : wrapperTypes[first];
  return typed !== undefined && (keys.length === 1 || first === '$code') ? typed : 'object';
}
