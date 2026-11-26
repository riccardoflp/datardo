// Writes the JSON fixtures of the Rust tab tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/tab-plans.ts core/features/tests/fixtures/tab
/**
 * The outcomes of the Operations of the tab area and the view of the strip, as the TypeScript gives them on the tabs
 * of the cards, so that the modules of `core/features/src/tab` give the same JSON (`plans.json`).
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { feature as closeFeature, changesQuestion } from '../../src/features/tab/close';
import { feature as closeMany } from '../../src/features/tab/close-many';
import { feature as collapseGroup } from '../../src/features/tab/collapse-group';
import { feature as open } from '../../src/features/tab/open';
import { feature as reopen } from '../../src/features/tab/reopen';
import { feature as reorder } from '../../src/features/tab/reorder';
import { feature as restore } from '../../src/features/tab/restore';
import { view as strip } from '../../src/features/tab/strip';
import { contextOf, fourTabs, harness, local, orders } from '../../test/unit/tab/harness';

const folder = process.argv[process.argv.length - 1] ?? '.';
const out: Record<string, unknown> = {};

const h = await fourTabs();
await h.start(collapseGroup, { connection: 'cache-local' });
out['strip'] = strip(h.state());

const one = harness([local]);
out['openPlayground'] = open.plan(contextOf(one.state(), 'tab.open'), {
  args: { shows: { kind: 'playground', connection: 'local', title: '' }, section: 'Run', background: true },
});
const asked = { shows: JSON.parse(JSON.stringify(orders)) as unknown, memory: { query: '{}' }, section: 'Indexes' };
out['openNew'] = open.plan(contextOf(one.state(), 'tab.open'), { args: asked });
await one.open(orders);
out['openSame'] = open.plan(contextOf(one.state(), 'tab.open'), { args: asked });

out['question'] = changesQuestion('orders · 7', 'changes:tab-1');

const closing = await fourTabs();
closing.holder.dispatch({ slice: 'tabs', type: 'changed', tab: closing.tab('orders').id, section: 'Indexes' });
out['closeMany'] = closeMany.plan(contextOf(closing.state(), 'tab.close-many'), {
  args: { which: 'connection', connection: 'local' },
});
out['reorder'] = reorder.plan(contextOf(closing.state(), 'tab.reorder'), { args: 'left' });
await closing.start(closeFeature, { tab: closing.tab('orders').id });
out['reopen'] = reopen.plan(contextOf(closing.state(), 'tab.reopen'), {});
out['collapse'] = collapseGroup.plan(contextOf(closing.state(), 'tab.collapse-group'), {
  args: { connection: 'local', collapsed: true },
});
out['keepDraft'] = restore.plan(contextOf(closing.state(), 'tab.restore'), {
  args: { tab: closing.tab('users').id, draft: { text: 'a', original: 'b' } },
});
out['saveSession'] = restore.plan(contextOf(closing.state(), 'tab.restore'), { args: 'save' });

mkdirSync(folder, { recursive: true });
writeFileSync(join(folder, 'plans.json'), `${JSON.stringify(out, null, 1)}\n`, 'utf8');
