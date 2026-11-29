/**
 * Feature: mcp.read-data
 *
 * `datardo.mcp.readData` decides whether the AI may read documents, field values and the values of Redis keys. Off,
 * the eight tools that return them (`explain_query` among them) are neither listed nor callable, and the tools that
 * stay give no value by another way: query shapes, Redis commands with `?` for every argument, titles of the undo
 * history without their values, validators as field names and types, view pipelines and partial filters as their
 * shapes, and a MongoDB server's error as its code and code name, since the server quotes the values it failed on.
 * The names of databases, collections, fields, indexes and keys are structure, not data, and stay.
 */
import type { Json } from '../../shared/engine-request';
import type { SettingsState } from '../../shared/state/settings';
import { isJsonObject, isOperatorObject, isSubdocument, numberOf } from '../query/mongosh/ejson';
import { formattedValue, keyText } from '../query/format';
import { setting } from '../settings/read';
import type { McpSettings } from './types';

/** The settings of the server, read again at every request: no restart is needed. */
export function mcpSettings(settings: SettingsState): McpSettings {
  return {
    enabled: setting(settings, 'datardo.mcp.enabled'),
    port: setting(settings, 'datardo.mcp.port'),
    readData: setting(settings, 'datardo.mcp.readData'),
  };
}

/** What stands for a value. */
export const hiddenValue = '?';

const logical = new Set(['$and', '$or', '$nor']);

function shapeOfEntry(key: string, value: Json): string {
  if (logical.has(key) && Array.isArray(value)) {
    return `[ ${(value as readonly Json[]).map((each) => shapeOf(each)).join(', ')} ]`;
  }
  if (isOperatorObject(value) || (key.startsWith('$') && isSubdocument(value))) {
    return shapeOf(value);
  }
  return hiddenValue;
}

/**
 * A query, a sort-free filter or an update as its shape: the keys and the operators kept, every value written `?`.
 * `{ status: "paid", total: { $gt: 100 } }` → `{ status: ?, total: { $gt: ? } }`;
 * `{ $set: { email: "ada@example.com" } }` → `{ $set: { email: ? } }`.
 */
export function shapeOf(value: Json): string {
  if (!isJsonObject(value) || !isSubdocument(value)) {
    return hiddenValue;
  }
  const entries = Object.entries(value);
  if (entries.length === 0) {
    return '{}';
  }
  return `{ ${entries.map(([key, each]) => `${keyText(key)}: ${shapeOfEntry(key, each)}`).join(', ')} }`;
}

/** The `$jsonSchema` keywords that say a type or a size, not a value a document can have: kept as they are. */
const schemaKept: ReadonlySet<string> = new Set([
  'bsonType',
  'type',
  'required',
  'minItems',
  'maxItems',
  'minLength',
  'maxLength',
  'minProperties',
  'maxProperties',
  'uniqueItems',
]);

/** The keywords whose value maps names to schemas. */
const schemaMaps: ReadonlySet<string> = new Set(['properties', 'patternProperties']);

/** The keywords whose value is a schema or a list of schemas, followed inside. */
const schemaNested: ReadonlySet<string> = new Set(['items', 'allOf', 'anyOf', 'oneOf', 'not', 'additionalProperties']);

/** A type name, a size or a switch: what the kept keywords hold. */
function isPlainWord(value: Json): boolean {
  return (
    typeof value === 'string' ||
    typeof value === 'number' ||
    typeof value === 'boolean' ||
    numberOf(value) !== undefined
  );
}

function keptText(value: Json): string {
  if (isPlainWord(value)) {
    return formattedValue(value, 'one-line');
  }
  if (Array.isArray(value) && (value as readonly Json[]).every(isPlainWord)) {
    return `[${(value as readonly Json[]).map((each) => formattedValue(each, 'one-line')).join(', ')}]`;
  }
  return hiddenValue;
}

function schemaEntry(key: string, value: Json): string {
  if (schemaKept.has(key)) {
    return `${keyText(key)}: ${keptText(value)}`;
  }
  if (schemaMaps.has(key) && isJsonObject(value)) {
    const fields = Object.entries(value).map(([name, each]) => `${keyText(name)}: ${schemaShape(each)}`);
    return `${keyText(key)}: ${fields.length === 0 ? '{}' : `{ ${fields.join(', ')} }`}`;
  }
  return `${keyText(key)}: ${schemaNested.has(key) ? schemaShape(value) : hiddenValue}`;
}

/**
 * A `$jsonSchema` with its field names, types and sizes: `properties`, `patternProperties`, `bsonType`, `type`,
 * `required` and the sizes stay; `items`, `allOf`, `anyOf`, `oneOf`, `not` and `additionalProperties` are followed
 * inside; `enum`, `pattern`, the bounds, `description` and any other keyword become `?`.
 */
export function schemaShape(schema: Json): string {
  if (Array.isArray(schema)) {
    return `[${(schema as readonly Json[]).map((each) => schemaShape(each)).join(', ')}]`;
  }
  if (typeof schema === 'boolean') {
    return String(schema);
  }
  if (!isJsonObject(schema)) {
    return hiddenValue;
  }
  const entries = Object.entries(schema).map(([key, value]) => schemaEntry(key, value));
  return entries.length === 0 ? '{}' : `{ ${entries.join(', ')} }`;
}
