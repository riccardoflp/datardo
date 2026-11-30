/**
 * Cutting, copying, pasting and dragging nodes of the tree, driven through the window (`tree.keyboard`, `tree.select`,
 * `tree.menu-mongodb`, `tree.drag`, `nav.connection-island`): the keys and the menus put nodes on the tree clipboard
 * and paste them after the questions and the confirmation of the core; a drag copies onto a node of the tree, or onto
 * a connection of the connection switcher, which opens when the drag rests on the connection island. The databases
 * are seeded again before each test; each test closes every Datardo it started, even when it fails.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';
import { MongoClient } from 'mongodb';
import { MongoMemoryServer } from 'mongodb-memory-server-core';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expectAccessible, firstWindow, launchApp, type TestApp } from '../app';

let mongo: MongoMemoryServer | undefined;
let folder: string;
const running: TestApp[] = [];

async function seedMongo(uri: string): Promise<void> {
  const client = new MongoClient(uri);
  await client.connect();
  try {
    for (const name of ['shop', 'crm', 'store']) {
      await client.db(name).dropDatabase();
    }
    const shop = client.db('shop');
    await shop.collection('orders').insertMany([{ n: 1 }, { n: 2 }, { n: 3 }]);
    await shop.collection('people').insertMany([{ name: 'Ada' }, { name: 'Bob' }]);
    await shop.collection('users').insertMany([{ name: 'Cy' }, { name: 'Di' }]);
    await client.db('crm').collection('contacts').insertOne({ name: 'Eve' });
  } finally {
    await client.close();
  }
}

/** The names of the documents of a collection, sorted. */
async function namesOf(database: string, name: string): Promise<readonly string[]> {
  const client = new MongoClient(mongo?.getUri() ?? '');
  await client.connect();
  try {
    const documents = await client.db(database).collection(name).find().toArray();
    return documents.map((each) => String(each['name'])).sort();
  } finally {
    await client.close();
  }
}

/** `crm.people`, with the `_id`s of the people of `shop`, each named `Old`. */
async function seedOldPeople(): Promise<void> {
  const client = new MongoClient(mongo?.getUri() ?? '');
  await client.connect();
  try {
    const people = await client.db('shop').collection('people').find().toArray();
    await client
      .db('crm')
      .collection('people')
      .insertMany(people.map((each) => ({ _id: each._id, name: 'Old' })));
  } finally {
    await client.close();
  }
}

async function collectionsOf(database: string): Promise<readonly string[]> {
  const client = new MongoClient(mongo?.getUri() ?? '');
  await client.connect();
  try {
    const listed = await client.db(database).listCollections({}, { nameOnly: true }).toArray();
    return listed.map((each) => each.name).sort();
  } finally {
    await client.close();
  }
}

test.beforeAll(async () => {
  test.setTimeout(180_000);
  const binary = process.env['MONGOMS_SYSTEM_BINARY'];
  mongo = await MongoMemoryServer.create(
    binary === undefined || binary === '' ? {} : { binary: { systemBinary: binary } },
  );
});

test.afterAll(async () => {
  await mongo?.stop();
});

test.beforeEach(async () => {
  test.setTimeout(150_000);
  folder = await mkdtemp(join(tmpdir(), 'datardo-ui-paste-'));
  await seedMongo(mongo?.getUri() ?? '');
});

test.afterEach(async () => {
  for (const app of running.splice(0)) {
    await app.close().catch((error: unknown) => {
      // Already closed by the test: nothing is left running.
      console.warn('Datardo was already closed:', error);
    });
  }
  await rm(folder, { recursive: true, force: true });
});

/** Production (read-only) and Cache local (Redis), saved before Datardo starts; they are never connected. */
async function writeOthers(): Promise<void> {
  const connections = [
    { id: 'production', name: 'Production', engine: 'mongodb', hosts: '127.0.0.1:1', readOnly: true, keepsUndo: true },
    { id: 'cache-local', name: 'Cache local', engine: 'redis', hosts: '127.0.0.1:2', readOnly: false, keepsUndo: true },
  ];
  await writeFile(join(folder, 'connections.json'), `${JSON.stringify({ version: 1, connections })}\n`);
}

async function launch(): Promise<Page> {
  const app = await launchApp({
    env: {
      ...(process.env as Record<string, string>),
      DATARDO_TEST_UPDATE_ADDRESS: 'http://127.0.0.1:9/',
      DATARDO_DATA: folder,
      DATARDO_TEST: '1',
    },
  });
  running.push(app);
  const window = await firstWindow(app);
  await window.setViewportSize({ width: 1440, height: 900 });
  await expect(window.getByRole('navigation', { name: 'Rail' })).toBeVisible();
  return window;
}

async function startFeature(window: Page, feature: string, args: unknown): Promise<void> {
  await window.evaluate(
    async ({ id, given }) => {
      const bridge = (globalThis as unknown as { datardo: { start: (intent: unknown) => Promise<unknown> } }).datardo;
      await bridge.start({ feature: id, target: { kind: 'app' }, args: given });
    },
    { id: feature, given: args },
  );
}

/** Adds a MongoDB connection to the test server with the form; it becomes current and connects. */
async function addMongo(window: Page, name: string): Promise<void> {
  await startFeature(window, 'connection.add', 'mongodb');
  const form = window.getByRole('form', { name: 'New connection' });
  await form.locator('[data-field="name"]').fill(name);
  await form.locator('[data-field="connection-string"]').fill(mongo?.getUri() ?? '');
  await form.getByRole('button', { name: 'Save and connect' }).click();
  await expect(form).toBeHidden();
}

function treeOf(window: Page): Locator {
  return window.getByRole('tree', { name: 'Tree' });
}

function node(window: Page, name: string | RegExp): Locator {
  return treeOf(window).getByRole('treeitem', { name, exact: typeof name === 'string' });
}

function database(window: Page, name: string): Locator {
  return node(window, new RegExp(`^${name}, (?:[^,]+, )?database, (?:collapsed|expanded)$`, 'u'));
}

function collection(window: Page, name: string): Locator {
  return node(window, new RegExp(`^${name}, (?:[^,]+, )?collection$`, 'u'));
}

/** Local, with shop and crm expanded. */
async function started(others: 'others' | 'alone' = 'alone'): Promise<Page> {
  if (others === 'others') {
    await writeOthers();
  }
  const window = await launch();
  await addMongo(window, 'Local');
  for (const name of ['shop', 'crm']) {
    await database(window, name).click();
    await expect(node(window, new RegExp(`^${name}, (?:[^,]+, )?database, expanded$`, 'u'))).toBeVisible();
  }
  return window;
}

function confirmation(window: Page): Locator {
  return window.getByRole('alertdialog').or(window.getByRole('dialog')).last();
}

function notification(window: Page, text: string): Locator {
  return window.getByText(text, { exact: true }).first();
}

async function menuOf(window: Page, line: Locator): Promise<Locator> {
  await line.click({ button: 'right' });
  const menu = window.getByRole('menu');
  await expect(menu).toBeVisible();
  return menu;
}

async function bothThemes(window: Page): Promise<void> {
  for (const theme of ['light', 'dark']) {
    await window.emulateMedia({ colorScheme: theme as 'light' | 'dark' });
    await expectAccessible(window);
  }
}

/** What the core remembers on the tree clipboard. */
async function treeClipboard(window: Page): Promise<unknown> {
  return window.evaluate(async () => {
    const bridge = (
      globalThis as unknown as {
        datardo: { state: () => Promise<{ runner: { remembered: Record<string, unknown> } }> };
      }
    ).datardo;
    return (await bridge.state()).runner.remembered['tree.copy'] ?? null;
  });
}

/** Drags `from` onto `to` with the pointer, resting on the way on each of `through` for `rest` ms. */
async function drag(
  window: Page,
  from: Locator,
  to: Locator,
  way: { readonly through?: readonly Locator[]; readonly rest?: number } = {},
): Promise<void> {
  await from.hover();
  await window.mouse.down();
  for (const each of way.through ?? []) {
    await pointAt(window, each);
    await pointAt(window, each, { x: 12, y: 8 });
    if ((way.rest ?? 0) > 0) {
      await window.waitForTimeout(way.rest ?? 0);
    }
  }
  await pointAt(window, to);
  await pointAt(window, to, { x: 10, y: 6 });
  await window.mouse.up();
}

/**
 * Moves the mouse onto a node, its middle or a point of it, without the waits of `hover`: a drag that rests on the
 * island opens the switcher over the tree, and a `hover` of a node under it would wait until the test's end.
 */
async function pointAt(
  window: Page,
  target: Locator,
  position?: { readonly x: number; readonly y: number },
): Promise<void> {
  await expect(target).toBeVisible();
  const box = await target.boundingBox();
  if (box === null) {
    throw new Error('The node to point at is not on the screen.');
  }
  const x = box.x + (position?.x ?? box.width / 2);
  const y = box.y + (position?.y ?? box.height / 2);
  await window.mouse.move(x, y, { steps: 2 });
}

test.describe('tree.keyboard', () => {
  test('Ctrl+C on orders and people selected, then Ctrl+V on crm, asks before it pastes; Delete does nothing', async () => {
    const window = await started();
    await collection(window, 'orders').click();
    await collection(window, 'people').click({ modifiers: ['ControlOrMeta'] });
    await window.keyboard.press('Control+C');
    await expect(notification(window, '2 collections copied: paste on a database or a connection')).toBeVisible();
    await database(window, 'crm').focus();
    await window.keyboard.press('Delete');
    await window.keyboard.press('Control+V');
    await expect(confirmation(window)).toContainText('Paste 2 collections of shop from Local into Local › crm?');
    await bothThemes(window);
    await confirmation(window).getByRole('button', { name: 'Paste' }).click();
    await expect.poll(() => collectionsOf('crm')).toEqual(['contacts', 'orders', 'people']);
  });

  test('Ctrl+X on orders, then Ctrl+V on crm, asks Move shop.orders from Local into Local › crm?', async () => {
    const window = await started();
    await collection(window, 'orders').focus();
    await window.keyboard.press('Control+X');
    await expect(notification(window, '1 collection cut: paste on a database or a connection')).toBeVisible();
    await database(window, 'crm').focus();
    await window.keyboard.press('Control+V');
    await expect(confirmation(window)).toContainText('Move shop.orders from Local into Local › crm?');
    await window.keyboard.press('Escape');
    await expect.poll(() => collectionsOf('shop')).toEqual(['orders', 'people', 'users']);
  });

  test('Ctrl+V with nothing copied says what to do first', async () => {
    const window = await started();
    await database(window, 'crm').focus();
    await window.keyboard.press('Control+V');
    await expect(
      notification(window, 'Nothing to paste: copy a database or collections in the tree first.'),
    ).toBeVisible();
  });

  test('with the filter field open, Ctrl+C copies its text and the tree clipboard keeps what it held', async () => {
    const window = await started();
    await collection(window, 'orders').focus();
    await window.keyboard.press('Control+C');
    await expect.poll(() => treeClipboard(window)).toMatchObject({ kind: 'collections', database: 'shop' });
    const held = await treeClipboard(window);
    await window.keyboard.press('Control+F');
    const field = window.getByRole('searchbox', { name: 'Filter the tree' }).or(window.getByLabel('Filter the tree'));
    await field.first().fill('people');
    await field.first().selectText();
    await window.keyboard.press('Control+C');
    expect(await treeClipboard(window)).toEqual(held);
  });
});

test.describe('tree.select', () => {
  test('Copy on one of orders, people and users says 3 collections copied; shop and orders together are refused', async () => {
    const window = await started();
    await collection(window, 'orders').click();
    await collection(window, 'users').click({ modifiers: ['Shift'] });
    let menu = await menuOf(window, collection(window, 'people'));
    await expect(menu.getByRole('menuitem')).toHaveText(['Cut', 'Copy', 'Exclude from searches']);
    await menu.getByRole('menuitem', { name: 'Copy', exact: true }).click();
    await expect(notification(window, '3 collections copied: paste on a database or a connection')).toBeVisible();
    await database(window, 'shop').click({ modifiers: ['ControlOrMeta'] });
    menu = await menuOf(window, database(window, 'shop'));
    await menu.getByRole('menuitem', { name: 'Copy', exact: true }).click();
    await expect(notification(window, 'Copy only databases or only collections at a time.')).toBeVisible();
  });

  test('dragging people while orders and people are selected drags both; users, not selected, alone', async () => {
    const window = await started();
    await collection(window, 'orders').click();
    await collection(window, 'people').click({ modifiers: ['ControlOrMeta'] });
    await drag(window, collection(window, 'people'), database(window, 'crm'));
    await expect(confirmation(window)).toContainText('Paste 2 collections of shop from Local into Local › crm?');
    await window.keyboard.press('Escape');
    await drag(window, collection(window, 'users'), database(window, 'crm'));
    await expect(confirmation(window)).toContainText('Paste shop.users from Local into Local › crm?');
    await window.keyboard.press('Escape');
    await expect(collection(window, 'orders')).toHaveAttribute('aria-selected', 'true');
    await expect(collection(window, 'people')).toHaveAttribute('aria-selected', 'true');
  });
});

test.describe('tree.menu-mongodb', () => {
  test('Copy in the menu of a collection, then Paste in the menu of crm, which a collection of shop copied has', async () => {
    const window = await started();
    let menu = await menuOf(window, database(window, 'crm'));
    await expect(menu.getByRole('menuitem').first()).toHaveText('Cut');
    await expect(menu.getByRole('menuitem', { name: 'Paste' })).toHaveCount(0);
    await expect(menu.getByRole('menuitem', { name: 'Rename database…' })).toBeVisible();
    await window.keyboard.press('Escape');
    menu = await menuOf(window, collection(window, 'orders'));
    await expect(menu.getByRole('menuitem').nth(2)).toHaveText('Cut');
    await menu.getByRole('menuitem', { name: 'Copy', exact: true }).click();
    menu = await menuOf(window, database(window, 'crm'));
    await expect(menu.getByRole('menuitem').nth(2)).toHaveText('Paste');
    await menu.getByRole('menuitem', { name: 'Paste' }).click();
    await expect(confirmation(window)).toContainText('Paste shop.orders from Local into Local › crm?');
    await confirmation(window).getByRole('button', { name: 'Paste' }).click();
    await expect.poll(() => collectionsOf('crm')).toEqual(['contacts', 'orders']);
  });
});

test.describe('tree.drag', () => {
  test('orders dragged onto crm, or onto a collection of crm, asks to paste it into crm and copies it; orders stays', async () => {
    const window = await started();
    await drag(window, collection(window, 'orders'), collection(window, 'contacts'));
    await expect(confirmation(window)).toContainText('Paste shop.orders from Local into Local › crm?');
    await bothThemes(window);
    await confirmation(window).getByRole('button', { name: 'Paste' }).click();
    await expect.poll(() => collectionsOf('crm')).toEqual(['contacts', 'orders']);
    expect(await collectionsOf('shop')).toEqual(['orders', 'people', 'users']);
  });

  test('while dragged over a collection of crm, crm is highlighted and a screen reader hears where it goes', async () => {
    const window = await started();
    await collection(window, 'orders').hover();
    await window.mouse.down();
    await collection(window, 'contacts').hover();
    await collection(window, 'contacts').hover({ position: { x: 10, y: 6 } });
    await expect(database(window, 'crm')).toHaveAttribute('data-drop-target', 'true');
    await expect(window.getByRole('status').filter({ hasText: 'Drop to paste into Local › crm' })).toHaveCount(1);
    await window.keyboard.press('Escape');
    await window.mouse.up();
  });

  test('a database and a collection dragged together say so, and nothing is pasted; Paste still pastes the copy', async () => {
    const window = await started();
    await collection(window, 'people').focus();
    await window.keyboard.press('Control+C');
    await collection(window, 'orders').click();
    await database(window, 'crm').click({ modifiers: ['ControlOrMeta'] });
    await drag(window, collection(window, 'orders'), database(window, 'shop'));
    await expect(notification(window, 'Drag only databases or only collections at a time.')).toBeVisible();
    expect(await collectionsOf('shop')).toEqual(['orders', 'people', 'users']);
    const menu = await menuOf(window, database(window, 'crm'));
    await menu.getByRole('menuitem', { name: 'Paste' }).click();
    await expect(confirmation(window)).toContainText('Paste shop.people from Local into Local › crm?');
  });

  test('orders of Local rested on the island opens the switcher; dropped on Staging it asks for the database; Local stays current', async () => {
    await writeOthers();
    const window = await launch();
    await addMongo(window, 'Staging');
    await addMongo(window, 'Local');
    await database(window, 'shop').click();
    const island = window.locator('[data-island="connection"]');
    await expect(island).toContainText('Local');
    const switcher = window.getByRole('dialog', { name: /connection/iu });
    await drag(window, collection(window, 'orders'), switcher.getByRole('option', { name: /Staging/u }), {
      through: [island],
      rest: 900,
    });
    const question = window.getByRole('dialog', { name: 'Paste on Staging: database' });
    await expect(question).toBeVisible();
    await expect(island).toContainText('Local');
    await question.getByRole('radio', { name: 'crm' }).check();
    await question.getByRole('button', { name: 'Next' }).click();
    await expect(confirmation(window)).toContainText('Paste shop.orders from Local into Staging › crm?');
  });
});

test.describe('transfer.paste', () => {
  test('people pasted on crm with Replace matching is kept in the undo history, whose Undo puts back what it replaced', async () => {
    await seedOldPeople();
    const window = await started();
    // crm, which holds the old people, is listed before shop: shop.people is the last of the two.
    await expect(collection(window, 'people')).toHaveCount(2);
    await collection(window, 'people').last().focus();
    await window.keyboard.press('Control+C');
    await database(window, 'crm').focus();
    await window.keyboard.press('Control+V');
    const question = window.getByRole('dialog', { name: 'people exists in Local › crm' });
    await question.getByRole('radio', { name: /^Replace matching/u }).check();
    await question.getByRole('button', { name: 'Next' }).click();
    await expect(confirmation(window)).toContainText('Paste shop.people from Local into Local › crm?');
    await expect(confirmation(window)).not.toContainText("can't be undone");
    await confirmation(window).getByRole('button', { name: 'Paste' }).click();
    await expect.poll(() => namesOf('crm', 'people')).toEqual(['Ada', 'Bob']);
    await window.getByRole('button', { name: 'Undo', exact: true }).click();
    const undo = window.getByRole('dialog', { name: /^Undo: Paste/u });
    await undo.getByRole('button', { name: 'Undo', exact: true }).click();
    await expect.poll(() => namesOf('crm', 'people')).toEqual(['Old', 'Old']);
  });
});

test.describe('nav.connection-island', () => {
  test('a drag passing over the island opens nothing; the rows of Redis and read-only connections take no drop', async () => {
    const window = await started('others');
    const island = window.locator('[data-island="connection"]');
    const switcher = window.locator('[data-switcher]');
    await drag(window, collection(window, 'orders'), database(window, 'crm'), { through: [island] });
    await expect(switcher).toHaveCount(0);
    await window.keyboard.press('Escape');
    await drag(window, collection(window, 'orders'), switcher.getByRole('option', { name: /Production/u }), {
      through: [island],
      rest: 900,
    });
    await expect(switcher).toHaveCount(0);
    await expect(window.getByRole('dialog', { name: /Paste/u })).toHaveCount(0);
    await drag(window, collection(window, 'orders'), switcher.getByRole('option', { name: /Cache local/u }), {
      through: [island],
      rest: 900,
    });
    await expect(window.getByRole('dialog', { name: /Paste/u })).toHaveCount(0);
  });

  test('Escape while the switcher is open for a drag closes it and drops nothing', async () => {
    const window = await started();
    const island = window.locator('[data-island="connection"]');
    const switcher = window.locator('[data-switcher]');
    await collection(window, 'orders').hover();
    await window.mouse.down();
    await island.hover();
    await island.hover({ position: { x: 12, y: 8 } });
    await expect(switcher).toBeVisible({ timeout: 3000 });
    await expect(switcher.getByRole('combobox')).not.toBeFocused();
    await window.keyboard.press('Escape');
    await window.mouse.up();
    await expect(switcher).toHaveCount(0);
    await expect(window.getByRole('dialog', { name: /Paste/u })).toHaveCount(0);
  });
});
