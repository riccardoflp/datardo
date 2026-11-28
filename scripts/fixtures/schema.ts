// Writes the JSON fixtures of the Rust schema tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/schema.ts core/features/tests/fixtures/schema
// then: npx prettier --write core/features/tests/fixtures/schema
/**
 * Writes the fixtures of the Rust port of `src/features/schema`: the plans of `schema.filter-from-value` for clicks,
 * and what `schema.sample` sends, as TypeScript does them.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { plan as filterPlan } from '../../src/features/schema/filter-from-value';
import { request as sampleRequest } from '../../src/features/schema/sample';
import type { Json } from '../../src/shared/engine-request';
import type { Context } from '../../src/shared/feature';
import { connectionId, featureId, tabId } from '../../src/shared/ids';
import { initialState } from '../../src/shared/state';

const out = process.argv[process.argv.length - 1] ?? '.';
mkdirSync(out, { recursive: true });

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
