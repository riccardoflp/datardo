// Writes the JSON fixture of the Rust test of search.show: node scripts/run-ts.mjs "$PWD" scripts/fixtures/search-show.ts core/features/tests/fixtures/search
// then: npx prettier --write core/features/tests/fixtures/search
/**
 * What the Search documents page shows and what `search.show` plans, as the TypeScript gives them, so that
 * `core/features/src/search/show.rs` gives the same JSON (`show.json`).
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { runAfter, startRun } from '../../src/features/search/model/run';
import { scanEnded, scanFailed, scanned, startScan } from '../../src/features/search/scan';
import { plan, view } from '../../src/features/search/show';
import { wanted } from '../../src/features/search/text';
import { firstInput, type SearchInput } from '../../src/features/search/types';
import { contextOn, int, local } from '../../test/unit/search/context';

const folder = process.argv[process.argv.length - 1] ?? '.';
const out: Record<string, unknown> = {};

const mario = { wanted: wanted('mario', 'contains', false), fieldNames: false };
const typed: SearchInput = { ...firstInput, text: 'mario', database: 'shop', collections: ['orders'], read: 1000 };
const orders = { database: 'shop', collection: 'orders', view: false, estimate: 50_000 };
const secret = { database: 'shop', collection: 'secret', view: false };
const found = scanEnded(
  scanned(
    startScan(orders),
    [
      { _id: int(1), name: 'mario rossi' },
      { _id: int(2), name: 'x' },
    ],
    mario,
  ),
  1000,
);
const denied = scanFailed(startScan(secret), 'not authorized');
const listed = runAfter(startRun(1, typed, 1000), {
  kind: 'listed',
  search: 1,
  collections: [orders, secret],
  excluded: 1,
  at: 1100,
});
const run = [found, denied].reduce(
  (each, scan, index) => runAfter(each, { kind: 'scanned', search: 1, index, scan, at: 2500 }),
  listed,
);
const page = {
  connection: local.id,
  input: typed,
  databases: ['crm', 'shop'],
  collections: [
    { name: 'orders', view: false },
    { name: 'recent', view: true },
  ],
  readOnly: false,
  folded: [],
};
out['first'] = view(page);
out['searched'] = view({ ...page, run, selected: { key: 'shop.orders', idText: '1' } });

const context = contextOn('search.show');
const collection = { kind: 'collection', connection: local.id, database: 'shop', collection: 'orders' } as const;
out['rail'] = plan(context, { args: {} });
out['node'] = plan(contextOn('search.show', collection), { args: {} });
out['tool'] = plan(contextOn('search.show', undefined, 'mcp'), {
  args: { search: { text: ' mario ', regex: true, database: 'shop', collections: ['orders', 3], read: 10000 } },
});
out['none'] = plan(contextOn('search.show', { kind: 'app' }), { args: {} });
out['run'] = plan(context, { args: { tab: 't1', run: { text: 'mario', read: 7 } } });
out['stop'] = plan(context, { args: { tab: 't1', stop: true } });
out['choices'] = plan(context, { args: { choices: { text: 'mario', database: 'shop' } } });

mkdirSync(folder, { recursive: true });
writeFileSync(join(folder, 'show.json'), `${JSON.stringify(out, null, 1)}\n`, 'utf8');
