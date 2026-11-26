import { expect, test } from '@playwright/test';
import { spawn } from 'node:child_process';
import { checkedByHand, shellCalls, windowState } from '../app';
import { closeAll, launch, newDataFolder, removeDataFolder, testEnvironment, track } from './launch';

let dataFolder: string;

test.beforeEach(async () => {
  dataFolder = await newDataFolder();
});

test.afterEach(async () => {
  await closeAll();
  await removeDataFolder(dataFolder);
});

test('window.remember: the window opens again with the size and place it was left with', () => {
  // The bounds are the ones the system gives the window, which the test bridge does not have.
  test.skip(true, checkedByHand);
});

test('window.single-instance: a second start on the same data folder shows the window that is open and ends', async () => {
  const first = await launch(dataFolder);
  const program = process.env['DATARDO_TEST_BINARY'] ?? '';
  const second = track(spawn(program, ['--test-bridge'], { env: testEnvironment(dataFolder), stdio: 'ignore' }));
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    const code = await new Promise<number | null>((resolve, reject) => {
      timer = setTimeout(() => {
        reject(new Error('The second start did not end.'));
      }, 20_000);
      second.on('exit', (exitCode) => {
        resolve(exitCode);
      });
    });
    expect(code).toBe(0);
  } finally {
    clearTimeout(timer);
    if (second.exitCode === null && second.signalCode === null) {
      second.kill();
    }
  }
  await expect.poll(async () => (await shellCalls(first.app)).acts).toEqual(['show', 'focus']);
  expect((await windowState(first.app)).hidden).toBe(false);
});
