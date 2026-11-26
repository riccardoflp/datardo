import { expect, test } from '@playwright/test';
import { checkedByHand, windowState } from '../app';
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

test('window.frame: the window has no menu bar, a minimum size and the background of its theme', () => {
  // The menu bar, the minimum size and the background are the system window's, which the test bridge does not have.
  test.skip(true, checkedByHand);
});

test('window.title: the window is named Datardo while no tab is open', async () => {
  await expect(started.window).toHaveTitle('Datardo');
  expect((await windowState(started.app)).title).toBe('Datardo');
});
