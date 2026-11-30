/**
 * Starts Datardo for a UI test (D82): the core built with the Cargo feature `test-bridge` (`global-setup.ts`), started
 * with `--test-bridge` on a data folder of its own, and its page, built by Vite, opened in the browser of the test's
 * project (WebKit or Chromium) at a fixed size (testing.md, "Determinism"). What a test did in Electron's main process
 * goes to the core's test shell through `/test/…`: the helpers below.
 */
import { chromium, expect, test, webkit, type Browser, type Page } from '@playwright/test';
import { spawn, type ChildProcess } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

/** The size of the window in every UI test. */
export const windowSize = { width: 1440, height: 900 } as const;

/** How long a Datardo is given to quit before it is ended. */
const quitWaitMs = 10_000;

/** How long the core may take to say where it listens. */
const startWaitMs = 30_000;

/**
 * The key the test plays the keychain with (`DATARDO_TEST_KEYCHAIN`), one per worker: a Datardo started again in a
 * test reads the secrets the one before wrote, and nothing reaches the keychain of the machine.
 */
const keychainKey = randomBytes(32).toString('hex');

/** A Datardo started for a test: the core's process, its address and the page that shows its window. */
export interface TestApp {
  readonly url: string;
  readonly process: ChildProcess;
  readonly window: Page;
  /** Quits Datardo as the user would, then closes its page; the process is ended when it has not quit in time. */
  readonly close: () => Promise<void>;
}

/** A started Datardo, its window and its data folder. */
export interface StartedApp {
  readonly app: TestApp;
  readonly window: Page;
  readonly dataFolder: string;
  readonly close: () => Promise<void>;
}

/** What starts Datardo: the variables of its environment, as Electron's `launch` took them. */
export interface LaunchOptions {
  readonly env?: Readonly<Record<string, string | undefined>>;
}

/** The browsers of this worker, started once each. */
const browsers = new Map<string, Promise<Browser>>();

/** The browser of the test's project. */
function browser(): Promise<Browser> {
  const name = test.info().project.use.browserName ?? 'webkit';
  let started = browsers.get(name);
  if (started === undefined) {
    started = name === 'chromium' ? chromium.launch() : webkit.launch();
    browsers.set(name, started);
  }
  return started;
}

/** The program of the core, as the global setup built it. */
function binary(): string {
  const path = process.env['DATARDO_TEST_BINARY'];
  if (path === undefined || path === '') {
    throw new Error('DATARDO_TEST_BINARY is not set: the global setup of test/ui builds the core and sets it.');
  }
  return path;
}

/** Waits for the line where the core says its port, and gives the port. */
function portOf(child: ChildProcess, errors: () => string): Promise<number> {
  return new Promise((resolve, reject) => {
    let seen = '';
    const timer = setTimeout(() => {
      reject(new Error(`The core did not start in time.\n${errors()}`));
    }, startWaitMs);
    child.stdout?.on('data', (chunk: Buffer) => {
      seen += chunk.toString('utf8');
      const found = /DATARDO_TEST_BRIDGE (\d+)/u.exec(seen);
      if (found !== null) {
        clearTimeout(timer);
        resolve(Number(found[1]));
      }
    });
    child.once('exit', (code) => {
      clearTimeout(timer);
      reject(new Error(`The core ended before it listened (${String(code)}).\n${errors()}`));
    });
  });
}

/** Whether a process has ended. */
function ended(child: ChildProcess): boolean {
  return child.exitCode !== null || child.signalCode !== null;
}

/** Waits for a process to end, at most `ms`; whether it did. */
function waitForEnd(child: ChildProcess, ms: number): Promise<boolean> {
  if (ended(child)) {
    return Promise.resolve(true);
  }
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      resolve(false);
    }, ms);
    child.once('exit', () => {
      clearTimeout(timer);
      resolve(true);
    });
  });
}

/** The environment of a test run: the test's variables, then the core's own. */
function environmentOf(given: Readonly<Record<string, string | undefined>>): Record<string, string> {
  const environment: Record<string, string> = {
    // A test never asks GitHub for a newer version: the address of the check is one where nothing answers.
    DATARDO_TEST_UPDATE_ADDRESS: 'http://127.0.0.1:9/',
    DATARDO_TEST_KEYCHAIN: keychainKey,
  };
  for (const [name, value] of Object.entries({ ...process.env, ...given })) {
    if (value !== undefined) {
      environment[name] = value;
    }
  }
  environment['DATARDO_TEST_WINDOW'] = join(import.meta.dirname, '..', '..', 'out', 'window');
  return environment;
}

/**
 * Starts the core on the data folder of `env.DATARDO_DATA` and opens its page, as Electron's `launch` started the
 * application and its window.
 */
export async function launchApp(options: LaunchOptions = {}): Promise<TestApp> {
  const child = spawn(binary(), ['--test-bridge'], {
    env: environmentOf(options.env ?? {}),
    // Its input stays open while the test runs: the core ends when it closes, with the process of the test.
    stdio: ['pipe', 'pipe', 'pipe'],
  });
  let errors = '';
  child.stderr.on('data', (chunk: Buffer) => {
    errors = (errors + chunk.toString('utf8')).slice(-20_000);
  });
  let port: number;
  try {
    port = await portOf(child, () => errors);
  } catch (error) {
    child.kill('SIGKILL');
    throw error;
  }
  const url = `http://127.0.0.1:${String(port)}`;
  const context = await (await browser()).newContext({ viewport: windowSize, deviceScaleFactor: 1 });
  // The page's clipboard is the system's, as in Electron: the one the core's test shell keeps, which the core writes
  // too (`runner.copy`) and the test reads.
  await context.addInitScript(() => {
    const clipboard = {
      writeText: async (text: string): Promise<void> => {
        await fetch('/test/clipboard', { method: 'POST', body: JSON.stringify({ text }) });
      },
      readText: async (): Promise<string> => {
        const kept = (await (await fetch('/test/clipboard')).json()) as { text: string };
        return kept.text;
      },
    };
    Object.defineProperty(navigator, 'clipboard', { value: clipboard, configurable: true });
  });
  const window = await context.newPage();
  if (test.info().project.use.browserName === 'chromium') {
    // The page behaves as the window in front even when another is, so that the tests of the focus do not depend
    // on what else happens.
    const session = await context.newCDPSession(window);
    await session.send('Emulation.setFocusEmulationEnabled', { enabled: true });
  }
  await window.goto(`${url}/`);
  let closing: Promise<void> | undefined;
  const close = (): Promise<void> => {
    closing ??= (async () => {
      if (!ended(child)) {
        await fetch(`${url}/test/quit`, { method: 'POST' }).catch(() => undefined);
        if (!(await waitForEnd(child, quitWaitMs))) {
          child.kill('SIGKILL');
          await waitForEnd(child, quitWaitMs);
        }
      }
      await context.close().catch(() => undefined);
    })();
    return closing;
  };
  return { url, process: child, window, close };
}

/** The window of a started Datardo, as Electron's first window was. */
export function firstWindow(app: TestApp): Promise<Page> {
  return Promise.resolve(app.window);
}

/**
 * Why a test of what only the system's window does (its frame, its native menus, the bounds the system gives it) is
 * skipped: the test bridge has no window, and the Tauri application's is checked by hand before a release (D82).
 */
export const checkedByHand = 'D82: checked by hand on the Tauri application';

/** Why a test that finds saved secrets at the next start is skipped: no key was given as the keychain's (D26). */
export const noKeychain = 'No keychain: the core was started without DATARDO_TEST_KEYCHAIN (D26).';

/** Whether Datardo writes the secrets it is given, so that it has them at its next start (D26). */
export async function keepsSecrets(window: Page): Promise<boolean> {
  return window.evaluate(async () => {
    const bridge = (globalThis as unknown as { datardo: { state: () => Promise<unknown> } }).datardo;
    const state = (await bridge.state()) as { connections: { keychain: boolean } };
    return state.connections.keychain;
  });
}

/** Starts Datardo on a new data folder, with the variables given added to the test's. */
export async function startApp(environment: Readonly<Record<string, string>> = {}): Promise<StartedApp> {
  const dataFolder = await mkdtemp(join(tmpdir(), 'datardo-ui-'));
  const app = await launchApp({ env: { ...environment, DATARDO_DATA: dataFolder, DATARDO_TEST: '1' } });
  return {
    app,
    window: app.window,
    dataFolder,
    close: async () => {
      await app.close();
      await rm(dataFolder, { recursive: true, force: true });
    },
  };
}

/** Asks the core's test shell: `/test/calls`, with a body when it is set. */
async function testCall(app: TestApp, path: string, body?: unknown): Promise<unknown> {
  const response = await fetch(`${app.url}/test/${path}`, {
    method: body === undefined ? 'GET' : 'POST',
    headers: { 'Content-Type': 'application/json' },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
  if (!response.ok) {
    throw new Error(`/test/${path}: ${String(response.status)} ${await response.text()}`);
  }
  return (await response.json()) as unknown;
}

/** What a dialog answers: a path, several, or `undefined` when it is closed. */
type DialogChoice = string | readonly string[] | undefined;

/**
 * The answers of the system's dialogs from now on, as the test gave them in Electron's main process: every dialog
 * that opens a file answers `open`, every one that saves `save`, every one that chooses a folder `folder`; one left
 * out is closed.
 */
export async function answerDialogs(
  app: TestApp,
  paths: { readonly open?: DialogChoice; readonly save?: DialogChoice; readonly folder?: DialogChoice },
): Promise<void> {
  await testCall(app, 'dialogs', {
    clear: true,
    open: paths.open ?? null,
    save: paths.save ?? null,
    folder: paths.folder ?? null,
  });
}

/** Answers the next dialogs, one each, in order, before the standing answers of {@link answerDialogs}. */
export async function queueDialogAnswers(app: TestApp, answers: readonly DialogChoice[]): Promise<void> {
  await testCall(app, 'dialogs', { queue: answers.map((answer) => answer ?? null) });
}

/** A file dialog the core asked for. */
export interface AskedDialog {
  readonly choosing: 'open' | 'folder' | 'save';
  readonly many: boolean;
  readonly title: string;
  readonly defaultPath: string | null;
  readonly filters: readonly { readonly name: string; readonly extensions: readonly string[] }[];
}

/** What the core asked of the system: what it opened, did to the window, asked in a dialog, and notified. */
export interface ShellCalls {
  /** `open <path>`, `show <path>` (shown in its folder) and `link <address>`. */
  readonly opened: readonly string[];
  readonly acts: readonly string[];
  readonly dialogs: readonly AskedDialog[];
  readonly notifications: readonly string[];
}

/** What the core asked of the system so far. */
export async function shellCalls(app: TestApp): Promise<ShellCalls> {
  return (await testCall(app, 'calls')) as ShellCalls;
}

/** The paths and the links opened so far: `open <path>`, `show <path>`, `link <address>`. */
export async function openedPaths(app: TestApp): Promise<readonly string[]> {
  return (await shellCalls(app)).opened;
}

/** The text of the clipboard. */
export async function clipboardText(app: TestApp): Promise<string> {
  return ((await testCall(app, 'clipboard')) as { text: string }).text;
}

/** Sets the text of the clipboard, as another program would. */
export async function setClipboard(app: TestApp, text: string): Promise<void> {
  await testCall(app, 'clipboard', { text });
}

/** The window as the core left it. */
export interface WindowState {
  readonly title: string;
  readonly width: number;
  readonly height: number;
  readonly maximized: boolean;
  readonly fullScreen: boolean;
  readonly minimized: boolean;
  readonly hidden: boolean;
  readonly zoom: number;
  readonly theme: string;
  readonly tray: string | null;
  readonly exited: boolean;
}

/** The window as the core left it: its size, zoom, theme, and whether it is maximized, hidden, in the tray. */
export async function windowState(app: TestApp): Promise<WindowState> {
  return (await testCall(app, 'window')) as WindowState;
}

/** Gives the window a size, as the user would by dragging its edge: the page and what the core knows of it. */
export async function resizeWindow(app: TestApp, width: number, height: number): Promise<void> {
  await app.window.setViewportSize({ width, height });
  await testCall(app, 'window', { width, height });
}

/** Sends an event of the app's state through the core, as the system around the window would make one. */
export async function dispatchEvent(app: TestApp, event: unknown): Promise<void> {
  await testCall(app, 'event', event);
}

/** The rules of R10.5: WCAG 2.2 levels A and AA, as far as axe-core covers them. */
const accessibilityTags = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

/**
 * Runs the accessibility check of R10.5 on what the window shows. axe-core is evaluated in the window itself, as it
 * was in Electron's.
 */
export async function expectAccessible(window: Page, disabledRules: readonly string[] = []): Promise<void> {
  // A read in progress dims what it leaves shown (R10.8): the check is of the page once its reads have come, which on a
  // loaded machine can take longer than the 200 ms before the dimming.
  await expect(window.locator('[aria-busy="true"]')).toHaveCount(0, { timeout: 15_000 });
  const source = await readFile(createRequire(import.meta.url).resolve('axe-core/axe.min.js'), 'utf8');
  await window.evaluate(source);
  const violations = await window.evaluate(
    async ({ tags, disabled }) => {
      const axe = (globalThis as unknown as { axe: AxeRunner }).axe;
      const rules = Object.fromEntries(disabled.map((rule) => [rule, { enabled: false }]));
      const results = await axe.run(document, { runOnly: { type: 'tag', values: tags }, rules });
      // The elements in fault are named after the rule, so that a failure says where to look.
      return results.violations.map(
        (violation) =>
          `${violation.id}: ${violation.help} (${violation.nodes
            .slice(0, 3)
            .map((node) => node.target.join(' '))
            .join(', ')})`,
      );
    },
    { tags: accessibilityTags, disabled: [...disabledRules] },
  );
  expect(violations).toEqual([]);
}

interface AxeRunner {
  run: (
    context: Document,
    options: { runOnly: { type: 'tag'; values: string[] }; rules: Record<string, { enabled: boolean }> },
  ) => Promise<{ violations: { id: string; help: string; nodes: { target: string[] }[] }[] }>;
}
