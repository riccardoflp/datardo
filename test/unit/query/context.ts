/**
 * What the unit tests of the query and table areas share: the time of the tests, and a state with settings.
 */
import type { Json } from '../../../src/shared/engine-request';
import { initialState, type AppState } from '../../../src/shared/state';

/** The time of the tests: 2026-11-17, in ms. */
export const now = 1_763_400_000_000;

/** The app's state with these settings changed. */
export function stateWithSettings(stored: Readonly<Record<string, Json>> = {}): AppState {
  return { ...initialState, settings: { ...initialState.settings, stored } };
}
