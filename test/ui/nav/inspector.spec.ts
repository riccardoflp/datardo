/**
 * The inspector island beside a collection tab (`nav.inspector`, D91): shown only while something is selected, so that
 * with nothing selected the main island takes its room. Each test starts Datardo with a connection to a MongoDB
 * server seeded with `shop.orders`.
 */
import { expect, test, type Page } from '@playwright/test';
import type { StartedApp } from '../app';
import { documentRows, openCollection, startWithMongo, testMongo } from '../query/collection-app';

const mongo = testMongo();
const running: StartedApp[] = [];

test.beforeAll(async () => {
  test.setTimeout(180_000);
  await mongo.start(async (db) => {
    await db('shop')
      .collection('orders')
      .insertMany(Array.from({ length: 3 }, (_each, index) => ({ n: index, status: 'paid' })));
  });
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

async function openOrders(): Promise<Page> {
  const started = await startWithMongo(mongo);
  running.push(started);
  await started.window.setViewportSize({ width: 1440, height: 900 });
  await openCollection(started.window, 'shop', 'orders');
  await expect(documentRows(started.window)).toHaveCount(3);
  return started.window;
}

test.describe('nav.inspector', () => {
  test('on a collection tab with no row selected the island is not shown and the main island takes its room; selecting a row shows it', async () => {
    const window = await openOrders();
    const inspector = window.getByRole('complementary', { name: 'Inspector' });
    await expect(inspector).toHaveCount(0);
    const main = await window.getByRole('region', { name: 'Main' }).boundingBox();
    expect(main?.width).toBe(1096);
    await documentRows(window).first().click();
    await expect(inspector).toBeVisible();
    const narrowed = await window.getByRole('region', { name: 'Main' }).boundingBox();
    expect(narrowed?.width).toBe(728);
  });
});
