import { expect, test } from '@playwright/test';
import { windowState } from '../app';
import { closeAll, launch, newDataFolder, removeDataFolder, type Launched } from './launch';

let dataFolder: string;
let started: Launched;

test.beforeEach(async () => {
  dataFolder = await newDataFolder();
  started = await launch(dataFolder);
});

test.afterEach(async () => {
  await closeAll();
  await removeDataFolder(dataFolder);
});

/** The zoom the core gave the window. */
async function zoomFactor(): Promise<number> {
  return (await windowState(started.app)).zoom;
}

test('window.zoom: the keys zoom in, out and back to 100%', async () => {
  const modifier = process.platform === 'darwin' ? 'Meta' : 'Control';
  // An empty part of the bar: the Go to field in its middle would open Go to, which takes the keys.
  await started.window.locator('header').click({ position: { x: 200, y: 20 } });
  await started.window.keyboard.press(`${modifier}+Equal`);
  await expect.poll(zoomFactor).toBeCloseTo(1.1);
  // The page draws the zoom it was told before the next key, which it reads with the zoom it shows.
  await expect(started.window.getByRole('contentinfo')).toContainText('110%');
  await started.window.keyboard.press(`${modifier}+Minus`);
  await started.window.keyboard.press(`${modifier}+Minus`);
  await expect.poll(zoomFactor).toBeCloseTo(0.9);
  await expect(started.window.getByRole('contentinfo')).toContainText('90%');
  await started.window.keyboard.press(`${modifier}+Digit0`);
  await expect.poll(zoomFactor).toBeCloseTo(1);
});

test('window.theme: the theme follows the system until the user chooses one', async () => {
  expect((await windowState(started.app)).theme).toBe('system');
});
