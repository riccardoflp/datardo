/**
 * M45, D88, D90: the page of the kit (`src/ui/kit.html`), every control of `src/ui/components` in every state it is
 * drawn in at rest. In each project (WebKit, the web view of Linux and macOS; Chromium, that of Windows) the controls
 * have the sizes, radii and borders of the board *Kit A*, which no engine's own look changes; the page matches its
 * screenshot of that project; it passes the accessibility check in both themes; and the select, the checkbox, the
 * radios, the switch, the segmented control and the menu button work from the keyboard alone.
 *
 * The screenshots are kept beside this file, one per project and system (`kit.spec.ts-snapshots`): a project whose
 * screenshot is missing writes it with `npx playwright test test/ui/components --project=<name> --update-snapshots`.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';
import { expectAccessible, launchApp, type TestApp } from '../app';

let app: TestApp | undefined;

test.afterEach(async () => {
  await app?.close();
  app = undefined;
});

/** Starts a core to serve the page, and opens the page of the kit. */
async function openKit(): Promise<Page> {
  app = await launchApp();
  await app.window.goto(`${app.url}/kit.html`);
  await expect(app.window.getByRole('heading', { name: 'Controls of Datardo' })).toBeVisible();
  await app.window.evaluate(() => document.fonts.ready);
  return app.window;
}

/** The size, the radius and the width of the border a control is drawn with. */
async function shapeOf(control: Locator): Promise<readonly [number, number, string, string]> {
  return control.evaluate((element) => {
    const style = getComputedStyle(element);
    const box = element.getBoundingClientRect();
    return [
      Math.round(box.width * 10) / 10,
      Math.round(box.height * 10) / 10,
      style.borderTopLeftRadius,
      style.borderTopWidth,
    ] as const;
  });
}

function section(window: Page, name: string): Locator {
  return window.getByRole('region', { name });
}

test.describe('the kit of controls (M45)', () => {
  test('draws each control with the sizes of the board Kit A, whatever the engine', async () => {
    const window = await openKit();
    const buttons = section(window, 'Buttons — primary, secondary, plain, danger, icon');
    const find = buttons.getByRole('button', { name: 'Find' }).first();
    expect((await shapeOf(find)).slice(1)).toEqual([28, '6px', '1px']);
    expect(await shapeOf(buttons.getByRole('button', { name: 'Copy' }))).toEqual([28, 28, '6px', '1px']);
    const checks = section(window, 'Checkbox, radio, switch');
    // A border of 1.5 px is drawn as the engine rounds it on a screen of one pixel per pixel: 1 px in Chromium.
    const box = await shapeOf(checks.getByRole('checkbox', { name: 'TLS / SSL' }));
    expect(box.slice(0, 3)).toEqual([16, 16, '4px']);
    expect(['1px', '1.5px']).toContain(box[3]);
    const radio = await shapeOf(checks.getByRole('radio', { name: 'MongoDB' }));
    expect(radio.slice(0, 3)).toEqual([16, 16, '50%']);
    expect(['1px', '1.5px']).toContain(radio[3]);
    expect(await shapeOf(checks.getByRole('switch', { name: 'Notify' }))).toEqual([30, 18, '999px', '1px']);
    const fields = section(window, 'Fields — label always above');
    expect((await shapeOf(fields.getByLabel('Name'))).slice(1)).toEqual([28, '6px', '1px']);
    await expect(fields.getByLabel('Port')).toHaveAttribute('aria-invalid', 'true');
    await expect(fields.getByLabel('Database (read-only)')).toHaveCSS('border-top-style', 'dashed');
    const selects = section(window, "Select — drawn by Datardo, never the system's");
    expect((await shapeOf(selects.getByRole('combobox', { name: 'Color' }))).slice(1)).toEqual([28, '6px', '1px']);
    // Nothing of the page is drawn by the system: no native select, checkbox or radio keeps its look.
    const native = await window.evaluate(
      () =>
        [...document.querySelectorAll('select, input[type="checkbox"], input[type="radio"]')].filter(
          (element) => getComputedStyle(element).appearance !== 'none',
        ).length,
    );
    expect(native).toBe(0);
  });

  test('looks as its screenshot of this project, in the dark and the light theme', async () => {
    const window = await openKit();
    for (const theme of ['dark', 'light'] as const) {
      await window.emulateMedia({ colorScheme: theme });
      await expect(window.locator('main')).toHaveScreenshot(`kit-${theme}.png`, { maxDiffPixelRatio: 0.002 });
    }
  });

  test('passes the accessibility check in both themes, with a select and a menu open', async () => {
    const window = await openKit();
    for (const theme of ['dark', 'light'] as const) {
      await window.emulateMedia({ colorScheme: theme });
      await expectAccessible(window);
      await window.getByRole('combobox', { name: 'Color' }).click();
      await expect(window.getByRole('listbox')).toBeVisible();
      await expectAccessible(window);
      await window.keyboard.press('Escape');
      await window.getByRole('button', { name: 'Export' }).click();
      await expect(window.getByRole('menu')).toBeVisible();
      await expectAccessible(window);
      await window.keyboard.press('Escape');
    }
  });

  test('chooses in a select with the keyboard and by typing, the chosen entry ticked', async () => {
    const window = await openKit();
    const color = window.getByRole('combobox', { name: 'Color' });
    await color.focus();
    await window.keyboard.press('ArrowDown');
    const list = window.getByRole('listbox', { name: 'Color' });
    await expect(list).toBeVisible();
    await expect(list.getByRole('option', { selected: true })).toHaveText('Green');
    await window.keyboard.press('ArrowDown');
    await window.keyboard.press('Enter');
    await expect(list).toBeHidden();
    await expect(color).toHaveAttribute('data-value', 'blue');
    await expect(color).toBeFocused();
    // Typing finds the entry whose name starts with the letters, open or closed.
    await window.keyboard.type('re');
    await expect(list.getByRole('option', { name: 'Red' })).toHaveAttribute(
      'id',
      (await color.getAttribute('aria-activedescendant')) ?? '',
    );
    await window.keyboard.press('Enter');
    await expect(color).toHaveAttribute('data-value', 'red');
    await expect(color).toContainText('Red');
    // `Esc` closes the list and keeps what was chosen; a click on an entry chooses it.
    await window.keyboard.press('Home');
    await window.keyboard.press('Escape');
    await expect(list).toBeHidden();
    await expect(color).toHaveAttribute('data-value', 'red');
    await color.click();
    await list.getByRole('option', { name: 'None' }).click();
    await expect(color).toHaveAttribute('data-value', '');
  });

  test('turns the checkbox, the radios, the switch and the segmented control from the keyboard', async () => {
    const window = await openKit();
    const readOnly = window.getByRole('checkbox', { name: 'Read-only' });
    await readOnly.focus();
    await window.keyboard.press('Space');
    await expect(readOnly).toBeChecked();
    await window.getByRole('radio', { name: 'MongoDB' }).focus();
    await window.keyboard.press('ArrowRight');
    await expect(window.getByRole('radio', { name: 'Redis' })).toBeChecked();
    const notify = window.getByRole('switch', { name: 'Notify' });
    await notify.focus();
    await window.keyboard.press('Space');
    await expect(notify).toBeChecked();
    const aggregate = window.getByRole('group', { name: 'Mode' }).getByRole('button', { name: 'Aggregate' });
    await aggregate.focus();
    await window.keyboard.press('Space');
    await expect(aggregate).toHaveAttribute('aria-pressed', 'true');
    const exportButton = window.getByRole('button', { name: 'Export' });
    await exportButton.focus();
    await window.keyboard.press('Enter');
    await expect(window.getByRole('menuitemcheckbox', { name: 'Wrap lines' })).toHaveAttribute('aria-checked', 'true');
    await window.keyboard.press('Escape');
    await expect(exportButton).toBeFocused();
  });

  test('shows the name of an icon button, and its key, as its tooltip', async () => {
    const window = await openKit();
    await window.getByLabel('Explain', { exact: true }).hover();
    await expect(window.getByRole('tooltip')).toContainText('Explain the query');
    await expect(window.getByRole('tooltip')).toContainText('Ctrl+E');
  });
});
