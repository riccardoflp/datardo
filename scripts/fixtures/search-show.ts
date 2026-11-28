// Writes the JSON fixture of the Rust test of search.show: node scripts/run-ts.mjs "$PWD" scripts/fixtures/search-show.ts core/features/tests/fixtures/search
// then: npx prettier --write core/features/tests/fixtures/search
/**
 * What `search.show` plans, as the TypeScript gives it, so that `core/features/src/search/show.rs` gives the same JSON
 * (`show.json`).
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { plan } from '../../src/features/search/show';
import { contextOn, local } from '../../test/unit/search/context';

const folder = process.argv[process.argv.length - 1] ?? '.';
const out: Record<string, unknown> = {};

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
