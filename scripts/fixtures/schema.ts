// Writes the JSON fixtures of the Rust schema tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/schema.ts core/features/tests/fixtures/schema
// then: npx prettier --write core/features/tests/fixtures/schema
/**
 * Writes the fixtures of the Rust port of `src/features/schema`: what the Schema section shows (`schema.show`'s
 * `view`) for states made of recorded and built samples, the plans of `schema.filter-from-value` for clicks, and what
 * `schema.sample` sends, as TypeScript does them.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { schemaSummary } from '../../src/features/schema/analyze';
import { plan as filterPlan } from '../../src/features/schema/filter-from-value';
import { request as sampleRequest } from '../../src/features/schema/sample';
import { view, type SchemaSectionState } from '../../src/features/schema/show';
import type { Json } from '../../src/shared/engine-request';
import type { Context } from '../../src/shared/feature';
import { connectionId, featureId, tabId } from '../../src/shared/ids';
import { initialState } from '../../src/shared/state';

const out = process.argv[process.argv.length - 1] ?? '.';
mkdirSync(out, { recursive: true });

function recorded(name: string): readonly Json[] {
  const path = join('test', 'fixtures', 'replies', `mongodb-8.2-schema-${name}-documents.json`);
  return JSON.parse(readFileSync(path, 'utf8')) as readonly Json[];
}

const int = (value: number): Json => ({ $numberInt: String(value) });

const local = {
  id: connectionId('c-local'),
  name: 'Local',
  engine: 'mongodb' as const,
  hosts: 'db1:27017',
  readOnly: false,
  keepsUndo: true,
  address: 'mongodb://ada@db1:27017/app',
  secrets: {
    connectionString: true,
    password: true,
    secretOptions: [],
    keyPassword: false,
    sshPassword: false,
    passphrase: false,
  },
};

function stateWithLocal(view = false, tab = false): Context['state'] {
  const connections = { ...initialState.connections, loaded: true, keychain: true, saved: [local] };
  const shows = { kind: 'collection' as const, connection: local.id, database: 'shop', collection: 'orders', view };
  const tabs = tab
    ? { ...initialState.tabs, tabs: [{ id: tabId('t1'), shows, lastActive: 0, loaded: true }], active: tabId('t1') }
    : initialState.tabs;
  return { ...initialState, connections, tabs };
}

function context(feature: string, inTab: boolean, onView = false): Context {
  return {
    feature: featureId(feature),
    now: Date.UTC(2026, 10, 18, 9),
    platform: 'windows',
    startedBy: 'user',
    target: inTab
      ? { kind: 'app' }
      : { kind: 'collection', connection: local.id, database: 'shop', collection: 'orders' },
    state: stateWithLocal(onView, inTab),
  };
}

function stateOf(documents: readonly Json[], more: Partial<SchemaSectionState> = {}): SchemaSectionState {
  return {
    size: 1000,
    expanded: [],
    running: false,
    invalidFilter: false,
    cancelled: false,
    view: false,
    result: { summary: schemaSummary(documents), outOf: documents.length, milliseconds: 12 },
    ...more,
  };
}

const worked = recorded('worked-example');
const ages = Array.from({ length: 100 }, (_, index) => ({ age: int(18 + Math.round((59 * index) / 99)) }));
const strings = Array.from({ length: 1200 }, (_, index) => ({ s: index < 2 ? 'same' : `v${String(index)}` }));
const dates = Array.from({ length: 30 }, (_, index) => ({
  at: { $date: { $numberLong: String(Date.UTC(2024, 0, 1 + index * 3, index % 2 === 0 ? 0 : 10, index)) } },
  price: { $numberDouble: String(index * 1.25) },
}));

const states: Record<string, SchemaSectionState> = {
  worked: stateOf(worked),
  'worked-expanded': stateOf(worked, { expanded: ['address', 'items', 'items[].sku'] }),
  'every-type': stateOf(recorded('every-type'), { view: true, size: 100 }),
  ages: stateOf(ages),
  strings: stateOf(strings, { running: true }),
  dates: stateOf(dates, { cancelled: true }),
  error: stateOf(worked, { error: 'not authorized on shop' }),
  invalid: stateOf(worked, { invalidFilter: true }),
  empty: { size: 10_000, expanded: [], running: false, invalidFilter: false, cancelled: false, view: false },
};

writeFileSync(
  join(out, 'views.json'),
  JSON.stringify(Object.entries(states).map(([name, state]) => ({ name, state, view: view(state) }))),
);

const clicks: readonly { readonly args: Json; readonly inTab: boolean }[] = [
  { args: { filter: '', path: 'status', click: { kind: 'value', value: 'paid' }, size: 100 }, inTab: true },
  {
    args: { filter: '{ status: "paid" }', path: 'age', click: { kind: 'range', from: int(15), to: int(20) } },
    inTab: false,
  },
  {
    args: { filter: '{ age: { $gte: 15, $lt: 20 } }', path: 'age', click: { kind: 'type', type: 'int' }, size: 10_000 },
    inTab: false,
  },
  { args: { filter: '{ b: 1, "2": 2 }', path: '1', click: { kind: 'value', value: 'x' } }, inTab: false },
  {
    args: { filter: '', path: 'items.sku', click: { kind: 'value', value: { $oid: '65f1c0de9a1b2c3d4e5f6a01' } } },
    inTab: true,
  },
  { args: { filter: '{ status: ', path: 'status', click: { kind: 'value', value: 'paid' } }, inTab: false },
  { args: { filter: '[1]', path: 'status', click: { kind: 'value', value: 'paid' } }, inTab: false },
  { args: { path: 'status' }, inTab: false },
  { args: { path: '', click: { kind: 'type', type: 'string' } }, inTab: false },
];

writeFileSync(
  join(out, 'filter-from-value.json'),
  JSON.stringify(
    clicks.map(({ args, inTab }) => ({
      args,
      inTab,
      outcome: filterPlan(context('schema.filter-from-value', inTab), { args }),
    })),
  ),
);

const samples: readonly { readonly args: Json; readonly inTab: boolean; readonly view: boolean }[] = [
  { args: {}, inTab: false, view: false },
  { args: { filter: '{ status: "paid" }', size: 100 }, inTab: false, view: false },
  { args: { filter: '', size: 10_000 }, inTab: true, view: true },
  { args: { filter: '{ at: { $gte: ISODate("2024-01-01") }, n: 3000000000 }', size: 5 }, inTab: true, view: false },
  { args: { filter: '{ status: ' }, inTab: false, view: false },
];

writeFileSync(
  join(out, 'sample.json'),
  JSON.stringify(
    samples.map(({ args, inTab, view: onView }) => ({
      args,
      inTab,
      view: onView,
      start: sampleRequest(context('schema.sample', inTab, onView), args),
    })),
  ),
);
