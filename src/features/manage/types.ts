/**
 * What the features of the manage area share in the window: a document of canonical Extended JSON, the namespace of a
 * collection, and the editor's text of a definition.
 */
import type { Json } from '../../shared/engine-request';
import { mongoshValue } from '../../shared/mongosh-value';

/** A document of JSON: an object that is not an array. */
export type JsonDocument = { readonly [key: string]: Json };

/** Whether a value is a document of JSON (not an array, not bytes). */
export function isDocument(value: unknown): value is JsonDocument {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && !(value instanceof Uint8Array);
}

/** `shop.orders`. */
export function namespaceOf(database: string, collection: string): string {
  return `${database}.${collection}`;
}

function fieldText(value: Json): string {
  if (!Array.isArray(value) || value.length === 0) {
    return mongoshValue(value);
  }
  const items = (value as readonly Json[]).map((item) => `    ${mongoshValue(item)}`);
  return `[\n${items.join(',\n')}\n  ]`;
}

function keyText(key: string): string {
  return /^[A-Za-z_$][\w$]*$/u.test(key) ? key : JSON.stringify(key);
}

/**
 * The text of a definition in the editor, in mongosh syntax, two-space indented: one field of the document per line,
 * and one item per line for an array of the first level (the stages of a pipeline); deeper values on one line.
 */
export function editorText(value: JsonDocument): string {
  const fields = Object.entries(value).map(([key, item]) => `  ${keyText(key)}: ${fieldText(item)}`);
  return fields.length === 0 ? '{}' : `{\n${fields.join(',\n')}\n}`;
}
