/**
 * The groups of the strip as the board Tabs A of D90 draws them (`tab.strip`, `tab.groups`): the pages of the app as
 * their icons before a thin line, each connection's group a capsule framed in its color on a ground tinted with it,
 * its chip with **read-only** and, collapsed, the number of its tabs. The connections are saved ones that are not
 * connected: the strip draws them all the same. Each test starts Datardo on a data folder of its own.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { firstWindow, launchApp, type TestApp } from '../app';
import { startIntent } from '../query/collection-app';

let folder: string;
const running: TestApp[] = [];

test.beforeEach(async () => {
  folder = await mkdtemp(join(tmpdir(), 'datardo-ui-groups-'));
});

test.afterEach(async () => {
  for (const app of running.splice(0)) {
    await app.close().catch((error: unknown) => {
      console.warn('Datardo was already closed:', error);
    });
  }
  await rm(folder, { recursive: true, force: true });
});

interface Saved {
  readonly id: string;
  readonly name: string;
  readonly color?: string;
  readonly readOnly?: boolean;
  readonly collectionColors?: Readonly<Record<string, string>>;
}

function collection(connection: string, database: string, name: string) {
  return { shows: { kind: 'collection', connection, database, collection: name } };
}

/** Starts Datardo with these saved connections and these tabs open, the one at `active` active. */
async function launchWith(
  connections: readonly Saved[],
  tabs: readonly unknown[],
  active: number,
  collapsed: readonly string[] = [],
): Promise<Page> {
  const saved = connections.map((each, index) => ({
    engine: 'mongodb',
    hosts: `127.0.0.1:${index + 1}`,
    readOnly: false,
    keepsUndo: true,
    ...each,
  }));
  await writeFile(join(folder, 'connections.json'), `${JSON.stringify({ version: 1, connections: saved })}\n`);
  await writeFile(join(folder, 'session.json'), `${JSON.stringify({ version: 1, tabs, active, collapsed })}\n`);
  const app = await launchApp({ env: { ...process.env, DATARDO_DATA: folder, DATARDO_TEST: '1' } });
  running.push(app);
  const window = await firstWindow(app);
  await window.setViewportSize({ width: 1440, height: 900 });
  await expect(strip(window)).toBeVisible();
  return window;
}

function strip(window: Page): Locator {
  return window.locator('[data-feature="tab.strip@tab-strip"]');
}

function groupOf(window: Page, name: string): Locator {
  return strip(window)
    .locator('[data-group]')
    .filter({ has: window.getByRole('button', { name: new RegExp(`^${name}[ ,]`, 'u') }) });
}

/** The red, green and blue of a computed color, whatever its notation (`rgb(…)` or `color(srgb …)`). */
async function channels(
  locator: Locator,
  property: 'background-color' | 'box-shadow' | 'color' | 'border-top-color',
): Promise<number[]> {
  const value = await locator.evaluate((element, name) => getComputedStyle(element).getPropertyValue(name), property);
  const numbers = /(?:rgba?|color)\((?:srgb\s+)?([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)/u.exec(value);
  if (numbers === null) {
    throw new Error(`No color in ${property}: ${value}`);
  }
  return numbers.slice(1, 4).map(Number);
}

/** Whether a color leans to red: more red than green and than blue. */
function isReddish([red = 0, green = 0, blue = 0]: readonly number[]): boolean {
  return red > green && red > blue;
}

const local: Saved = { id: 'local', name: 'Local', collectionColors: { 'shop.orders': 'teal' } };
const production: Saved = { id: 'production', name: 'Production', color: 'red', readOnly: true };

test.describe('tab.strip', () => {
  test('Home and Settings are their icons alone before a thin line, with their titles as tooltips and names', async () => {
    const window = await launchWith(
      [local],
      [
        { shows: { kind: 'app', page: 'home' } },
        { shows: { kind: 'app', page: 'settings' } },
        collection('local', 'shop', 'orders'),
      ],
      0,
    );
    const app = strip(window).locator('[data-group][data-app]');
    const home = app.getByRole('tab', { name: 'Home, page tab', selected: true });
    const settings = app.getByRole('tab', { name: 'Settings, page tab' });
    for (const [page, title] of [
      [home, 'Home'],
      [settings, 'Settings'],
    ] as const) {
      await expect(page).toHaveAttribute('data-icon-only', 'true');
      await expect(page).toHaveAttribute('title', title);
      await expect(page).toHaveText('');
    }
    await expect(app.getByRole('tab')).toHaveCount(2);
    expect(await app.evaluate((element) => getComputedStyle(element).borderRightWidth)).not.toBe('0px');
    const app0 = await app.boundingBox();
    const orders = await strip(window)
      .getByRole('tab', { name: /^orders, collection tab, Local/u })
      .boundingBox();
    expect(app0 !== null && orders !== null && app0.x + app0.width <= orders.x).toBe(true);
  });

  test('with Local red and shop.orders teal, the icon of orders is teal, of users and Home their usual color, and Local is framed in red on a ground tinted red', async () => {
    const window = await launchWith(
      [{ ...local, color: 'red' }],
      [
        { shows: { kind: 'app', page: 'home' } },
        collection('local', 'shop', 'orders'),
        collection('local', 'shop', 'users'),
      ],
      1,
    );
    const icon = (name: string) =>
      strip(window)
        .getByRole('tab', { name: new RegExp(`^${name}[ ,]`, 'u') })
        .locator('.codicon')
        .first();
    await expect(icon('orders')).toHaveAttribute('data-color', 'teal');
    await expect(icon('users')).not.toHaveAttribute('data-color');
    await expect(icon('Home')).not.toHaveAttribute('data-color');
    const teal = await window.evaluate(() => {
      const probe = document.createElement('span');
      probe.setAttribute('data-color', 'teal');
      probe.style.color = 'var(--connection-color)';
      document.body.append(probe);
      const color = getComputedStyle(probe).color;
      probe.remove();
      return color;
    });
    await expect(icon('orders')).toHaveCSS('color', teal);
    const group = groupOf(window, 'Local');
    await expect(group).toHaveAttribute('data-color', 'red');
    expect(isReddish(await channels(group, 'background-color'))).toBe(true);
    expect(isReddish(await channels(group, 'box-shadow'))).toBe(true);
  });
});

test.describe('tab.groups', () => {
  test('setting the color of Local to red turns the dot, the name, the ground and the frame of its group red without a restart', async () => {
    const window = await launchWith([local], [collection('local', 'shop', 'users')], 0);
    const group = groupOf(window, 'Local');
    await expect(group).not.toHaveAttribute('data-color');
    expect(isReddish(await channels(group, 'background-color'))).toBe(false);
    await startIntent(window, 'connection.set-color', { connection: 'local', color: 'red' });
    await expect(group).toHaveAttribute('data-color', 'red');
    expect(isReddish(await channels(group, 'background-color'))).toBe(true);
    expect(isReddish(await channels(group, 'box-shadow'))).toBe(true);
    expect(isReddish(await channels(group.locator('[data-group-label] > span').nth(1), 'color'))).toBe(true);
    const dot = group.locator('[data-group-label] [data-dot]');
    expect(isReddish(await channels(dot, 'border-top-color'))).toBe(true);
  });

  test('the group of the read-only connection Production shows read-only in its chip, after its name', async () => {
    const window = await launchWith(
      [local, production],
      [collection('local', 'shop', 'orders'), collection('production', 'app', 'users')],
      1,
    );
    const chip = groupOf(window, 'Production').locator('[data-group-label]');
    await expect(chip).toHaveText(/^Production\s*read-only$/u);
    await expect(chip).toHaveAccessibleName(/^Production read-only, /u);
    await expect(groupOf(window, 'Local').locator('[data-read-only]')).toHaveCount(0);
  });

  test('Local collapsed shows its chip with 2 tabs and ›, and no tab; a click on the chip shows its tabs again', async () => {
    const window = await launchWith(
      [local, production],
      [
        collection('local', 'shop', 'orders'),
        collection('local', 'shop', 'users'),
        collection('production', 'app', 'users'),
      ],
      2,
      ['local'],
    );
    const group = groupOf(window, 'Local');
    const chip = group.locator('[data-group-label]');
    await expect(chip).toHaveText(/^Local\s*2 tabs$/u);
    await expect(chip.locator('.codicon-chevron-right')).toHaveCount(1);
    await expect(chip).toHaveAttribute('aria-expanded', 'false');
    await expect(group.getByRole('tab')).toHaveCount(0);
    await chip.click();
    await expect(group.getByRole('tab')).toHaveCount(2);
    await expect(chip).toHaveText(/^Local$/u);
    await expect(chip.locator('.codicon-chevron-down')).toHaveCount(1);
  });
});
