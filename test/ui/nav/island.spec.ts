/**
 * The connection island as the board Home A of D90 draws it (`nav.connection-island`): one row, the dot, the name
 * over the state, then **Switch connection** and `⋯`, no taller than the two lines. Local is connected to a real
 * MongoDB.
 */
import { expect, test, type Locator } from '@playwright/test';
import type { StartedApp } from '../app';
import { startWithMongo, testMongo } from '../query/collection-app';

const mongo = testMongo();
const running: StartedApp[] = [];

test.beforeAll(async () => {
  test.setTimeout(180_000);
  await mongo.start(() => Promise.resolve());
});

test.afterAll(async () => {
  await mongo.stop();
});

test.afterEach(async () => {
  for (const started of running.splice(0)) {
    await started.close().catch((error: unknown) => {
      console.warn('Datardo was already closed:', error);
    });
  }
});

async function boxOf(locator: Locator): Promise<{ x: number; y: number; width: number; height: number }> {
  const box = await locator.boundingBox();
  if (box === null) {
    throw new Error('Not drawn.');
  }
  return box;
}

test.describe('nav.connection-island', () => {
  test('with Local connected the island is one row: the dot, Local over its state, Switch connection and ⋯; Switch connection opens the switcher', async () => {
    test.setTimeout(120_000);
    const started = await startWithMongo(mongo);
    running.push(started);
    const window = started.window;
    const island = window.locator('[data-feature="nav.connection-island@connection-island"]');
    await expect(island).toContainText(/MongoDB \d+\.\d+ · standalone/u);
    const lines = island.locator('[data-feature="nav.switch-connection@connection-island"][data-focus-first]');
    await expect(lines).toContainText('Local');
    const switcher = island.getByRole('button', { name: 'Switch connection' });
    const menu = island.getByRole('button', { name: 'Menu of Local' });
    await expect(switcher).toBeVisible();
    await expect(switcher).toHaveText('');
    const row = await boxOf(lines);
    const dot = await boxOf(lines.locator('[data-dot]'));
    const name = await boxOf(lines.getByText('Local', { exact: true }));
    const state = await boxOf(lines.getByText(/MongoDB \d/u));
    expect(dot.x).toBeLessThan(name.x);
    expect(name.y + name.height).toBeLessThanOrEqual(state.y + 1);
    for (const button of [switcher, menu]) {
      const box = await boxOf(button);
      expect(box.x).toBeGreaterThan(row.x + row.width - 1);
      expect(box.y).toBeGreaterThanOrEqual(row.y - 1);
      expect(box.y + box.height).toBeLessThanOrEqual(row.y + row.height + 1);
    }
    expect((await boxOf(switcher)).x).toBeLessThan((await boxOf(menu)).x);
    await switcher.click();
    await expect(window.getByRole('dialog', { name: 'Switch connection' })).toBeVisible();
  });
});
