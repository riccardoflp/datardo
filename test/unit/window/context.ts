/**
 * What the unit tests of the window area share: the app's state with what a test gives.
 */
import type { Platform } from '../../../src/shared/feature';
import { initialState, type AppState } from '../../../src/shared/state';
import type { Json } from '../../../src/shared/engine-request';

/** What a test changes in the initial state. */
export interface Given {
  readonly settings?: Readonly<Record<string, Json>>;
  readonly window?: Partial<AppState['window']>;
  readonly runner?: Partial<AppState['runner']>;
  readonly app?: Partial<AppState['app']>;
  readonly nav?: Partial<AppState['nav']>;
  readonly platform?: Platform;
}

/** The app's state with what the test gives. */
export function stateWith(given: Given = {}): AppState {
  return {
    ...initialState,
    settings: { ...initialState.settings, stored: given.settings ?? {} },
    window: { ...initialState.window, ...given.window },
    runner: { ...initialState.runner, ...given.runner },
    app: { ...initialState.app, ...given.app, platform: given.platform ?? given.app?.platform ?? 'windows' },
    nav: { ...initialState.nav, ...given.nav },
  };
}
