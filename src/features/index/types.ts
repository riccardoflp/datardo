/**
 * What the features of the index area share in the window: the indexes and search indexes as `index.list` and
 * `index.list-search` return them, and the values the user typed.
 */
import type { Json } from '../../shared/engine-request';

/** A document of JSON: an object that is not an array. */
export type JsonDocument = { readonly [key: string]: Json };

/** Whether a value is a document of JSON (not an array, not bytes). */
export function isDocument(value: unknown): value is JsonDocument {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && !(value instanceof Uint8Array);
}

/**
 * Text the user typed in mongosh syntax, as `query.parse` reads it in the caller: nothing typed, a value, or the
 * parse error.
 */
export type ParsedText =
  | { readonly kind: 'empty' }
  | { readonly kind: 'value'; readonly value: Json }
  | { readonly kind: 'invalid'; readonly message: string };

/** An input of a dialog in mongosh syntax: the text as typed and what it reads as. */
export interface TextInput {
  readonly text: string;
  readonly parsed: ParsedText;
}

/** A value as text: a string as it is, anything else as JSON. */
export function jsonText(value: unknown): string {
  return typeof value === 'string' ? value : JSON.stringify(value === undefined ? null : value);
}

/** Nothing typed. */
export const emptyInput: TextInput = { text: '', parsed: { kind: 'empty' } };

/** The input that shows a value: its text in mongosh syntax, and the value itself. */
export function inputOf(text: string, value: Json): TextInput {
  return { text, parsed: { kind: 'value', value } };
}

const numberWrappers = new Set(['$numberInt', '$numberLong', '$numberDouble']);

/** A number of canonical Extended JSON as a plain number, when it is one exactly; `undefined` otherwise. */
function plainNumber(value: JsonDocument): number | undefined {
  const [key, ...rest] = Object.keys(value);
  const inner = key === undefined ? undefined : value[key];
  if (rest.length > 0 || key === undefined || !numberWrappers.has(key) || typeof inner !== 'string') {
    return undefined;
  }
  const number = Number(inner);
  return Number.isFinite(number) && (key !== '$numberLong' || Number.isSafeInteger(number)) ? number : undefined;
}

/**
 * A value of canonical Extended JSON with its numbers written plainly (`{ "$numberInt": "1" }` is `1`), as relaxed
 * Extended JSON writes them; dates, ids, decimals and the numbers JSON cannot hold exactly keep their wrapper.
 */
export function relaxedValue(value: Json): Json {
  if (Array.isArray(value)) {
    return (value as readonly Json[]).map(relaxedValue);
  }
  if (!isDocument(value)) {
    return value;
  }
  const number = plainNumber(value);
  if (number !== undefined) {
    return number;
  }
  const keys = Object.keys(value);
  return keys.length === 1 && (keys[0] === '$date' || keys[0] === '$oid') ? value : mapValues(value);
}

function mapValues(value: JsonDocument): JsonDocument {
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, relaxedValue(item)]));
}

/** The keys and the options of an index, as `createIndex` takes them; values relaxed. */
export interface IndexDefinition {
  readonly keys: JsonDocument;
  readonly options: JsonDocument;
}

/** The uses one member counts. */
export interface MemberUsage {
  readonly shard?: string;
  readonly host: string;
  readonly uses: number;
  /** When its counter started, in milliseconds since 1970. */
  readonly since?: number;
}

/** How far a build is: done and total of its phase. */
export interface BuildProgress {
  readonly done: number;
  readonly total: number;
  readonly phase?: string;
}

/** An index of the collection, as `index.list` returns it. */
export interface IndexInfo {
  readonly name: string;
  readonly key: JsonDocument;
  /** Every other option as the server reports it, relaxed (`v`, `unique`, `expireAfterSeconds`, …). */
  readonly options: JsonDocument;
  readonly size?: number;
  readonly uses?: number;
  readonly since?: number;
  /** Only when more than one member reports uses. */
  readonly members?: readonly MemberUsage[];
  readonly building: boolean;
  readonly progress?: BuildProgress;
}

/** The sizes of the collection, summed over the shards; absent when they could not be read. */
export interface IndexTotals {
  readonly documents?: number;
  readonly dataSize?: number;
  readonly indexSize?: number;
}

/** What `index.list` returns. */
export interface IndexList {
  readonly indexes: readonly IndexInfo[];
  readonly totals: IndexTotals;
}

/** The two types of search index. */
export type SearchIndexType = 'search' | 'vectorSearch';

/** The state of one host of a search index (`statusDetail`). */
export interface SearchHost {
  readonly host: string;
  readonly status?: string;
  readonly queryable?: boolean;
  readonly message?: string;
  /** The status of the new definition being built beside the main one. */
  readonly staged?: string;
}

/** A search index of the collection, as `index.list-search` returns it. */
export interface SearchIndexInfo {
  readonly name: string;
  /** `search`, `vectorSearch`, or what the server says. */
  readonly type: string;
  readonly status?: string;
  readonly queryable?: boolean;
  readonly definition: JsonDocument;
  readonly message?: string;
  readonly hosts?: readonly SearchHost[];
}

/** What `index.list-search` returns: the indexes, a server without search, or an error. */
export type SearchIndexList =
  | { readonly kind: 'indexes'; readonly indexes: readonly SearchIndexInfo[] }
  | { readonly kind: 'unsupported'; readonly message: string }
  | { readonly kind: 'error'; readonly message: string };

/** A field of the documents sampled, as `query.autocomplete` gives it to the search index dialog. */
export interface SampledField {
  readonly path: string;
  /** Its BSON types: `string`, `int`, `object`, `array`, … */
  readonly types: readonly string[];
  /** The share of the documents that have it, from 0 to 1. */
  readonly ratio?: number;
  /** For arrays of numbers only: the shortest and longest seen. */
  readonly vector?: { readonly min: number; readonly max: number };
}

/** A whole number with a comma every three digits and the word after it, singular for 1: `1,204 uses`. */
export function counted(value: number, one: string, many: string): string {
  const digits = String(Math.trunc(Math.abs(value))).replace(/\B(?=(\d{3})+(?!\d))/gu, ',');
  return `${value < 0 ? '-' : ''}${digits} ${value === 1 ? one : many}`;
}
