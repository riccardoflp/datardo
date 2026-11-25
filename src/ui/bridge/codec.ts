/**
 * The values that JSON has no form for, as they cross the bridge to the Rust core (`core/shared/src/json.rs`): bytes
 * travel as `{ "__datardo_bytes": "<base64>" }` and a `bigint` as `{ "__datardo_bigint": "<digits>" }`. What the window
 * receives is decoded back into `Uint8Array` and `bigint`; what it sends is encoded into the tagged objects.
 */

/** The key of the tagged object that carries bytes. */
export const bytesTag = '__datardo_bytes';

/** The key of the tagged object that carries a `bigint`. */
export const bigintTag = '__datardo_bigint';

/** How many bytes are turned into characters at a time, under the limit of the arguments of a call. */
const chunkSize = 0x8000;

function toBase64(bytes: Uint8Array): string {
  let binary = '';
  for (let start = 0; start < bytes.length; start += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(start, start + chunkSize));
  }
  return btoa(binary);
}

function fromBase64(text: string): Uint8Array {
  const binary = atob(text);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

/** Whether a value is a plain object, as JSON makes them: not an array, not a class's instance. */
function isPlainObject(value: unknown): value is Readonly<Record<string, unknown>> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    return false;
  }
  const prototype: unknown = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

/** The text of a tagged object of one entry `{ [tag]: text }`, or undefined when the object is not one. */
function taggedText(object: Readonly<Record<string, unknown>>, tag: string): string | undefined {
  const keys = Object.keys(object);
  const text = object[tag];
  return keys.length === 1 && keys[0] === tag && typeof text === 'string' ? text : undefined;
}

/** The digits of a `bigint` as the core writes them: an optional minus, then digits. */
const bigintDigits = /^-?\d+$/;

/** What the window received from the core, with the tagged objects turned back into `Uint8Array` and `bigint`. */
export function decode(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(decode);
  }
  if (!isPlainObject(value)) {
    return value;
  }
  const bytes = taggedText(value, bytesTag);
  if (bytes !== undefined) {
    return fromBase64(bytes);
  }
  const digits = taggedText(value, bigintTag);
  if (digits !== undefined && bigintDigits.test(digits)) {
    return BigInt(digits);
  }
  return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, decode(inner)]));
}

/** What the window sends to the core, with `Uint8Array` and `bigint` turned into their tagged objects. */
export function encode(value: unknown): unknown {
  if (value instanceof Uint8Array) {
    return { [bytesTag]: toBase64(value) };
  }
  if (typeof value === 'bigint') {
    return { [bigintTag]: value.toString() };
  }
  if (Array.isArray(value)) {
    return value.map(encode);
  }
  if (!isPlainObject(value)) {
    return value;
  }
  return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, encode(inner)]));
}
