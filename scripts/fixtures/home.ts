// Writes the JSON fixture of the Rust Home tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/home.ts core/features/tests/fixtures/home
// then: npx prettier --write core/features/tests/fixtures/home
/**
 * What Home shows and what the Operations of the Home area plan, as the TypeScript gives them on the connections of
 * the cards, so that `core/features/src/home` gives the same JSON (`home.json`).
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { feature as forgetRecent } from '../../src/features/home/forget-recent';
import { view as jumpBackIn } from '../../src/features/home/jump-back-in';
import { open as showHome, view as homeView } from '../../src/features/home/show';
import { contextOf } from '../../test/unit/tab/harness';
import { harness, keys, local, orders, saved, users } from '../../test/unit/palette/harness';

const folder = process.argv[process.argv.length - 1] ?? '.';
const out: Record<string, unknown> = {};

const production = saved('production', 'Production', 'mongodb', {
  folder: 'Live',
  color: 'red',
  readOnly: true,
  hosts: 'db1.example.com:27017,db2.example.com:27017',
  ssh: { host: 'bastion.example.com', port: 22, username: 'deploy', authentication: 'agent' },
});
const stagingDev = saved('staging', 'Staging', 'mongodb', { folder: 'Dev', hosts: 'staging.example.com:27017' });
const cacheLocal = saved('cache-local', 'Cache local', 'redis');
const cards = [production, stagingDev, local, cacheLocal];

out['welcome'] = homeView({ state: harness([]).state(), typed: '' });

const h = harness(cards);
await h.open(orders);
await h.open(users);
await h.open(keys());
await h.open({ kind: 'playground', connection: local.id, title: 'report.js', file: '/work/report.js' });
h.holder.dispatch({ slice: 'tabs', type: 'closed', tab: h.tab('orders').id, at: 0 });
h.holder.dispatch({ slice: 'tabs', type: 'closed', tab: h.tab('report.js').id, at: 0 });
out['home'] = homeView({ state: h.state(), typed: '' });
out['filtered'] = homeView({ state: h.state(), typed: 'cache' });
out['jumpBackIn'] = jumpBackIn(h.state());

const context = (feature: string): ReturnType<typeof contextOf> => contextOf(h.state(), feature);
const key = jumpBackIn(h.state())?.items.find((item) => item.title === 'users')?.key ?? '';
out['forget'] = forgetRecent.plan(context('home.forget-recent'), { args: { key } });
out['forgetMissing'] = forgetRecent.plan(context('home.forget-recent'), { args: { key: 'nothing' } });
out['clear'] = forgetRecent.plan(context('home.forget-recent'), { args: { all: true } });
out['engine'] = showHome.plan(context('home.show'), { args: { engine: 'redis' } });
out['collapse'] = showHome.plan(context('home.show'), { args: { folder: 'Live', collapsed: true } });
out['expand'] = showHome.plan(context('home.show'), { args: { folder: 'Live', collapsed: false } });
out['show'] = showHome.plan(context('home.show'), { args: null });

mkdirSync(folder, { recursive: true });
writeFileSync(join(folder, 'home.json'), `${JSON.stringify(out, null, 1)}\n`, 'utf8');
