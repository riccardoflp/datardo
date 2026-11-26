import { defineConfig } from '@playwright/test';

/**
 * The UI tests drive the real core through its test bridge, and its page in Playwright's WebKit, the engine of the web
 * views of Linux and macOS, and in its Chromium, that of Windows (D82, testing.md). Each test starts its own core on
 * its own data folder; they run one at a time unless `--workers` says otherwise.
 */
export default defineConfig({
  testDir: 'test/ui',
  testMatch: '**/*.spec.ts',
  globalSetup: './test/ui/global-setup.ts',
  fullyParallel: false,
  workers: 1,
  timeout: 60_000,
  reporter: [['list']],
  projects: [
    { name: 'webkit', use: { browserName: 'webkit' } },
    { name: 'chromium', use: { browserName: 'chromium' } },
  ],
});
