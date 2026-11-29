/**
 * The comparison of two collections through the window (M35): **Compare with…** on `shop.orders` opens its tab with
 * Local on the right; choosing `orders_2023` changes the title and compares by itself; the chips and the list show the
 * differences, the arrows select a row and the inspector island shows its difference; **→ Right** copies a document
 * after a confirmation and the page compares again; a long comparison says how far it is, and **Cancel** stops it.
 * With the accessibility check in both themes.
 */
import { expect, test, type Page } from '@playwright/test';
import type { StartedApp } from '../app';
import { bothThemes, firstConnection, startIntent, startWithMongo, testMongo } from '../query/collection-app';
import { chooseOption, optionNames } from '../controls';
import { closeAll } from '../table/parts-app';

const mongo = testMongo();
/** The documents of each side of the long comparison. */
const bigCount = 100_000;
const running: StartedApp[] = [];

test.beforeAll(async () => {
  test.setTimeout(180_000);
  await mongo.start(async (db) => {
    const shop = db('shop');
    await shop.collection('orders').insertMany([
      { _id: 1 as never, status: 'new' },
      { _id: 2 as never, total: 5 },
      { _id: 3 as never, only: 'left' },
    ]);
    await shop.collection('orders_2023').insertMany([
      { _id: 1 as never, status: 'paid' },
      { _id: 2 as never, total: 5 },
      { _id: 4 as never, only: 'right' },
    ]);
    // Two collections long enough to pair that the work of the comparison shows, and can be cancelled.
    const big = db('big');
    for (let start = 0; start < bigCount; start += 10_000) {
      const documents = Array.from({ length: 10_000 }, (_, index) => ({ _id: (start + index) as never, n: index }));
      await big.collection('left').insertMany(documents);
      await big
        .collection('right')
        .insertMany(documents.map((each) => (each._id === (5 as never) ? { ...each, n: -1 } : each)));
    }
  });
});

test.afterAll(async () => {
  await mongo.stop();
});

test.afterEach(async () => {
  await closeAll(running);
});

async function openComparison(window: Page, database = 'shop', collection = 'orders'): Promise<void> {
  const connection = await firstConnection(window);
  await startIntent(window, 'compare.show', { connection, database, collection }, { kind: 'connection', connection });
}

async function inRight(): Promise<unknown> {
  return mongo.use(async (db) =>
    db('shop')
      .collection('orders_2023')
      .findOne({ _id: 3 as never }),
  );
}

test.describe('compare.show', () => {
  test('Compare with… compares with the collection chosen, lists the differences and copies one', async () => {
    test.setTimeout(150_000);
    const started = await startWithMongo(mongo);
    running.push(started);
    const { window } = started;
    await openComparison(window);
    await expect(window.getByRole('tab', { name: /Compare: orders/u })).toBeVisible();
    await expect(window.getByRole('combobox', { name: 'Connection', exact: true })).toContainText('same connection');
    const collection = window.getByRole('combobox', { name: 'Collection', exact: true });
    const names = await optionNames(collection);
    expect(names.filter((name) => name.includes('orders_2023'))).toHaveLength(1);
    expect(names.filter((name) => name === 'orders')).toHaveLength(0);
    await chooseOption(collection, 'orders_2023');
    await expect(window.getByRole('tab', { name: /Compare: orders ↔ orders_2023/u })).toBeVisible();
    const list = window.getByRole('grid', { name: 'Compare: orders ↔ orders_2023' });
    await expect(list.getByRole('row')).toHaveCount(4, { timeout: 30_000 });
    await expect(window.getByText(/^3 differences · /u)).toBeVisible();
    await expect(window.getByRole('button', { name: '1 only left' })).toBeVisible();
    await bothThemes(window);

    await list.focus();
    await window.keyboard.press('ArrowDown');
    await expect(list.getByRole('row').nth(1)).toHaveAttribute('aria-selected', 'true');
    await expect(window.getByRole('table', { name: 'field' })).toContainText('status');
    await window.keyboard.press('ArrowDown');
    await expect(window.getByText('Missing on the right side')).toBeVisible();
    await expect(window.getByRole('complementary', { name: 'Inspector' })).toContainText('only: "left"');
    await bothThemes(window);

    const onlyLeft = list.getByRole('row').filter({ hasText: 'Only left' });
    await onlyLeft.getByRole('button', { name: '→ Right' }).click();
    const dialog = window.getByRole('alertdialog').or(window.getByRole('dialog')).last();
    await expect(dialog).toBeVisible();
    await bothThemes(window);
    await dialog.getByRole('button', { name: 'Apply', exact: true }).click();
    await expect.poll(inRight).not.toBeNull();
    await expect(list.getByRole('row')).toHaveCount(3, { timeout: 30_000 });
  });

  test('pressing a chip lists only its rows, and pressing it again lists them all', async () => {
    test.setTimeout(150_000);
    const started = await startWithMongo(mongo);
    running.push(started);
    const { window } = started;
    await openComparison(window);
    await chooseOption(window.getByRole('combobox', { name: 'Collection', exact: true }), 'orders_2023');
    const list = window.getByRole('grid', { name: 'Compare: orders ↔ orders_2023' });
    await expect(list.getByRole('row').nth(1)).toBeVisible({ timeout: 30_000 });
    const rows = await list.getByRole('row').count();
    const chip = window.getByRole('button', { name: /only right$/u });
    await chip.click();
    await expect(chip).toHaveAttribute('aria-pressed', 'true');
    await expect(list.getByRole('row')).toHaveCount(2);
    await chip.click();
    await expect(list.getByRole('row')).toHaveCount(rows);
  });

  test('a long comparison says how far its pairing is, Cancel stops it, and Compare runs it to its list', async () => {
    test.setTimeout(240_000);
    const started = await startWithMongo(mongo);
    running.push(started);
    const { window } = started;
    await openComparison(window, 'big', 'left');
    const collection = window.getByRole('combobox', { name: 'Collection', exact: true });
    expect((await optionNames(collection)).filter((name) => name === 'right')).toHaveLength(1);
    await chooseOption(collection, 'right');
    await expect(window.getByText(/Reading the (left|right) side… [1-9][\d,]* documents/u).first()).toBeVisible();
    const page = window.getByRole('region', { name: 'Compare' });
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    await expect(window.getByText('Comparison cancelled.')).toBeVisible();
    await page.getByRole('button', { name: 'Compare', exact: true }).click();
    const list = window.getByRole('grid', { name: 'Compare: left ↔ right' });
    await expect(list.getByRole('row')).toHaveCount(2, { timeout: 180_000 });
    await expect(window.getByText(/^1 difference · /u)).toBeVisible();
  });
});
