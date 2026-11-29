/**
 * The rewriting of a script (`playground.rewrite`), as written and as the runtime runs it in Node, whose context is
 * another realm than the runtime's: on the database `shop` of the card's worked examples, which answers here. The same
 * examples run in QuickJS in `core/playground/tests/script.rs`.
 */
import { describe, expect, it } from 'vitest';
import type { Json } from '../../../src/shared/engine-request';
import type { FromRun, PlaygroundCall, ToRun } from '../../../src/features/playground/runtime';
import { runScript } from '../../../src/main/playground/script';
import { rewrittenScript } from '../../../src/shared/playground/rewrite';
import { checkSync, finish, iterate } from '../../../src/shared/playground/waiting';

const int = (n: number): Json => ({ $numberInt: String(n) });

/** `items` with `{ _id: 1, n: 1, name: "pen" }` and `{ _id: 2, n: 2, name: "ink" }`, `stock` with `{ _id: 9, n: 9 }`. */
function shop(): Map<string, Json[]> {
  return new Map<string, Json[]>([
    [
      'items',
      [
        { _id: int(1), n: int(1), name: 'pen' },
        { _id: int(2), n: int(2), name: 'ink' },
      ],
    ],
    ['stock', [{ _id: int(9), n: int(9) }]],
  ]);
}

function matches(document: Json, filter: Json | undefined): boolean {
  const fields = Object.entries((filter ?? {}) as Record<string, Json>);
  return fields.every(
    ([name, value]) => JSON.stringify((document as Record<string, Json>)[name]) === JSON.stringify(value),
  );
}

/** What `shop` answers a call, as a server would. */
function answer(collections: Map<string, Json[]>, call: PlaygroundCall): Json {
  const documents = collections.get(call.collection ?? '') ?? [];
  if (call.on === 'database' && call.method === 'getCollectionNames') {
    return [...collections.keys()].sort();
  }
  switch (call.method) {
    case 'countDocuments':
      return int(documents.length);
    case 'findOne':
      return documents.find((each) => matches(each, call.arguments[0])) ?? null;
    case 'toArray':
      return documents.filter((each) => matches(each, call.cursor?.arguments[0]));
    case 'insertOne':
      collections.set(call.collection ?? '', [...documents, call.arguments[0] ?? null]);
      return { acknowledged: true };
    default:
      return null;
  }
}

interface Ran {
  readonly calls: PlaygroundCall[];
  /** For each call, how many calls sent before it were still waiting for their answer. */
  readonly waiting: number[];
  readonly printed: string[];
  readonly end: Extract<FromRun, { readonly kind: 'done' | 'failed' }>;
}

/** Runs a script on `shop`, each call answered once the calls of the same turn are sent. */
function run(source: string): Promise<Ran> {
  const script = rewrittenScript(source);
  if (script.kind !== 'rewritten') {
    throw new Error(script.message);
  }
  const collections = shop();
  const ran: Omit<Ran, 'end'> = { calls: [], waiting: [], printed: [] };
  let outstanding = 0;
  return new Promise((resolve) => {
    let receive: (message: ToRun) => void = () => undefined;
    receive = runScript({ code: script.code, database: 'shop', firstLine: 1 }, (message) => {
      switch (message.kind) {
        case 'call': {
          ran.calls.push(message.call);
          ran.waiting.push(outstanding);
          outstanding += 1;
          const value = answer(collections, message.call);
          setImmediate(() => {
            outstanding -= 1;
            receive({ kind: 'reply', id: message.id, value });
          });
          break;
        }
        case 'print':
          ran.printed.push(message.line);
          break;
        case 'done':
        case 'failed':
          resolve({ ...ran, end: message });
      }
    });
  });
}

async function valueOf(source: string): Promise<unknown> {
  const { end } = await run(source);
  if (end.kind !== 'done') {
    throw new Error(end.error.message);
  }
  return end.value;
}

const cannotWait = (call: string, place: string): string =>
  `${call} gives its result later, and ${place} cannot wait for it: move the call to a function or a method, which can.`;

describe('playground.rewrite', () => {
  it('runs the two scripts of Mongoster 0.11.0 notes on shop', async () => {
    const printed = await run(
      'db.getCollectionNames().forEach((name) => { db[name].find().toArray().forEach((d) => print(d)) })',
    );
    expect(printed.end.kind).toBe('done');
    expect(printed.printed).toEqual([
      '{ _id: 1, n: 1, name: "pen" }',
      '{ _id: 2, n: 2, name: "ink" }',
      '{ _id: 9, n: 9 }',
    ]);
    expect(
      await valueOf('function ids(name) { return db[name].find().toArray().map((d) => d._id) }\nids("items")'),
    ).toEqual({ kind: 'value', value: [int(1), int(2)] });
  });

  it('gives worked examples their results in a context of another realm', async () => {
    expect(await valueOf('[1, 2].map((n) => db.items.findOne({ n }).name)')).toEqual({
      kind: 'value',
      value: ['pen', 'ink'],
    });
    expect(await valueOf('[1, 2].reduce((sum, n) => sum + db.items.findOne({ n }).n, 10)')).toEqual({
      kind: 'value',
      value: int(13),
    });
    expect(
      await valueOf('function cmp(x, y) { return x.localeCompare(y) }\n["b", "c", "a"].sort((x, y) => cmp(x, y))'),
    ).toEqual({ kind: 'value', value: ['a', 'b', 'c'] });
    expect(
      await valueOf(
        '[[1, 2].map((x) => x + 1) instanceof Array, new Uint8Array([1]).map((x) => x) instanceof Uint8Array]',
      ),
    ).toEqual({
      kind: 'value',
      value: [true, true],
    });
    expect(await valueOf('const cmp = (a, b) => a - b; String(cmp)')).toEqual({
      kind: 'text',
      text: '(a, b) => a - b',
    });
  });

  it('sends the inserts of a forEach one after the other', async () => {
    const ran = await run('[1, 2, 3].forEach((n) => db.log.insertOne({ _id: n }))\ndb.log.find().toArray().length');
    expect(ran.end).toMatchObject({ kind: 'done', value: { kind: 'value', value: int(3) } });
    expect(ran.waiting).toEqual([0, 0, 0, 0]);
  });

  it('sends both finds of Promise.all with an async map before either answers', async () => {
    const ran = await run('Promise.all([1, 2].map(async (n) => db.items.findOne({ n })))');
    expect(ran.waiting).toEqual([0, 1]);
  });

  it('names the call and the place that cannot wait, on the line of the call', async () => {
    const ran = await run(
      'const count = (n) => db.items.findOne({ n }).n;\n[2, 1].sort((a, b) => count(a) - count(b))',
    );
    expect(ran.end).toMatchObject({
      kind: 'failed',
      error: { message: cannotWait('count(a)', 'the function given to sort()'), line: 2 },
    });
  });

  it('keeps each statement on its line, in a script of 1,000 lines', async () => {
    const lines = Array.from({ length: 996 }, (_, index) => `var x${index + 1} = db.items.countDocuments()`);
    lines.push('function f() {', 'throw new Error("after " + db.items.countDocuments())', '}', 'f()');
    const script = rewrittenScript(lines.join('\n'));
    expect(script.kind === 'rewritten' ? script.code.split('\n') : []).toHaveLength(1000);
    const ran = await run(lines.join('\n'));
    expect(ran.end).toMatchObject({ kind: 'failed', error: { message: 'after 2', line: 998 } });
  });

  it('gives the syntax error Unexpected token at line 1 for db.users.find({', () => {
    expect(rewrittenScript('db.users.find({')).toEqual({
      kind: 'syntax-error',
      message: 'Unexpected token',
      line: 1,
      column: 16,
    });
  });

  it('gives what a function that waited gives, at once when it met no promise', async () => {
    expect(finish({ d: true, v: 7 }, Promise.resolve())).toBe(7);
    expect(() => finish({ d: true, t: true, e: new RangeError('no') }, Promise.resolve())).toThrow(RangeError);
    const state = { v: 8 };
    await expect(finish(state, Promise.resolve())).resolves.toBe(8);
    expect(checkSync(3, 'f()', 'a getter')).toBe(3);
    expect(() => checkSync(Promise.resolve(3), 'f()', 'a getter')).toThrow(cannotWait('f()', 'a getter'));
    const cursor = { map: () => cursor };
    expect(iterate(cursor, 'map')).toBe(cursor);
  });
});
