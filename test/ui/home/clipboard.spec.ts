/**
 * Cutting, copying, pasting and dragging connections on Home, driven through the window (`connection.menu`,
 * `connection.folder-menu`, `home.card-menu`, `home.connections`): the menus of a card, of a folder and of the
 * connection island, the keys on a card and on a folder's heading, and a card dragged onto another folder. The saved
 * connections are written in the data folder before Datardo starts; none of them is reached. Each test closes its
 * Datardo even when it fails.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { clipboardText, expectAccessible, firstWindow, launchApp, type TestApp } from '../app';

let folder: string;
const running: TestApp[] = [];

test.beforeEach(async () => {
  folder = await mkdtemp(join(tmpdir(), 'datardo-ui-home-clipboard-'));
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

const connections = [
  { id: 'local', name: 'Local', engine: 'mongodb', hosts: '127.0.0.1:1' },
  { id: 'staging', name: 'Staging', engine: 'mongodb', hosts: '127.0.0.1:2', folder: 'Dev' },
  { id: 'production', name: 'Production', engine: 'mongodb', hosts: '127.0.0.1:3', folder: 'Live', readOnly: true },
  { id: 'reports', name: 'Reports', engine: 'mongodb', hosts: '127.0.0.1:4', folder: 'Work' },
] as const;

async function launch(): Promise<{ app: TestApp; window: Page }> {
  const list = connections.map((each) => ({ readOnly: false, keepsUndo: true, ...each }));
  await writeFile(join(folder, 'connections.json'), `${JSON.stringify({ version: 1, connections: list })}\n`);
  const app = await launchApp({ env: { ...process.env, DATARDO_DATA: folder, DATARDO_TEST: '1' } });
  running.push(app);
  const window = await firstWindow(app);
  await window.setViewportSize({ width: 1440, height: 900 });
  await expect(window.getByRole('navigation', { name: 'Rail' })).toBeVisible();
  return { app, window };
}

/** The folder of each saved connection, by name, as `connections.json` keeps it. */
async function folders(): Promise<Readonly<Record<string, string | null>>> {
  const text = await readFile(join(folder, 'connections.json'), 'utf8');
  const file = JSON.parse(text) as { connections: { name: string; folder?: string }[] };
  return Object.fromEntries(file.connections.map((each) => [each.name, each.folder ?? null]));
}

function card(window: Page, name: string): Locator {
  return window.locator('[data-feature="home.card@home"]').filter({ has: window.getByText(name, { exact: true }) });
}

function group(window: Page, heading: string | undefined): Locator {
  const groups = window.locator('[data-feature="home.drag-card@home"]');
  return heading === undefined
    ? groups.filter({ hasNot: window.locator('[data-folder-heading]') })
    : groups.filter({ has: window.locator(`[data-folder-heading="${heading}"]`) });
}

async function cardMenu(window: Page, name: string): Promise<Locator> {
  await card(window, name).click({ button: 'right', position: { x: 40, y: 60 } });
  const menu = window.getByRole('menu');
  await expect(menu).toBeVisible();
  return menu;
}

async function folderMenu(window: Page, name: string): Promise<Locator> {
  await window.getByRole('button', { name: `Menu of the folder ${name}` }).click();
  const menu = window.getByRole('menu');
  await expect(menu).toBeVisible();
  return menu;
}

/** A notification's text, shown once as a paragraph and once more for a screen reader. */
function notification(window: Page, text: string): Locator {
  return window.getByText(text, { exact: true }).first();
}

async function bothThemes(window: Page): Promise<void> {
  for (const theme of ['light', 'dark']) {
    await window.emulateMedia({ colorScheme: theme as 'light' | 'dark' });
    await expectAccessible(window);
  }
}

test.describe('connection.menu', () => {
  test('Cut and Copy come after Open overview on every connection; Paste only while a connection is copied', async () => {
    const { window } = await launch();
    let menu = await cardMenu(window, 'Production');
    await expect(menu.getByRole('menuitem')).toHaveText([
      'Connect',
      'Open overview',
      'Cut',
      'Copy',
      'Edit connection…',
      'Duplicate',
      'Copy connection string',
      'Move to folder…',
      'Set color…',
      'Exclude from searches',
      'Allow changes',
      'Link a Redis connection…',
      'Back up…',
      'Remove connection',
    ]);
    await window.keyboard.press('Escape');
    // Databases copied in the tree are not connections: Home offers no Paste for them.
    await window.evaluate(async () => {
      const bridge = (globalThis as unknown as { datardo: { start: (intent: unknown) => Promise<unknown> } }).datardo;
      await bridge.start({
        feature: 'tree.copy',
        target: { kind: 'connection', connection: 'local' },
        args: { connection: 'local', nodes: [{ database: 'shop' }] },
      });
    });
    menu = await cardMenu(window, 'Staging');
    await expect(menu.getByRole('menuitem', { name: 'Paste' })).toHaveCount(0);
    await menu.getByRole('menuitem', { name: 'Cut' }).click();
    await expect(notification(window, '1 connection cut: paste on a folder or a connection')).toBeVisible();
    menu = await cardMenu(window, 'Reports');
    await expect(menu.getByRole('menuitem').nth(4)).toHaveText('Paste');
    await bothThemes(window);
    await menu.getByRole('menuitem', { name: 'Paste' }).click();
    await expect.poll(folders).toMatchObject({ Staging: 'Work' });
    menu = await cardMenu(window, 'Local');
    await expect(menu.getByRole('menuitem', { name: 'Paste' })).toHaveCount(0);
  });

  test('Copy on Production puts Production on the clipboard; Paste on the island makes Production copy in its folder', async () => {
    const { app, window } = await launch();
    const menu = await cardMenu(window, 'Production');
    await menu.getByRole('menuitem', { name: 'Copy', exact: true }).click();
    await expect.poll(() => clipboardText(app)).toBe('Production');
    await card(window, 'Staging').getByRole('button', { name: 'Connect' }).click();
    const island = window.locator('[data-island="connection"]');
    await expect(island).toContainText('Staging');
    await window.locator('[data-feature="connection.menu@connection-island"]').first().click();
    await window.getByRole('menuitem', { name: 'Paste' }).click();
    await expect.poll(folders).toMatchObject({ 'Production copy': 'Dev' });
  });
});

test.describe('connection.folder-menu', () => {
  test('with Production copied the menu of Live starts with Paste; after Staging was cut, Paste moves it to Live', async () => {
    const { window } = await launch();
    let menu = await folderMenu(window, 'Live');
    await expect(menu.getByRole('menuitem').first()).toHaveText('Add connection');
    await window.keyboard.press('Escape');
    menu = await cardMenu(window, 'Production');
    await menu.getByRole('menuitem', { name: 'Copy', exact: true }).click();
    menu = await folderMenu(window, 'Live');
    await expect(menu.getByRole('menuitem').first()).toHaveText('Paste');
    await menu.getByRole('menuitem', { name: 'Paste' }).click();
    await expect.poll(folders).toMatchObject({ 'Production copy': 'Live' });
    menu = await cardMenu(window, 'Staging');
    await menu.getByRole('menuitem', { name: 'Cut' }).click();
    menu = await folderMenu(window, 'Live');
    await menu.getByRole('menuitem', { name: 'Paste' }).click();
    await expect.poll(folders).toMatchObject({ Staging: 'Live' });
    await expect(notification(window, '1 connection moved to Live')).toBeVisible();
  });
});

test.describe('home.card-menu', () => {
  test('the menu of a card has Cut and Copy after Open overview; with Production copied, Paste on Staging makes a copy in Dev', async () => {
    const { window } = await launch();
    let menu = await cardMenu(window, 'Production');
    await expect(menu.getByRole('menuitem').nth(2)).toHaveText('Cut');
    await expect(menu.getByRole('menuitem').nth(3)).toHaveText('Copy');
    await menu.getByRole('menuitem', { name: 'Copy', exact: true }).click();
    menu = await cardMenu(window, 'Staging');
    await menu.getByRole('menuitem', { name: 'Paste' }).click();
    await expect.poll(folders).toMatchObject({ 'Production copy': 'Dev' });
    await expect(notification(window, 'Pasted the connection Production copy')).toBeVisible();
  });
});

test.describe('home.connections', () => {
  test('Ctrl+C on Production, Ctrl+V on the heading Dev adds Production copy to Dev; Ctrl+X on Staging, Ctrl+V on Local moves it out', async () => {
    const { window } = await launch();
    await card(window, 'Production').focus();
    await window.keyboard.press('Control+C');
    await window.getByRole('button', { name: 'Dev 1' }).focus();
    await window.keyboard.press('Control+V');
    await expect.poll(folders).toMatchObject({ 'Production copy': 'Dev' });
    await card(window, 'Staging').focus();
    await window.keyboard.press('Control+X');
    await card(window, 'Local').focus();
    await window.keyboard.press('Control+V');
    await expect.poll(folders).toMatchObject({ Staging: null });
    await expect(notification(window, '1 connection moved out of its folder')).toBeVisible();
  });

  test('while Production is dragged over Staging, Dev is marked; over the cards in no folder, those are; dropped, it moves', async () => {
    const { window } = await launch();
    await card(window, 'Production').hover();
    await window.mouse.down();
    await card(window, 'Staging').hover();
    await card(window, 'Staging').hover({ position: { x: 30, y: 30 } });
    await expect(group(window, 'Dev')).toHaveAttribute('data-drop-target', 'true');
    await card(window, 'Local').hover();
    await card(window, 'Local').hover({ position: { x: 30, y: 30 } });
    await expect(group(window, undefined)).toHaveAttribute('data-drop-target', 'true');
    await expect(group(window, 'Dev')).not.toHaveAttribute('data-drop-target', 'true');
    await card(window, 'Staging').hover();
    await card(window, 'Staging').hover({ position: { x: 30, y: 30 } });
    await window.mouse.up();
    await expect.poll(folders).toMatchObject({ Production: 'Dev' });
    await expect(notification(window, '1 connection moved to Dev')).toBeVisible();
  });
});
