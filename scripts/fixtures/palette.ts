// Writes the JSON fixture of the Rust Go to tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/palette.ts core/features/tests/fixtures/palette
// then: npx prettier --write core/features/tests/fixtures/palette
/**
 * What Go to shows, what `palette.find-collections` and `palette.find-keys` send and read, and what `palette.open`
 * plans, as the TypeScript gives them on the connections of the cards, so that `core/features/src/palette` gives the
 * same JSON (`palette.json`).
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import * as findCollections from '../../src/features/palette/find-collections';
import * as findKeys from '../../src/features/palette/find-keys';
import { keysPart, open, view } from '../../src/features/palette/open';
import type { ScanProgress } from '../../src/features/palette/find-keys';
import { contextOf } from '../../test/unit/tab/harness';
import {
  cacheLocal,
  harness,
  keys,
  knowledgeOf,
  local,
  named,
  orders,
  staging,
  users,
} from '../../test/unit/palette/harness';

const folder = process.argv[process.argv.length - 1] ?? '.';
const out: Record<string, unknown> = {};
const replies = join(import.meta.dirname, '..', '..', 'test', 'fixtures', 'replies');
const recorded = (name: string): unknown => JSON.parse(readFileSync(join(replies, `${name}.json`), 'utf8'));

const context = contextOf(harness().state(), 'palette.find-collections');
out['databasesRequest'] = findCollections.request(context, { connection: 'local' });
out['collectionsRequest'] = findCollections.request(context, { connection: 'local', databases: ['crm', 'shop'] });
out['databases'] = findCollections.parse([recorded('mongodb-8.2-listDatabases')], { connection: 'local' });
out['collections'] = findCollections.parse([recorded('mongodb-8.2-listCollections')], {
  connection: 'local',
  databases: ['goto_shop'],
});
out['scanRequest'] = findKeys.request(context, {
  connection: 'cache-local',
  database: 3,
  pattern: '*sess*',
  cursor: '17',
});

const empty = harness();
out['firstUse'] = view({ state: empty.state(), knowledge: knowledgeOf(empty.state()), typed: '' });
out['zzzz'] = view({ state: empty.state(), knowledge: knowledgeOf(empty.state()), typed: 'zzzz' });

const h = harness();
h.connect(local.id);
h.connect(staging.id);
h.connect(cacheLocal.id);
h.makeCurrent(local.id);
await h.open(orders);
await h.open(users);
await h.open(keys(2));
await h.open({ kind: 'collection', connection: local.id, database: 'shop', collection: 'big_orders', view: true });
const knowledge = {
  ...knowledgeOf(h.state(), {
    [local.id]: [
      named('shop', 'orders'),
      named('shop', 'userOrders'),
      named('shop', 'fs', 'bucket'),
      named('shop', 'big_orders', 'view'),
      named('crm', 'orders'),
    ],
  }),
};
const withMore = {
  ...knowledge,
  collections: { ...knowledge.collections, [staging.id]: { names: [named('shop', 'orders')], more: true, at: 0 } },
};
out['recent'] = view({ state: h.state(), knowledge, typed: '' });
out['ord'] = view({ state: h.state(), knowledge: withMore, typed: '#ord' });
out['collectionsWhole'] = view({ state: h.state(), knowledge: withMore, typed: '#' });
out['tabs'] = view({ state: h.state(), knowledge, typed: '=' });
out['connections'] = view({ state: h.state(), knowledge, typed: '@' });
out['pages'] = view({ state: h.state(), knowledge, typed: '/mon' });
out['typeKeyName'] = view({ state: h.state(), knowledge, typed: ':' });

const place = { connection: cacheLocal.id, name: 'Cache local', database: 2 };
const bytes = (text: string): Uint8Array => new TextEncoder().encode(text);
const names = [bytes('session:b2'), bytes('user:session'), Uint8Array.from([0x6f, 0x72, 0x64, 0xff, 0x5c, 0x0a])];
const progress = (ended: ScanProgress['ended'], found: readonly Uint8Array[]): ScanProgress => ({
  calls: 5,
  cursor: '0',
  keys: found,
  ...(ended === undefined ? {} : { ended }),
});
const wanted = findKeys.wantedKeys(':sess');
if (wanted === undefined) {
  throw new Error(':sess is scanned.');
}
out['keysLooking'] = keysPart({ place, wanted, progress: progress(undefined, names) });
out['keysWhole'] = keysPart({ place, wanted, progress: progress('whole', names) });
out['keysNone'] = keysPart({ place, wanted, progress: progress('whole', []) });
out['keysStopped'] = keysPart({ place, wanted, progress: progress('stopped', names) });
out['keysFailed'] = keysPart({ place, wanted, progress: progress(undefined, names), error: 'NOAUTH' });
out['keysView'] = view({
  state: h.state(),
  knowledge,
  typed: ':sess',
  keys: { place, wanted, progress: progress('stopped', names) },
});
out['wanted'] = ['sess', 's', ':s', ':orders:4*', 'a*b', 'sess b2', '#sess', ': x', 'a[b]\\c'].map((typed) => [
  typed,
  findKeys.wantedKeys(typed) ?? null,
]);
out['countText'] = [0, 5, 999, 1000, 5000, 12345.6, 1234567, -1234567].map((count) => [
  count,
  findKeys.countText(count),
]);

const at = contextOf(h.state(), 'palette.open');
out['openCommands'] = open.plan(at, { args: 'commands' });
out['openTabs'] = open.plan(at, { args: 'tabs' });
out['openPrefix'] = open.plan(at, { args: { prefix: '#' } });
out['openNothing'] = open.plan(at, { args: null });

mkdirSync(folder, { recursive: true });
/** Bytes as the bridge writes them. */
const replacer = (_key: string, value: unknown): unknown =>
  value instanceof Uint8Array ? { __datardo_bytes: Buffer.from(value).toString('base64') } : value;
writeFileSync(join(folder, 'palette.json'), `${JSON.stringify(out, replacer, 1)}\n`, 'utf8');
