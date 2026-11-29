/**
 * The kit's select (`src/ui/components/select.tsx`, D88) driven as a user drives it: it is a `combobox` whose list of
 * `option`s opens on a click, not the system's `<select>`, so Playwright's `selectOption` and `toHaveValue` do not
 * reach it. The value of the chosen entry is the select's `data-value`.
 */
import { expect, type Locator } from '@playwright/test';

/** Opens the list of a select, and gives it. */
export async function openOptions(select: Locator): Promise<Locator> {
  if ((await select.getAttribute('aria-expanded')) !== 'true') {
    await select.click();
  }
  await expect(select).toHaveAttribute('aria-expanded', 'true');
  const list = await select.getAttribute('aria-controls');
  if (list === null) {
    throw new Error('An open select names no list in aria-controls.');
  }
  return select.page().locator(`[id="${list}"]`);
}

/** Closes the list of a select, as `Esc` does. */
export async function closeOptions(select: Locator): Promise<void> {
  if ((await select.getAttribute('aria-expanded')) === 'true') {
    await select.press('Escape');
  }
  await expect(select).toHaveAttribute('aria-expanded', 'false');
}

/**
 * Chooses an entry of a select by its value (as `selectOption(value)` did), or by its place in the list (`{ index }`),
 * with a click on the select and one on the entry.
 */
export async function chooseOption(select: Locator, choice: string | { readonly index: number }): Promise<void> {
  const list = await openOptions(select);
  const entry =
    typeof choice === 'string'
      ? list.locator(`[role="option"][data-value=${JSON.stringify(choice)}]`)
      : list.getByRole('option').nth(choice.index);
  await entry.click();
  await expect(select).toHaveAttribute('aria-expanded', 'false');
}

/** Expects the value of the entry chosen in a select (as `toHaveValue` did on a `<select>`). */
export async function expectChosen(select: Locator, value: string): Promise<void> {
  await expect(select).toHaveAttribute('data-value', value);
}

/** The names of the entries of a select, read with its list open, which is closed again. */
export async function optionNames(select: Locator): Promise<readonly string[]> {
  const list = await openOptions(select);
  const names = await list.getByRole('option').allTextContents();
  await closeOptions(select);
  return names.map((name) => name.trim());
}
