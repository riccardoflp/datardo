// Writes the fixture of the Rust tests of backup.restore:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/backup-restore.ts core/features/tests/fixtures/backup
// then: npx prettier --write core/features/tests/fixtures/backup
/**
 * Writes what the TypeScript's `backup.restore` returns for the calls of `test/unit/backup/restore.test.ts` and
 * `restore-guards.test.ts`: each call's target, its answers, the state it runs on (`default`: Local, Production and
 * Staging; `quiet`: Local alone, which keeps no undo history) and the outcome, so that the Rust returns the same.
 * Then the messages that end a restore (`restoring/summary.ts`) for totals of each end.
 */
import { writeFileSync } from 'node:fs';
import type { Json } from '../../src/shared/engine-request';
import type { Answers, Plan } from '../../src/shared/feature';
import type { FedTotals } from '../../src/features/backup/types';
import { plan } from '../../src/features/backup/restore';
import { restoreSummary } from '../../src/features/backup/restoring/summary';
import type { Target } from '../../src/shared/target';
import { connection, contextOn, local, production, stateWith } from '../../test/unit/transfer/harness';

const out = process.argv[process.argv.length - 1] ?? '.';

const shop: Target = { kind: 'database', connection: local.id, database: 'shop' };
const scratch: Target = { kind: 'database', connection: local.id, database: 'scratch' };
const onLocal: Target = { kind: 'connection', connection: local.id };
const orders: Target = { kind: 'collection', connection: local.id, database: 'shop', collection: 'orders' };
const prodShop: Target = { kind: 'database', connection: production.id, database: 'shop' };

const ordersMeta = {
  options: { capped: true, size: { $numberInt: '4096' }, validator: { qty: { $gt: { $numberInt: '0' } } } },
  indexes: [
    { v: { $numberInt: '2' }, key: { _id: { $numberInt: '1' } }, name: '_id_' },
    { v: { $numberInt: '2' }, key: { at: { $numberInt: '-1' } }, name: 'at_-1', ns: 'shop.orders' },
  ],
  collectionName: 'orders',
  type: 'collection',
};

const archive = {
  databases: [
    {
      name: 'shop',
      collections: [
        { name: 'events', meta: { type: 'timeseries' }, size: 0 },
        { name: 'orders', meta: ordersMeta, size: 0 },
        { name: 'recent', meta: { options: { viewOn: 'orders', pipeline: [] }, indexes: [], type: 'view' }, size: 0 },
      ],
    },
  ],
};

const fromArchive: Answers = { kind: 'archive', path: 'D:\\b\\shop.agz', listing: archive };
const chosen = { ...fromArchive, 'collections-of-shop': ['orders', 'recent'] };
const bson = { path: 'D:\\dump\\shop\\orders.bson.gz', existing: { shop: [] } };
const two = {
  databases: [
    {
      name: 'shop',
      collections: [
        { name: 'carts', size: 0 },
        { name: 'orders', size: 0 },
      ],
    },
  ],
};
const crm = {
  ...fromArchive,
  listing: { databases: [{ name: 'crm', collections: [{ name: 'leads', size: 0 }] }, archive.databases[0]] },
};

function database(name: string, collections: readonly string[] = ['things']) {
  return { name, collections: collections.map((each) => ({ name: each, meta: { type: 'collection' }, size: 0 })) };
}

function dump(...databases: ReturnType<typeof database>[]): Answers {
  return { kind: 'archive', path: 'D:\\b\\dump.agz', listing: { databases } };
}

const ttlMeta = {
  indexes: [
    { v: { $numberInt: '2' }, key: { _id: { $numberInt: '1' } }, name: '_id_' },
    {
      v: { $numberInt: '2' },
      key: { at: { $numberInt: '1' } },
      name: 'at_ttl',
      expireAfterSeconds: { $numberInt: '60' },
    },
    { v: { $numberInt: '2' }, key: { sku: { $numberInt: '1' } }, name: 'sku_1' },
  ],
  collectionName: 'orders',
  type: 'collection',
};

const withTtl: Answers = {
  kind: 'archive',
  path: 'D:\\b\\shop.agz',
  listing: { databases: [{ name: 'shop', collections: [{ name: 'orders', meta: ttlMeta, size: 0 }] }] },
};
const existingOrders = { shop: [{ name: 'orders', kind: 'collection' }] };
const ttlAdd = { ...withTtl, existing: existingOrders, mode: 'add' };
const adminLogsShop = dump(database('admin'), database('logs'), database('shop'));
const adminShop = dump(database('admin'), database('shop'));
const adminOnly = dump(database('admin'));
const view = { name: 'orders', meta: { options: { viewOn: 'raw', pipeline: [] }, type: 'view' }, size: 0 };

/** A call: where, with what answers, on which state. */
interface Call {
  readonly target: Target;
  readonly answers: Answers;
  readonly state?: 'default' | 'quiet';
}

const calls: Readonly<Record<string, Call>> = {
  'read-only': { target: prodShop, answers: {} },
  'ask-kind': { target: shop, answers: {} },
  'ask-archive': { target: shop, answers: { kind: 'archive' } },
  'ask-folder': { target: shop, answers: { kind: 'folder' } },
  'dialog-closed': { target: shop, answers: { kind: 'archive', path: null } },
  'read-archive': { target: shop, answers: { kind: 'archive', path: 'D:\\b\\shop.agz' } },
  'read-folder': { target: shop, answers: { kind: 'folder', path: 'D:\\dump' } },
  unreadable: { target: shop, answers: { ...fromArchive, listing: { error: 'unexpected end of file' } } },
  empty: { target: shop, answers: { ...fromArchive, listing: { databases: [] } } },
  'no-backup': { target: shop, answers: { kind: 'folder', path: 'D:\\photos', listing: { databases: [] } } },
  'ask-collections': { target: shop, answers: fromArchive },
  'read-existing': { target: shop, answers: chosen },
  'ask-mode': { target: shop, answers: { ...chosen, existing: existingOrders } },
  drop: {
    target: shop,
    answers: { ...fromArchive, 'collections-of-shop': ['orders'], existing: existingOrders, mode: 'drop' },
  },
  add: { target: shop, answers: { ...fromArchive, 'collections-of-shop': ['orders'], existing: { shop: [] } } },
  'add-two': {
    target: shop,
    answers: { ...fromArchive, 'collections-of-shop': ['orders', 'recent'], existing: { shop: [] } },
  },
  quiet: {
    target: shop,
    answers: { ...fromArchive, 'collections-of-shop': ['orders'], existing: { shop: [] } },
    state: 'quiet',
  },
  'left-out': {
    target: shop,
    answers: {
      ...fromArchive,
      'collections-of-shop': ['events', 'orders', 'recent'],
      existing: { shop: [{ name: 'recent', kind: 'view' }] },
      mode: 'add',
    },
  },
  'bson-read': { target: orders, answers: bson },
  bson: {
    target: orders,
    answers: { ...bson, metadata: { 'D:\\dump\\shop\\orders.metadata.json.gz': ordersMeta } },
  },
  'archive-collection': { target: orders, answers: { path: 'D:\\b\\shop.agz', listing: two } },
  'ask-databases': { target: onLocal, answers: crm },
  'ask-name': { target: onLocal, answers: { ...crm, databases: ['crm'] } },
  'named-copy': { target: onLocal, answers: { ...crm, databases: ['crm'], 'database-name': 'crm_copy' } },
  'admin-asked': { target: onLocal, answers: adminLogsShop },
  'admin-planned': {
    target: onLocal,
    answers: { ...adminLogsShop, databases: ['logs', 'shop'], existing: { logs: [], shop: [] } },
  },
  'admin-shop-asked': { target: onLocal, answers: adminShop },
  'admin-shop-planned': { target: onLocal, answers: { ...adminShop, 'database-name': 'shop', existing: { shop: [] } } },
  'system-only': { target: onLocal, answers: dump(database('Config'), database('local')) },
  'admin-only-asked': { target: onLocal, answers: adminOnly },
  'admin-only-blank': { target: onLocal, answers: { ...adminOnly, 'database-name': '  ' } },
  'admin-only-named': { target: onLocal, answers: { ...adminOnly, 'database-name': 'restored' } },
  scratch: { target: scratch, answers: { ...adminOnly, existing: { scratch: [] } } },
  'ttl-read': { target: shop, answers: ttlAdd },
  'ttl-kept-off': { target: shop, answers: { ...ttlAdd, 'own-indexes': { 'shop.orders': [] } } },
  'ttl-created': { target: shop, answers: { ...withTtl, existing: { shop: [] } } },
  'ttl-dropped': { target: shop, answers: { ...withTtl, existing: existingOrders, mode: 'drop' } },
  'ttl-same': {
    target: shop,
    answers: {
      ...ttlAdd,
      'own-indexes': { 'shop.orders': [{ key: { at: 1 }, name: 'expires', expireAfterSeconds: 60 }] },
    },
  },
  'view-replaces': {
    target: shop,
    answers: {
      kind: 'archive',
      path: 'D:\\b\\shop.agz',
      listing: { databases: [{ name: 'shop', collections: [view] }] },
      existing: existingOrders,
      mode: 'drop',
    },
  },
};

const quiet = connection('c-local', 'Local', { keepsUndo: false });

function stateOf(call: Call) {
  return call.state === 'quiet' ? stateWith([quiet]) : stateWith();
}

const step = (namespace: string, read: number, inserted: number, more = {}) => ({
  database: namespace.split('.')[0] ?? '',
  collection: namespace.split('.').slice(1).join('.'),
  read,
  inserted,
  duplicates: 0,
  failed: 0,
  ...more,
});

/** Totals of a restore's end, by name. */
const totals: Readonly<Record<string, FedTotals>> = {
  done: {
    milliseconds: 1234,
    steps: [step('shop.orders', 3, 3), step('shop.carts', 0, 0), step('crm.leads', 2, 2)],
    indexes: { created: 2, failed: [] },
    ended: 'done',
    recorded: 2,
  },
  warned: {
    milliseconds: 500,
    steps: [
      step('shop.orders', 1500, 1200, {
        duplicates: 200,
        failed: 100,
        firstError: 'E11000 duplicate key',
        firstOtherError: 'Document failed validation',
      }),
    ],
    indexes: { created: 1, failed: [{ index: 'at_-1', on: 'orders', error: 'bad index' }] },
    ended: 'done',
    recorded: 1,
  },
  cancelled: {
    milliseconds: 900,
    steps: [step('shop.orders', 10, 10), step('shop.carts', 0, 0)],
    indexes: { created: 0, failed: [] },
    ended: 'cancelled',
    recorded: 0,
  },
  failed: {
    milliseconds: 900,
    steps: [step('shop.orders', 10, 10)],
    indexes: { created: 0, failed: [] },
    ended: 'failed',
    error: 'connection lost',
    recorded: 0,
  },
  'failed-at-once': {
    milliseconds: 10,
    steps: [step('shop.orders', 0, 0)],
    indexes: { created: 0, failed: [] },
    ended: 'failed',
    recorded: 0,
  },
};

const summaryTargets: Readonly<Record<string, Target>> = { shop, orders, onLocal, app: { kind: 'app' } };
const emptyPlan: Plan = {
  title: '',
  steps: [],
  danger: { kind: 'none' },
  undo: { cannot: '' },
  publishes: false,
  after: [],
};

const fixture = {
  calls: Object.fromEntries(
    Object.entries(calls).map(([name, call]) => [
      name,
      {
        target: call.target as unknown as Json,
        answers: call.answers as Json,
        state: call.state ?? 'default',
        outcome: plan(contextOn(call.target, 'backup.restore', stateOf(call)), call.answers) as unknown as Json,
      },
    ]),
  ),
  summaries: Object.fromEntries(
    Object.entries(totals).flatMap(([name, each]) =>
      Object.entries(summaryTargets).map(([where, target]) => [
        `${name}@${where}`,
        {
          target: target as unknown as Json,
          totals: each as unknown as Json,
          after: restoreSummary(contextOn(target, 'backup.restore', stateWith()), emptyPlan, each) as unknown as Json,
        },
      ]),
    ),
  ),
};

writeFileSync(`${out}/restore.json`, `${JSON.stringify(fixture, null, 2)}\n`);
