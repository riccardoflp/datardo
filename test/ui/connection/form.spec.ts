/**
 * The form of a new connection as the board Form A of D90 draws it (`connection.add`, `connection.form`): one form,
 * the engine chosen in it, the index of its sections at the left and the footer always in sight. Nothing is tested
 * or saved, so no server is needed. Each test starts Datardo on a data folder of its own.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { firstWindow, launchApp, type TestApp } from '../app';
import { startIntent } from '../query/collection-app';

let folder: string;
const running: TestApp[] = [];

test.beforeEach(async () => {
  folder = await mkdtemp(join(tmpdir(), 'datardo-ui-form-'));
});

test.afterEach(async () => {
  for (const app of running.splice(0)) {
    await app.close().catch((error: unknown) => {
      console.warn('Datardo was already closed:', error);
    });
  }
  await rm(folder, { recursive: true, force: true });
});

async function launch(height = 900): Promise<Page> {
  const app = await launchApp({ env: { ...process.env, DATARDO_DATA: folder, DATARDO_TEST: '1' } });
  running.push(app);
  const window = await firstWindow(app);
  await window.setViewportSize({ width: 1440, height });
  await expect(window.getByRole('navigation', { name: 'Rail' })).toBeVisible();
  return window;
}

function formOf(window: Page): Locator {
  return window.getByRole('form', { name: 'New connection' });
}

function engine(form: Locator, name: 'MongoDB' | 'Redis'): Locator {
  return form.getByRole('radio', { name: new RegExp(`^${name}`, 'u') });
}

function formTabs(window: Page): Locator {
  return window.locator('[data-feature="tab.strip@tab-strip"]').getByRole('tab', { name: /^New connection,/u });
}

function indexOf(form: Locator): Locator {
  return form.getByRole('navigation', { name: 'Sections of the form' });
}

test.describe('connection.add', () => {
  test('Add connection on Home asks nothing: it opens New connection with MongoDB chosen; Redis there shows localhost and 6379', async () => {
    const window = await launch();
    await window.locator('[data-feature="connection.add@home"]').click();
    const form = formOf(window);
    await expect(form).toBeVisible();
    await expect(window.getByRole('dialog')).toHaveCount(0);
    await expect(engine(form, 'MongoDB')).toBeChecked();
    await engine(form, 'Redis').check();
    await expect(form.locator('[data-field="host"]')).toHaveValue('localhost');
    await expect(form.locator('[data-field="port"]')).toHaveValue('6379');
  });

  test('while the form of a new connection is open, adding another shows it; :redis chooses Redis while nothing is typed, and not once something is', async () => {
    const window = await launch();
    await startIntent(window, 'connection.add', null);
    const form = formOf(window);
    await expect(engine(form, 'MongoDB')).toBeChecked();
    await startIntent(window, 'tab.open', { shows: { kind: 'app', page: 'settings' } });
    await expect(form).toBeHidden();
    await startIntent(window, 'connection.add', null);
    await expect(form).toBeVisible();
    await expect(formTabs(window)).toHaveCount(1);
    await startIntent(window, 'connection.add', 'redis');
    await expect(formTabs(window)).toHaveCount(1);
    await expect(engine(form, 'Redis')).toBeChecked();
    await expect(form.locator('[data-field="host"]')).toHaveValue('localhost');
    await form.locator('[data-field="name"]').fill('Cache');
    await startIntent(window, 'connection.add', 'mongodb');
    await expect(formTabs(window)).toHaveCount(1);
    await expect(engine(form, 'Redis')).toBeChecked();
    await expect(form.locator('[data-field="name"]')).toHaveValue('Cache');
  });
});

test.describe('connection.form', () => {
  test('a new MongoDB connection has the heading New connection, the card MongoDB chosen under it, and its defaults', async () => {
    const window = await launch();
    await startIntent(window, 'connection.add', 'mongodb');
    const form = formOf(window);
    const heading = form.getByRole('heading', { level: 1 });
    await expect(heading).toHaveText('New connection');
    await expect(engine(form, 'MongoDB')).toBeChecked();
    await expect(engine(form, 'Redis')).not.toBeChecked();
    expect((await engine(form, 'MongoDB').boundingBox())?.y ?? 0).toBeGreaterThan(
      (await heading.boundingBox())?.y ?? Infinity,
    );
    await expect(form.locator('[data-field="connection-string"]')).toHaveValue('mongodb://localhost:27017');
    await expect(form.locator('[data-field="connection-string"]')).toBeFocused();
    await expect(form.locator('[data-field="ssh-port"]')).toHaveValue('22');
    await expect(form.locator('[data-field="authentication"]')).toContainText('Password');
  });

  test('one form for a new connection: opening it again shows the open tab', async () => {
    const window = await launch();
    await startIntent(window, 'connection.add', 'mongodb');
    await expect(formOf(window)).toBeVisible();
    await startIntent(window, 'connection.add', 'mongodb');
    await startIntent(window, 'connection.add', null);
    await expect(formTabs(window)).toHaveCount(1);
  });

  test('choosing Redis after typing Cache shows the Redis fields, keeps Cache and takes redis-oplog away from the form and its index', async () => {
    const window = await launch();
    await startIntent(window, 'connection.add', 'mongodb');
    const form = formOf(window);
    await expect(indexOf(form).getByRole('button', { name: 'redis-oplog' })).toBeVisible();
    await form.locator('[data-field="name"]').fill('Cache');
    await engine(form, 'Redis').check();
    await expect(form.locator('[data-field="host"]')).toHaveValue('localhost');
    await expect(form.locator('[data-field="port"]')).toHaveValue('6379');
    await expect(form.locator('[data-field="name"]')).toHaveValue('Cache');
    await expect(form.locator('[data-section="oplog"]')).toHaveCount(0);
    await expect(indexOf(form).getByRole('button')).toHaveText(['Engine and address', 'TLS / SSL', 'SSH tunnel']);
  });

  test('the index lists the sections; a click on SSH tunnel scrolls to it and marks it; TLS / SSL turned on has a dot', async () => {
    const window = await launch();
    await startIntent(window, 'connection.add', 'mongodb');
    const form = formOf(window);
    const index = indexOf(form);
    await expect(index.getByRole('button')).toHaveText([
      'Engine and address',
      'TLS / SSL',
      'SSH tunnel',
      'redis-oplog',
    ]);
    await expect(index.getByRole('button', { name: 'Engine and address' })).toHaveAttribute('aria-current', 'location');
    await index.getByRole('button', { name: 'SSH tunnel' }).click();
    await expect(index.getByRole('button', { name: 'SSH tunnel' })).toHaveAttribute('aria-current', 'location');
    await expect(index.getByRole('button', { name: 'Engine and address' })).not.toHaveAttribute('aria-current');
    await expect(form.locator('[data-section="ssh"]')).toBeInViewport();
    const tls = index.getByRole('button', { name: 'TLS / SSL' });
    await expect(tls.locator('[data-on]')).toHaveCount(0);
    await form.locator('[data-field="tls"]').check();
    await expect(tls.locator('[data-on]')).toHaveCount(1);
  });

  test('in a window 600 px high the footer stays in sight while the sections scroll, and reads Not tested yet', async () => {
    const window = await launch(600);
    await startIntent(window, 'connection.add', 'mongodb');
    const form = formOf(window);
    const buttons = ['Test connection', 'Cancel', 'Save', 'Save and connect'].map((name) =>
      form.getByRole('button', { name, exact: true }),
    );
    for (const button of buttons) {
      await expect(button).toBeInViewport();
    }
    await expect(form.getByText('Not tested yet')).toBeInViewport();
    await indexOf(form).getByRole('button', { name: 'redis-oplog' }).click();
    await expect(form.locator('[data-section="oplog"]')).toBeInViewport();
    await expect(form.getByRole('heading', { level: 1 })).not.toBeInViewport();
    for (const button of buttons) {
      await expect(button).toBeInViewport();
    }
  });
});
