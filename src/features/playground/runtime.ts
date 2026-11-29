/**
 * Feature: playground.runtime
 *
 * The names a script has: `db`, collections with the methods of mongosh, cursors, the BSON types, and printing, and
 * nothing else of Datardo or of the system. The process of a run (`core/playground/js`) builds the objects: each
 * method that reaches the database becomes a {@link PlaygroundCall} sent to the core, which checks it
 * (`playground.writes`) and answers it. Ported from Mongoster's `src/playground/shell.ts` (`Shell`, `ShellCursor`,
 * `ShellMongo`, `helpers`).
 */
import type { CursorCall } from './runtime/calls';
import { collectionMethods, cursorReads, cursorShapes, databaseMethods, missingOnAggregation } from './runtime/methods';
import { text } from './text';

export type { CursorCall, FromRun, PlaygroundCall, RunStart, ToRun } from './runtime/calls';
export { callRequest, resultDocuments } from './runtime/calls';
export { printedLine, type Printed, type PrintLayout } from './runtime/printing';

/** The BSON types a script has. */
export const bsonTypes: readonly string[] = [
  'ObjectId',
  'ISODate',
  'NumberLong',
  'NumberInt',
  'Int32',
  'Double',
  'NumberDecimal',
  'Decimal128',
  'UUID',
  'BinData',
  'Timestamp',
  'MinKey',
  'MaxKey',
  'Code',
  'EJSON',
];

/** What a script never has: no module system, no process, no timers, no files and no network. */
export const absentNames: readonly string[] = [
  'require',
  'module',
  'exports',
  'process',
  'global',
  'Buffer',
  'fetch',
  'XMLHttpRequest',
  'WebSocket',
  'setTimeout',
  'setInterval',
  'setImmediate',
  'clearTimeout',
  'clearInterval',
  'clearImmediate',
  'queueMicrotask',
  'importScripts',
];

/** What `use(name)` answers: the new database and `switched to db <name>`, or the script's error. */
export type UseAnswer =
  | { readonly kind: 'switched'; readonly database: string; readonly reply: string }
  | { readonly kind: 'error'; readonly message: string };

/** `use("shop")` → `switched to db shop`; `use()` with anything but a name → *use(): the database name is a string*. */
export function useDatabase(name: unknown): UseAnswer {
  return typeof name === 'string' && name !== ''
    ? { kind: 'switched', database: name, reply: text.runtime.switched(name) }
    : { kind: 'error', message: text.runtime.useName };
}

/**
 * Whether a cursor has a method: those of shaping and reading; an aggregation's cursor lacks some, and the call
 * throws *cursor.hint() is not available on this cursor*.
 */
export function cursorMethodProblem(cursor: Pick<CursorCall, 'of'>, method: string): string | undefined {
  const known = cursorShapes.includes(method) || cursorReads.includes(method);
  const missing = cursor.of === 'aggregate' && missingOnAggregation.has(method);
  return known && !missing ? undefined : text.runtime.notOnCursor(method);
}

/** Whether a name of `db` is one of its methods; any other is the collection of that name (`db.orders`). */
export function isDatabaseMethod(name: string, inSession: boolean): boolean {
  return databaseMethods.includes(name) || (inSession && name === 'getSession');
}

/** Whether a name of a collection is one of its methods; any other is a collection with a dotted name. */
export function isCollectionMethod(name: string): boolean {
  return collectionMethods.includes(name);
}

/** The name of a collection reached through another: `db.logs.archive`, `db.system.views`. */
export function dottedCollection(collection: string, name: string): string {
  return `${collection}.${name}`;
}
