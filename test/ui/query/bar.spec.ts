/**
 * The query bar driven through the window (`query.bar`, `query.mode`, `query.reset`, `query.highlight`,
 * `query.autocomplete`): its fields and buttons, the keys that run a query, the outlines and the error line, Cancel,
 * the mode switch and Reset. Used from the keyboard alone where the cards ask, and checked for accessibility in both
 * themes.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';
import type { StartedApp } from '../app';
import {
  barOf,
  bothThemes,
  editorText,
  fieldOf,
  openCollection,
  setEditor,
  startIntent,
  startWithMongo,
  testMongo,
  documentRows,
} from './collection-app';

const mongo = testMongo();
const running: StartedApp[] = [];

test.beforeAll(async () => {
  test.setTimeout(180_000);
  await mongo.start(async (db) => {
    const orders = [
      ...Array.from({ length: 4 }, (_each, index) => ({ n: index, status: 'paid', total: index * 10 })),
      ...Array.from({ length: 2 }, (_each, index) => ({ n: 10 + index, status: 'new', total: 5 })),
    ];
    await db('shop').collection('orders').insertMany(orders);
    await db('shop').collection('orders').createIndex({ status: 1 });
    await db('shop').createCollection('paid_orders', { viewOn: 'orders', pipeline: [{ $match: { status: 'paid' } }] });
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
  await openCollection(started.window, 'shop', 'orders');
  await expect(documentRows(started.window)).toHaveCount(6);
  return started.window;
}

function documents(window: Page) {
  return documentRows(window);
}

/** A button of the mode switch, the segmented control **Find** | **Aggregate**. */
function modeButton(window: Page, name: 'Find' | 'Aggregate') {
  return barOf(window).getByRole('group', { name: 'Query mode' }).getByRole('button', { name, exact: true });
}

/** The box of a control of the bar, drawn. */
async function boxOf(locator: Locator): Promise<{ x: number; y: number; width: number; height: number }> {
  const box = await locator.boundingBox();
  if (box === null) {
    throw new Error('The control is not drawn.');
  }
  return box;
}

const tools = ['Options', 'Builder', 'Queries', 'Explain', 'Code'] as const;

/** **Hint**, which suggests the names of the indexes. */
function hintOf(window: Page) {
  return barOf(window).getByRole('combobox', { name: 'Hint' });
}

test.describe('query.bar', () => {
  test('a tab opened for the first time shows Find, the five empty fields and no error line, in both themes', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    const bar = barOf(window);
    await expect(modeButton(window, 'Find')).toHaveAttribute('aria-pressed', 'true');
    for (const name of ['Filter', 'Sort', 'Project', 'Skip', 'Limit']) {
      await expect(fieldOf(window, name)).toBeVisible();
    }
    expect(await editorText(window, 'Filter')).toBe('');
    await expect(bar.getByText('{ field: "value" }', { exact: true })).toBeVisible();
    await expect(fieldOf(window, 'Skip')).toHaveAttribute('placeholder', '0');
    await expect(fieldOf(window, 'Limit')).toHaveAttribute('placeholder', 'none');
    await expect(bar.getByRole('button', { name: 'Builder' })).toHaveAttribute('aria-pressed', 'false');
    await expect(bar.getByRole('button', { name: 'Options' })).toHaveAttribute('aria-pressed', 'false');
    await expect(fieldOf(window, 'Collation')).toHaveCount(0);
    await expect(hintOf(window)).toHaveCount(0);
    await expect(bar.getByRole('alert')).toHaveCount(0);
    await bothThemes(window);
  });

  test('Tab goes through the controls in order, each with its name', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await barOf(window).getByRole('button', { name: 'Options' }).click();
    await modeButton(window, 'Find').focus();
    const names: string[] = [];
    for (let index = 0; index < 18; index += 1) {
      names.push(
        await window.evaluate(() => {
          const focused = document.activeElement;
          return focused?.getAttribute('aria-label') ?? focused?.textContent ?? '';
        }),
      );
      await window.keyboard.press('Tab');
    }
    expect(names).toEqual([
      'Find',
      'Aggregate',
      'Filter',
      'Run query, Find',
      'Reset',
      'Query at the right of the results',
      'Sort',
      'Project',
      'Skip',
      'Limit',
      'Options',
      'Builder',
      'Queries',
      'Explain',
      'Code',
      'More actions',
      'Collation',
      'Hint',
    ]);
  });

  test('two rows: the mode switch, Filter, Find, Reset and the toggle, then the fields with their names above and the tools, ⋯ at the right end with the writes', async () => {
    test.setTimeout(120_000);
    const started = await startWithMongo(mongo);
    running.push(started);
    const window = started.window;
    await window.setViewportSize({ width: 1920, height: 1000 });
    await startIntent(window, 'nav.toggle-inspector', { hidden: true });
    await startIntent(window, 'nav.toggle-explorer', { hidden: true });
    await openCollection(window, 'shop', 'orders');
    await expect(documents(window)).toHaveCount(6);
    const bar = barOf(window);
    const middle = (box: { y: number; height: number }) => box.y + box.height / 2;
    const more = bar.getByRole('button', { name: 'More actions' });
    const first = [
      modeButton(window, 'Find'),
      fieldOf(window, 'Filter'),
      bar.getByRole('button', { name: 'Run query, Find' }),
      bar.getByRole('button', { name: 'Reset' }),
      bar.getByRole('button', { name: 'Query at the right of the results' }),
    ];
    const second = [
      ...['Sort', 'Project', 'Skip', 'Limit'].map((name) => fieldOf(window, name)),
      ...tools.map((name) => bar.getByRole('button', { name, exact: true })),
      more,
    ];
    const top = middle(await boxOf(modeButton(window, 'Find')));
    for (const control of first) {
      expect(Math.abs(middle(await boxOf(control)) - top)).toBeLessThan(16);
    }
    const lower = middle(await boxOf(fieldOf(window, 'Sort')));
    expect(lower).toBeGreaterThan(top + 16);
    let left = 0;
    for (const control of second) {
      const box = await boxOf(control);
      expect(Math.abs(middle(box) - lower)).toBeLessThan(16);
      expect(box.x).toBeGreaterThan(left);
      left = box.x;
    }
    for (const name of ['Filter', 'Sort', 'Project', 'Skip', 'Limit']) {
      const label = bar.getByText(name, { exact: true });
      await expect(label).toBeVisible();
      expect((await boxOf(label)).y).toBeLessThan((await boxOf(fieldOf(window, name))).y);
    }
    await more.click();
    const menu = window.getByRole('menu');
    await expect(menu.getByRole('menuitem')).toHaveText(['Update many…', 'Delete many…']);
    await expect(menu.getByRole('menuitem', { name: 'Update many…' }).locator('.codicon-edit')).toHaveCount(1);
    await expect(menu.getByRole('menuitem', { name: 'Delete many…' }).locator('.codicon-trash')).toHaveCount(1);
  });

  test('Find, Reset and the tools have their icons, the mode switch none, the toggle its icon and no text', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    const bar = barOf(window);
    for (const [name, icon, label] of [
      ['Run query, Find', 'play', 'Find'],
      ['Reset', 'discard', 'Reset'],
      ['Options', 'settings', 'Options'],
      ['Builder', 'list-filter', 'Builder'],
      ['Queries', 'history', 'Queries'],
      ['Explain', 'telescope', 'Explain'],
      ['Code', 'code', 'Code'],
    ] as const) {
      const button = bar.getByRole('button', { name, exact: true });
      await expect(button.locator(`.codicon-${icon}`)).toHaveCount(1);
      await expect(button).toHaveText(label);
    }
    await expect(bar.getByRole('group', { name: 'Query mode' }).locator('.codicon')).toHaveCount(0);
    const toggle = bar.getByRole('button', { name: 'Query at the right of the results' });
    await expect(toggle.locator('.codicon-layout-sidebar-right')).toHaveCount(1);
    await expect(toggle).toHaveText('');
  });

  test('on a view the row has no ⋯, and its tools are the same', async () => {
    test.setTimeout(120_000);
    const started = await startWithMongo(mongo);
    running.push(started);
    const window = started.window;
    await openCollection(window, 'shop', 'paid_orders', true);
    await expect(documents(window)).toHaveCount(4);
    const bar = barOf(window);
    for (const name of tools) {
      await expect(bar.getByRole('button', { name, exact: true })).toBeVisible();
    }
    await expect(bar.getByRole('button', { name: 'More actions' })).toHaveCount(0);
  });

  test('in a main island 700 px wide the tools go on a line of their own under the fields, no placeholder cut; 1,100 px wide all is on one line', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    const main = window.locator('[data-island="main"]');
    const bar = barOf(window);
    const widen = async (wanted: number) => {
      const width = (await boxOf(main)).width;
      const viewport = window.viewportSize() ?? { width: 1440, height: 900 };
      await window.setViewportSize({ width: Math.round(viewport.width - (width - wanted)), height: 900 });
      await expect.poll(async () => Math.round((await boxOf(main)).width)).toBe(wanted);
    };
    await widen(700);
    const fields = await Promise.all(['Sort', 'Project', 'Skip', 'Limit'].map((name) => boxOf(fieldOf(window, name))));
    const fieldsBottom = Math.max(...fields.map((box) => box.y + box.height));
    expect(Math.max(...fields.map((box) => box.y)) - Math.min(...fields.map((box) => box.y))).toBeLessThan(2);
    for (const name of tools) {
      const button = bar.getByRole('button', { name, exact: true });
      await expect(button).toHaveText(name);
      expect(await button.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
      expect((await boxOf(button)).y).toBeGreaterThanOrEqual(fieldsBottom);
    }
    for (const placeholder of await bar.locator('.cm-placeholder').all()) {
      const fits = await placeholder.evaluate((element) => {
        const scroller = element.closest('.cm-scroller') ?? element;
        return element.getBoundingClientRect().right <= scroller.getBoundingClientRect().right + 1;
      });
      expect(fits).toBe(true);
    }
    for (const name of ['filter', 'sort', 'project']) {
      await expect(bar.locator(`div[data-field="${name}"] > [title]`)).toHaveAttribute(
        'title',
        /Or drag a column or a cell here$/u,
      );
    }
    await expect(bar.getByText('{ field: -1 }', { exact: true })).toBeVisible();
    await expect(bar.getByText('{ field: 1 }', { exact: true })).toBeVisible();
    await widen(1100);
    const sort = await boxOf(fieldOf(window, 'Sort'));
    const options = await boxOf(bar.getByRole('button', { name: 'Options' }));
    expect(Math.abs(options.y + options.height / 2 - (sort.y + sort.height / 2))).toBeLessThan(16);
    expect(options.x).toBeGreaterThan((await boxOf(fieldOf(window, 'Limit'))).x);
  });

  test('the table starts right under the bar: no empty band while there is no error and no row is selected', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    const bar = await boxOf(barOf(window));
    const grid = await boxOf(window.getByRole('grid'));
    expect(grid.y - (bar.y + bar.height)).toBeLessThan(2);
  });

  test('Options shows the row of Collation and Hint, pressed, and hides it again; a hint keeps it shown', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    const options = barOf(window).getByRole('button', { name: 'Options' });
    await options.click();
    await expect(options).toHaveAttribute('aria-pressed', 'true');
    await expect(fieldOf(window, 'Collation')).toBeVisible();
    await expect(hintOf(window)).toHaveValue('');
    expect(await editorText(window, 'Collation')).toBe('');
    const limit = await boxOf(fieldOf(window, 'Limit'));
    expect((await boxOf(fieldOf(window, 'Collation'))).y).toBeGreaterThan(limit.y + limit.height);
    await options.click();
    await expect(options).toHaveAttribute('aria-pressed', 'false');
    await expect(fieldOf(window, 'Collation')).toHaveCount(0);
    await options.click();
    await hintOf(window).fill('status_1');
    await hintOf(window).press('Escape');
    await options.click();
    await expect(hintOf(window)).toBeVisible();
    await expect(options).toHaveAttribute('aria-pressed', 'true');
    await bothThemes(window);
  });

  test('Project typed is marked not applied with a dashed outline, the same text with spaces is not, and Find takes the mark away', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await setEditor(window, 'Project', '{ total: 1 }');
    await window.keyboard.press('Enter');
    await expect(documents(window).first()).not.toContainText('paid');
    const mark = barOf(window).getByText('not applied', { exact: true });
    await expect(mark).toHaveCount(0);
    await setEditor(window, 'Project', '{ total: 1, status: 1 }');
    await expect(mark).toBeVisible();
    const outline = barOf(window).locator('div[data-not-applied="true"] > [title] > :first-child');
    expect(await outline.evaluate((element) => getComputedStyle(element).borderTopStyle)).toBe('dashed');
    await mark.hover();
    const tooltip = window.getByRole('tooltip');
    await expect(tooltip).toHaveText('Not applied yet: Find (or Enter here) runs the query with this projection');
    await window.mouse.move(0, 0);
    await expect(tooltip).toHaveCount(0);
    await setEditor(window, 'Project', '  { total: 1 } ');
    await expect(mark).toHaveCount(0);
    await setEditor(window, 'Project', '{ total: 1, status: 1 }');
    await window.keyboard.press('Enter');
    await expect(mark).toHaveCount(0);
  });

  test('Collation colors what is typed; Hint suggests _id_ and status_1, and nothing on a view', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await barOf(window).getByRole('button', { name: 'Options' }).click();
    await setEditor(window, 'Collation', '{ locale: "en" }');
    await expect(fieldOf(window, 'Collation').locator('[data-syntax="key"]')).toHaveText('locale');
    await expect(fieldOf(window, 'Collation').locator('[data-syntax="string"]')).toHaveText('"en"');
    await setEditor(window, 'Collation', '');
    await hintOf(window).click();
    const list = window.getByRole('listbox', { name: 'Hint' });
    await expect(list.getByRole('option')).toHaveText(['_id_', 'status_1']);
    await window.keyboard.type('st');
    await expect(list.getByRole('option')).toHaveText(['status_1']);
    await window.keyboard.press('Enter');
    await expect(hintOf(window)).toHaveValue('status_1');
    await expect(list).toHaveCount(0);
    await window.keyboard.press('Enter');
    await expect(documents(window)).toHaveCount(6);
    await openCollection(window, 'shop', 'paid_orders', true);
    await expect(documents(window)).toHaveCount(4);
    await barOf(window).getByRole('button', { name: 'Options' }).click();
    await hintOf(window).click();
    await window.waitForTimeout(500);
    await expect(window.getByRole('listbox', { name: 'Hint' })).toHaveCount(0);
  });

  test('Ctrl+Enter and Enter run the query from Collation and Hint', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await barOf(window).getByRole('button', { name: 'Options' }).click();
    await setEditor(window, 'Filter', '{ status: "NEW" }');
    await setEditor(window, 'Collation', '{ locale: "en", strength: 2 }');
    await window.keyboard.press('Enter');
    await expect(documents(window)).toHaveCount(2);
    await setEditor(window, 'Filter', '{ status: "PAID" }');
    await fieldOf(window, 'Collation').click();
    await window.keyboard.press('Control+Enter');
    await expect(documents(window)).toHaveCount(4);
    await setEditor(window, 'Filter', '{ status: "NEW" }');
    await hintOf(window).fill('status_1');
    await hintOf(window).press('Escape');
    await hintOf(window).press('Control+Enter');
    await expect(documents(window)).toHaveCount(2);
  });

  test('Ctrl+Enter runs from Filter, Enter adds a line there and runs from Limit, which takes digits only', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await setEditor(window, 'Filter', '{ status: "new" }');
    await window.keyboard.press('Control+Enter');
    await expect(documents(window)).toHaveCount(2);
    await setEditor(window, 'Filter', '{ status: "paid" }');
    await window.keyboard.press('End');
    await window.keyboard.press('Enter');
    expect(await editorText(window, 'Filter')).toBe('{ status: "paid" }\n');
    await expect(documents(window)).toHaveCount(2);
    await fieldOf(window, 'Limit').click();
    await window.keyboard.type('3a!');
    await expect(fieldOf(window, 'Limit')).toHaveValue('3');
    await window.keyboard.press('Enter');
    await expect(documents(window)).toHaveCount(3);
  });

  test('a field that cannot be read is outlined when run, and the outline goes as soon as it is edited', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await setEditor(window, 'Sort', '[1]');
    await window.keyboard.press('Enter');
    await expect(barOf(window).getByRole('alert')).toHaveText(/Invalid query syntax — check the highlighted field\./u);
    await expect(fieldOf(window, 'Sort')).toHaveAttribute('aria-invalid', 'true');
    await expect(documents(window)).toHaveCount(6);
    await window.keyboard.press('Backspace');
    await expect(fieldOf(window, 'Sort')).not.toHaveAttribute('aria-invalid', 'true');
  });

  test('a message of the server has Details and Run again, the documents stay, and a success empties the line', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await setEditor(window, 'Filter', '{ $foo: 1 }');
    await window.keyboard.press('Control+Enter');
    const line = barOf(window).getByRole('alert');
    await expect(line).toContainText('$foo');
    await expect(documents(window)).toHaveCount(6);
    await line.getByRole('button', { name: 'Details' }).click();
    await expect(line.locator('pre')).toContainText('$foo');
    await setEditor(window, 'Filter', '{ status: "new" }');
    await line.getByRole('button', { name: 'Run again' }).click();
    await expect(documents(window)).toHaveCount(2);
    await expect(barOf(window).getByRole('alert')).toHaveCount(0);
  });

  test('while a query runs the run button reads Cancel, with its tooltip; cancelling says so and keeps the table', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await setEditor(window, 'Filter', '{ $where: "sleep(2000) || true" }');
    await window.keyboard.press('Control+Enter');
    const cancel = barOf(window).getByRole('button', { name: 'Cancel' });
    await expect(cancel).toBeVisible();
    await expect(cancel).toHaveAttribute('title', 'Stop the running query, also on the server');
    await expect(cancel.locator('.codicon-debug-stop')).toHaveCount(1);
    await window.waitForTimeout(500);
    await cancel.click();
    await expect(barOf(window).getByRole('alert')).toContainText('Query cancelled.');
    await expect(barOf(window).getByRole('button', { name: 'Run query' })).toBeVisible();
    await expect(documents(window)).toHaveCount(6);
  });
});

test.describe('query.highlight', () => {
  test('a text the parser refuses is still colored: a key and a string', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await setEditor(window, 'Filter', '{ status: "pai');
    const filter = fieldOf(window, 'Filter');
    await expect(filter.locator('[data-syntax="key"]')).toHaveText('status');
    await expect(filter.locator('[data-syntax="string"]')).toHaveText('"pai');
  });
});

test.describe('query.autocomplete', () => {
  test('in { st the list shows status; Enter writes it and the values of status follow', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await fieldOf(window, 'Filter').click();
    // The fields are read when the box first gets the focus, and come back from the core a few milliseconds later:
    // typed as a person types, they are there for the `s`, which opens the list.
    await window.keyboard.type('{ st', { delay: 100 });
    const list = window.getByRole('listbox', { name: 'Suggestions' });
    await expect(list.getByRole('option', { name: /status/u })).toBeVisible();
    await list
      .getByRole('option', { name: /status/u })
      .first()
      .click();
    expect(await editorText(window, 'Filter')).toBe('{ status: ');
    await expect(list.getByRole('option', { name: /"paid"/u })).toBeVisible();
    await expect(list.getByRole('option', { name: /"new"/u })).toBeVisible();
    await expect(fieldOf(window, 'Filter')).toBeFocused();
  });
});

test.describe('query.mode', () => {
  test('the mode switch has Find pressed; choosing it sends nothing and leaves the bar as it was', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await setEditor(window, 'Filter', '{ status: "new" }');
    await modeButton(window, 'Find').focus();
    await window.keyboard.press('Enter');
    await expect(modeButton(window, 'Find')).toHaveAttribute('aria-pressed', 'true');
    await expect(documents(window)).toHaveCount(6);
    expect(await editorText(window, 'Filter')).toBe('{ status: "new" }');
  });

  test('the switch is the segmented control Find | Aggregate; Left and Right move the focus, Enter or Space chooses', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await expect(modeButton(window, 'Find')).toHaveAttribute('aria-pressed', 'true');
    await expect(modeButton(window, 'Aggregate')).toHaveAttribute('aria-pressed', 'false');
    await modeButton(window, 'Find').focus();
    await window.keyboard.press('ArrowRight');
    await expect(modeButton(window, 'Aggregate')).toBeFocused();
    await expect(modeButton(window, 'Find')).toHaveAttribute('aria-pressed', 'true');
    await window.keyboard.press('Space');
    await expect(modeButton(window, 'Aggregate')).toHaveAttribute('aria-pressed', 'true');
    await expect(fieldOf(window, 'Filter')).toHaveCount(0);
    await modeButton(window, 'Aggregate').focus();
    await window.keyboard.press('ArrowLeft');
    await expect(modeButton(window, 'Find')).toBeFocused();
    await window.keyboard.press('Enter');
    await expect(modeButton(window, 'Find')).toHaveAttribute('aria-pressed', 'true');
    await expect(fieldOf(window, 'Filter')).toBeVisible();
  });
});

test.describe('query.reset', () => {
  test('Reset empties the fields, the outline and the error line, and shows the collection again', async () => {
    test.setTimeout(120_000);
    const window = await openOrders();
    await setEditor(window, 'Filter', '{ status: "new" }');
    await setEditor(window, 'Sort', '{ total: -1 }');
    await window.keyboard.press('Enter');
    await expect(documents(window)).toHaveCount(2);
    await setEditor(window, 'Project', '[1]');
    await window.keyboard.press('Enter');
    await expect(fieldOf(window, 'Project')).toHaveAttribute('aria-invalid', 'true');
    await barOf(window).getByRole('button', { name: 'Reset' }).click();
    await expect(documents(window)).toHaveCount(6);
    for (const name of ['Filter', 'Sort', 'Project']) {
      expect(await editorText(window, name)).toBe('');
    }
    await expect(fieldOf(window, 'Project')).not.toHaveAttribute('aria-invalid', 'true');
    await expect(barOf(window).getByRole('alert')).toHaveCount(0);
  });
});
